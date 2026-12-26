//! Which filesystem a file is on, in a form that lasts.
//!
//! Linux numbers the filesystems as it mounts them, so a drive can have another device number after
//! it was unplugged or the computer restarted. The catalogue remembers a library by what stays the
//! same instead: the UUID that the filesystem was made with, or the address of a network share.
use crate::Core::scanner::unescape_octal;
use std::{
    collections::HashMap,
    ffi::CString,
    fs, io,
    os::{
        fd::AsRawFd,
        unix::{
            ffi::OsStrExt,
            fs::{MetadataExt, OpenOptionsExt},
        },
    },
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

/// A number for a filesystem, and what the numbers of the files on it are worth.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Volume {
    key: u64,
    files: Numbers,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Numbers {
    /// A file keeps its number.
    Lasting,
    /// Linux uses the numbers of an SMB server, which last. It can stop doing so at any time.
    FromServer,
    /// Linux makes numbers up for this SMB share, and the server has to be asked for its own.
    OnServer,
    /// They are made up anew each time that the filesystem is mounted.
    MadeUp,
}

/// Which file this is: a number for its filesystem and one for the file on it. Some filesystems
/// number their files anew each time they are mounted. The second number then stands for the file's
/// place on the filesystem.
pub(crate) fn key(path: &Path, meta: &fs::Metadata) -> io::Result<[u64; 2]> {
    let volume = volume(path, meta.dev())?;
    let file = match volume.number(path, meta)? {
        Some(number) => number,
        None => digest(place(path)?.as_os_str().as_bytes()),
    };
    Ok([volume.key, file])
}

/// The same, or `None` where it would stand for a place. A video keeps its number wherever it is
/// moved to on its drive, and one that has none is told by its size and its date.
pub(crate) fn own_key(path: &Path, meta: &fs::Metadata) -> io::Result<Option<[u64; 2]>> {
    let volume = volume(path, meta.dev())?;
    let number = volume.number(path, meta)?;
    Ok(number.map(|number| [volume.key, number]))
}

/// [`own_key`], and `None` too when a server does not answer.
pub(crate) fn lasting_key(path: &Path, meta: &fs::Metadata) -> Option<[u64; 2]> {
    own_key(path, meta).ok().flatten()
}

impl Volume {
    /// `None` on a filesystem that has no lasting numbers.
    fn number(self, path: &Path, meta: &fs::Metadata) -> io::Result<Option<u64>> {
        match self.files {
            Numbers::Lasting | Numbers::FromServer => Ok(Some(meta.ino())),
            Numbers::OnServer => smb_number(path),
            Numbers::MadeUp => Ok(None),
        }
    }
}

/// Looked up once for all the files of a scan. A device number can go to another drive, though, so
/// what was found is only trusted for a moment. The numbers from an SMB server are only good if
/// Linux still uses them after it has given one, so that is looked up every time. A file that has
/// just gone away gives no answer, and none is made up for the others on its drive.
fn volume(path: &Path, device: u64) -> io::Result<Volume> {
    #[cfg(test)]
    if on_pretended_fat(path) {
        return Ok(Volume {
            key: device,
            files: Numbers::MadeUp,
        });
    }
    const TRUSTED: Duration = Duration::from_secs(1);
    static KNOWN: Mutex<Option<HashMap<u64, (Instant, Volume)>>> = Mutex::new(None);
    let known = || KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(&(since, volume)) = known().as_ref().and_then(|volumes| volumes.get(&device))
        && since.elapsed() < TRUSTED
        && volume.files != Numbers::FromServer
    {
        return Ok(volume);
    }
    // Nobody else waits while a drive that is asleep or offline is asked.
    let volume = look_up(path)?.unwrap_or(Volume {
        key: device,
        files: Numbers::Lasting,
    });
    known()
        .get_or_insert_default()
        .insert(device, (Instant::now(), volume));
    Ok(volume)
}

/// `None` when only the device number tells the filesystem apart, as in memory or in a container.
fn look_up(path: &Path) -> io::Result<Option<Volume>> {
    match mount_of(path)? {
        Some(mount) => describe(&mount, || uuid(&mount.source, path), || subvolume(path)),
        None => Ok(None),
    }
}

fn describe(
    mount: &Mount,
    uuid: impl FnOnce() -> io::Result<Option<String>>,
    subvolume: impl FnOnce() -> io::Result<u64>,
) -> io::Result<Option<Volume>> {
    let kind = mount.kind.as_str();
    // Programs that show something else as a filesystem.
    let program = kind == "fuse" || kind.starts_with("fuse.");
    let name = if kind == "btrfs" {
        // Each subvolume numbers its files from the start.
        format!("btrfs:{:x}", subvolume()?)
    } else if mount.source.starts_with("/dev/") {
        let Some(uuid) = uuid()? else {
            return Ok(None);
        };
        uuid
    } else if program || kind == "zfs" || NETWORK.contains(&kind) {
        format!("{kind}:{}", mount.source)
    } else {
        return Ok(None);
    };
    // FAT and exFAT have no numbers for files, so Linux makes them up, as such programs do.
    let files = if program || matches!(kind, "vfat" | "msdos" | "exfat") {
        Numbers::MadeUp
    } else if !SMB.contains(&kind) {
        Numbers::Lasting
    // Linux may be told not to use the numbers of an SMB server. It also stops using them by
    // itself, for as long as the share is mounted, if it finds a folder in two places. That
    // happens when another computer moves or renames one.
    } else if mount.options.split(',').any(|o| o == "serverino") {
        Numbers::FromServer
    } else {
        Numbers::OnServer
    };
    Ok(Some(Volume {
        key: digest(name.as_bytes()),
        files,
    }))
}

const SMB: [&str; 2] = ["cifs", "smb3"];

/// Filesystems whose source is an address. The address stays the same, and the server numbers the
/// files.
const NETWORK: [&str; 8] = [
    "nfs", "nfs4", "cifs", "smb3", "ceph", "afs", "9p", "virtiofs",
];

/// Whether others can change files on such a filesystem without Linux noticing: another computer, the
/// host of a virtual machine, or the program that shows it.
fn changes_unseen(kind: &str) -> bool {
    NETWORK.contains(&kind)
        || matches!(kind, "vboxsf" | "fuse")
        // Several local drives as one.
        || (kind.starts_with("fuse.") && kind != "fuse.mergerfs")
}

/// Where in a library that happens: in all of `folder`, or where a share is mounted in it.
pub(crate) fn shares(folder: &Path) -> Vec<PathBuf> {
    let (Ok(root), Ok(table)) = (folder.canonicalize(), fs::read("/proc/self/mountinfo")) else {
        return Vec::new();
    };
    let mut found = shares_below(&root, &String::from_utf8_lossy(&table));
    // The library can be opened through a link. Its videos are listed with that path.
    for share in &mut found {
        *share = if share.as_os_str().is_empty() {
            folder.to_owned()
        } else {
            folder.join(&share)
        };
    }
    found
}

/// As paths in `root`. An empty one is `root` itself.
fn shares_below(root: &Path, table: &str) -> Vec<PathBuf> {
    let mounts: Vec<_> = table.lines().filter_map(Mount::read).collect();
    // The last one shows where several are mounted in one place.
    let holding = mounts
        .iter()
        .filter(|mount| root.starts_with(&mount.point))
        .max_by_key(|mount| mount.point.as_os_str().len());
    if holding.is_some_and(|mount| changes_unseen(&mount.kind)) {
        return vec![PathBuf::new()];
    }
    let mut found: Vec<_> = mounts
        .iter()
        .filter(|mount| changes_unseen(&mount.kind))
        .filter_map(|mount| mount.point.strip_prefix(root).ok())
        .filter(|place| !place.as_os_str().is_empty())
        .map(Path::to_owned)
        .collect();
    found.sort();
    // A share that is mounted in another one is looked through with it.
    found.dedup_by(|inner, outer| inner.starts_with(outer));
    found
}

/// Whether the numbers that Linux has given for files on this filesystem last.
pub(crate) fn numbers_last(path: &Path, device: u64) -> io::Result<bool> {
    let files = volume(path, device)?.files;
    Ok(matches!(files, Numbers::Lasting | Numbers::FromServer))
}

pub(crate) fn on_smb(path: &Path) -> bool {
    let mount = mount_of(path).ok().flatten();
    mount.is_some_and(|mount| SMB.contains(&mount.kind.as_str()))
}

/// Whether an SMB server lets Linux keep the lists of its folders. Windows does, and Samba since
/// version 4.22. Linux then repeats a list for as long as it is in use, and the server says so
/// when another computer changes something. A NAS with Samba does not say what it changes itself.
pub(crate) fn smb_lists_are_kept() -> bool {
    fs::read_to_string("/proc/fs/cifs/DebugData").map_or(true, |text| grants_lists(&text))
}

fn grants_lists(text: &str) -> bool {
    const DIRECTORY_LEASING: u32 = 0x20;
    text.split("Capability: 0x").skip(1).any(|rest| {
        let end = rest
            .find(|c: char| !c.is_ascii_hexdigit())
            .unwrap_or(rest.len());
        u32::from_str_radix(&rest[..end], 16).is_ok_and(|found| found & DIRECTORY_LEASING != 0)
    })
}

/// When a folder on an SMB share was last modified, straight from the server, in the seconds and
/// nanoseconds of Linux. For the top folder of a share, `statx(2)` gives the date of the list that
/// Linux keeps.
pub(crate) fn smb_modified(folder: &Path) -> io::Result<(i64, u32)> {
    const BASIC: u32 = 4;
    // Created, last read, last written and last changed, then the attributes.
    let [_, _, written, ..] = ask_smb_server(folder, BASIC, 40)?;
    // Windows counts in steps of 100 nanoseconds from the year 1601.
    let (seconds, steps) = (written / 10_000_000, written % 10_000_000);
    Ok((seconds as i64 - 11_644_473_600, steps as u32 * 100))
}

/// The number that an SMB server has for a file, or `None` if it has none.
fn smb_number(path: &Path) -> io::Result<Option<u64>> {
    const INTERNAL: u32 = 6;
    let [number, ..] = ask_smb_server(path, INTERNAL, 8)?;
    Ok((number != 0).then_some(number))
}

/// `class` is a file information class of Windows, and `size` the size of what it gives.
fn ask_smb_server(path: &Path, class: u32, size: u32) -> io::Result<[u64; 5]> {
    /// What `CIFS_QUERY_INFO` takes, with room for the answer.
    #[repr(C)]
    #[derive(Default)]
    struct Query {
        kind: u32,
        class: u32,
        more: u32,
        flags: u32,
        size: u32,
        sent: u32,
        answer: [u64; 5],
    }
    const CIFS_QUERY_INFO: libc::Ioctl = 0xc018_cf07_u32 as libc::Ioctl;
    const FILE: u32 = 1;
    let file = crate::Core::media_identity::read_options().open(path)?;
    let mut query = Query {
        kind: FILE,
        class,
        size,
        ..Query::default()
    };
    // SAFETY: the descriptor is open, and the call writes at most `size` bytes after the request,
    // where there is room for 40.
    if size > 40 || unsafe { libc::ioctl(file.as_raw_fd(), CIFS_QUERY_INFO, &mut query) } != 0 {
        return Err(io::Error::last_os_error());
    }
    if query.size < size {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(query.answer)
}

/// A line of `/proc/self/mountinfo`.
#[derive(Debug, PartialEq, Eq)]
struct Mount {
    id: u64,
    /// The folder of the filesystem that is mounted: its top one, or another in a bind mount.
    root: PathBuf,
    point: PathBuf,
    kind: String,
    source: String,
    options: String,
}

impl Mount {
    /// `36 35 98:0 /mnt1 /mnt2 rw,noatime master:1 - ext3 /dev/root rw,errors=continue`: any number
    /// of fields comes before the hyphen.
    fn read(line: &str) -> Option<Self> {
        let (place, filesystem) = line.split_once(" - ")?;
        let mut place = place.split(' ');
        let mut filesystem = filesystem.split(' ');
        Some(Self {
            id: place.next()?.parse().ok()?,
            root: unescape_octal(place.nth(2)?).into(),
            point: unescape_octal(place.next()?).into(),
            kind: filesystem.next()?.to_owned(),
            source: unescape_octal(filesystem.next()?),
            options: filesystem.next().unwrap_or_default().to_owned(),
        })
    }

    /// Where `path` is on the filesystem, which stays the same wherever that is mounted.
    fn place(&self, path: &Path) -> Option<PathBuf> {
        Some(self.root.join(path.strip_prefix(&self.point).ok()?))
    }
}

fn mount_of(path: &Path) -> io::Result<Option<Mount>> {
    let id = match mount_id(path) {
        // Linux gives the number since version 5.8.
        Err(e) if e.kind() == io::ErrorKind::Unsupported => return Ok(None),
        id => id?,
    };
    let table = fs::read("/proc/self/mountinfo")?;
    Ok(String::from_utf8_lossy(&table)
        .lines()
        .filter_map(Mount::read)
        .find(|mount| mount.id == id))
}

fn place(path: &Path) -> io::Result<PathBuf> {
    // The kernel's own name for the file also has the letter case right on a drive that ignores it.
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH)
        .open(path)?;
    let path = fs::read_link(path_of(&file))?;
    Ok(mount_of(&path)?
        .and_then(|mount| mount.place(&path))
        .unwrap_or(path))
}

/// `flags` and `wanted` are those of `statx(2)`.
pub(crate) fn status(
    path: &Path,
    flags: libc::c_int,
    wanted: libc::c_uint,
) -> io::Result<libc::statx> {
    let name = CString::new(path.as_os_str().as_bytes())?;
    // SAFETY: a zeroed statx is valid.
    let mut found: libc::statx = unsafe { std::mem::zeroed() };
    // SAFETY: name is NUL-terminated and lives until the call returns, which fills `found`.
    let result = unsafe { libc::statx(libc::AT_FDCWD, name.as_ptr(), flags, wanted, &mut found) };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(found)
}

/// The number that `/proc/self/mountinfo` lists the mount of `path` under. Files can only be
/// renamed within a mount.
pub(crate) fn mount_id(path: &Path) -> io::Result<u64> {
    let found = status(path, 0, libc::STATX_MNT_ID)?;
    if found.stx_mask & libc::STATX_MNT_ID == 0 {
        return Err(io::ErrorKind::Unsupported.into());
    }
    Ok(found.stx_mnt_id)
}

/// The UUID of the filesystem on `device`, from the names that udev gives the drives, or from the
/// kernel where there are none.
fn uuid(device: &str, path: &Path) -> io::Result<Option<String>> {
    let plain = |name: &str| name.replace('-', "").to_ascii_lowercase();
    let number = |path: &Path| fs::metadata(path).ok().map(|meta| meta.rdev());
    let named = number(Path::new(device)).and_then(|wanted| {
        let names = fs::read_dir("/dev/disk/by-uuid").ok()?;
        names
            .flatten()
            .find(|entry| number(&entry.path()) == Some(wanted))
            .map(|entry| plain(&entry.file_name().to_string_lossy()))
    });
    if named.is_some() {
        return Ok(named);
    }
    kernel_uuid(path)
}

/// FS_IOC_GETFSUUID, which Linux has since 6.9. `None` where it does not know one.
fn kernel_uuid(path: &Path) -> io::Result<Option<String>> {
    #[repr(C)]
    struct Uuid {
        len: u8,
        bytes: [u8; 16],
    }
    const FS_IOC_GETFSUUID: libc::Ioctl = 0x8011_1500_u32 as libc::Ioctl;
    let file = crate::Core::media_identity::read_options().open(path)?;
    let mut found = Uuid {
        len: 0,
        bytes: [0; 16],
    };
    // SAFETY: the descriptor is open, and the call writes at most the 17 bytes that it is given.
    if unsafe { libc::ioctl(file.as_raw_fd(), FS_IOC_GETFSUUID, &mut found) } != 0 {
        return Ok(None);
    }
    let bytes = &found.bytes[..usize::from(found.len).min(16)];
    Ok(bytes
        .iter()
        .any(|&byte| byte != 0)
        .then(|| uuid_text(bytes)))
}

fn uuid_text(bytes: &[u8]) -> String {
    let hex = |byte: &u8| format!("{byte:02x}");
    // The serial number of a FAT drive has its lowest byte first. udev writes it the usual way.
    if bytes.len() == 4 {
        bytes.iter().rev().map(hex).collect()
    } else {
        bytes.iter().map(hex).collect()
    }
}

/// Btrfs makes this from its UUID and the number of the subvolume.
fn subvolume(path: &Path) -> io::Result<u64> {
    let name = CString::new(path.as_os_str().as_bytes())?;
    // SAFETY: a zeroed statfs is valid.
    let mut found: libc::statfs = unsafe { std::mem::zeroed() };
    // SAFETY: name is NUL-terminated and lives until the call returns, which fills `found`.
    if unsafe { libc::statfs(name.as_ptr(), &mut found) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: fsid_t is two C ints, and any bytes make a u64.
    Ok(unsafe { std::mem::transmute::<libc::fsid_t, u64>(found.f_fsid) })
}

/// FNV-1a. It only has to be the same everywhere and to tell a few drives apart.
fn digest(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
fn fat_folders() -> std::sync::MutexGuard<'static, Vec<PathBuf>> {
    static FOLDERS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
    FOLDERS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Takes `folder` for one on a FAT32 or exFAT drive for the rest of the test run. Give it a
/// folder of the test's own.
#[cfg(test)]
pub(crate) fn pretend_fat(folder: &Path) {
    let mut folders = fat_folders();
    folders.push(folder.to_owned());
    folders.extend(folder.canonicalize());
}

#[cfg(test)]
fn on_pretended_fat(path: &Path) -> bool {
    let open = path
        .starts_with("/proc/self/fd")
        .then(|| fs::read_link(path));
    let path = open.and_then(Result::ok).unwrap_or_else(|| path.to_owned());
    fat_folders().iter().any(|folder| path.starts_with(folder))
}

/// The kernel's link to an open file, for what takes a path.
pub(crate) fn path_of(file: &fs::File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DRIVE: &str = "0a3407de014b458bb5c1848e92a327a3";

    fn volume_of(line: &str, uuid: Option<&str>) -> Option<Volume> {
        let mount = Mount::read(line).unwrap();
        let none = || Err(io::ErrorKind::NotFound.into());
        describe(&mount, || Ok(uuid.map(str::to_owned)), none).unwrap()
    }

    #[test]
    fn a_drive_is_known_by_its_uuid_wherever_it_is_mounted() {
        let before = "36 35 8:17 / /run/media/ana/Films rw,nosuid - ext4 /dev/sdb1 rw";
        let after = "81 35 8:33 / /mnt/films rw,relatime shared:4 master:1 - ext4 /dev/sdc1 rw";
        let found = volume_of(before, Some(DRIVE)).unwrap();
        assert_eq!(found.files, Numbers::Lasting);
        assert_eq!(volume_of(after, Some(DRIVE)), Some(found));
        assert_ne!(volume_of(before, Some("1234abcd")), Some(found));
        // Without a UUID the device number has to do.
        assert_eq!(volume_of(before, None), None);
        assert_eq!(volume_of("3 1 0:5 / /tmp rw - tmpfs tmpfs rw", None), None);
    }

    #[test]
    fn the_subvolumes_of_a_btrfs_drive_are_told_apart() {
        let line =
            "40 1 0:31 /@home /home rw,relatime shared:9 - btrfs /dev/nvme0n1p2 rw,subvolid=257";
        let mount = Mount::read(line).unwrap();
        let of = |number| describe(&mount, || Ok(None), || Ok(number)).unwrap();
        assert_eq!(of(256).unwrap().files, Numbers::Lasting);
        assert_eq!(of(256), of(256));
        assert_ne!(of(256), of(257));
        // The UUID alone does not tell them apart.
        let gone = || Err(io::ErrorKind::NotFound.into());
        assert!(describe(&mount, || Ok(Some(DRIVE.into())), gone).is_err());
    }

    #[test]
    fn a_share_is_known_by_its_address() {
        let of = |line| volume_of(line, None).unwrap();
        let nas = of("52 29 0:47 / /mnt/nas rw - cifs //nas/My\\040films rw,serverino,rsize=4");
        let elsewhere = of("99 29 0:81 / /srv/films rw - cifs //nas/My\\040films ro");
        let other = of("52 29 0:47 / /mnt/nas rw - cifs //nas/Music rw");
        assert_eq!(nas.files, Numbers::FromServer);
        assert_eq!(nas.key, elsewhere.key);
        assert_ne!(nas.key, other.key);
    }

    #[test]
    fn shares_are_found_wherever_they_are_mounted() {
        let table = "\
1 0 8:2 / / rw - ext4 /dev/sda2 rw
2 1 0:40 / /mnt/films rw - autofs systemd-1 rw,fd=52
3 2 0:47 / /mnt/films rw - cifs //nas/films rw,serverino
4 1 0:48 / /srv/Videos/On\\040the\\040NAS rw - nfs4 nas:/videos rw
5 4 0:49 / /srv/Videos/On\\040the\\040NAS/More rw - nfs4 nas:/more rw
6 1 0:50 / /srv/Videos/Archive rw - fuse.sshfs ana@old:/videos rw
7 1 8:17 / /srv/Videos/Disk rw - fuseblk /dev/sdb1 rw
8 1 0:51 / /pool rw - fuse.mergerfs 1:2 rw
9 1 0:52 / /run/user/1000/gvfs rw - fuse.gvfsd-fuse gvfsd-fuse rw
10 1 0:53 / /media/sf_Films rw - vboxsf Films rw";
        let found = |root: &str| shares_below(Path::new(root), table);
        let whole = [PathBuf::new()];
        assert_eq!(found("/mnt/films"), whole);
        assert_eq!(found("/mnt/films/Movies"), whole);
        assert_eq!(
            found("/run/user/1000/gvfs/smb-share:server=nas,share=films/Movies"),
            whole
        );
        assert_eq!(found("/media/sf_Films"), whole);
        assert_eq!(found("/srv/Videos/On the NAS/More/Shows"), whole);
        // A folder of this computer with shares in it.
        let inside = [PathBuf::from("Archive"), PathBuf::from("On the NAS")];
        assert_eq!(found("/srv/Videos"), inside);
        for local in [
            "/srv/Videos/Disk",
            "/pool/Films",
            "/home/ana",
            "/mnt/films2",
        ] {
            assert!(found(local).is_empty(), "{local}");
        }
        assert!(shares(Path::new("/proc/self")).is_empty());
    }

    #[test]
    fn a_server_that_grants_lists_says_so() {
        let session = |capability: &str| {
            format!(
                "Servers: \n1) ConnectionId: 0x2 Hostname: nas\n\tSessions: \n\t1) Address: \
                 192.168.1.2 Uses: 1 Capability: {capability}\tSession Status: 1 \n"
            )
        };
        // Samba 4.25 and 4.19.
        assert!(grants_lists(&session("0x30006f")));
        assert!(!grants_lists(&session("0x30004f")));
        assert!(grants_lists(&(session("0x30004f") + &session("0x30006f"))));
        assert!(!grants_lists("Servers: <none>"));
        // Not on SMB.
        let here = std::env::temp_dir();
        assert!(!on_smb(&here));
        assert!(smb_modified(&here).is_err());
    }

    #[test]
    fn made_up_file_numbers_are_not_kept() {
        let files = |kind: &str, options: &str| {
            volume_of(
                &format!("60 29 0:52 / /mnt/x rw - {kind} /dev/sdb1 {options}"),
                Some("1234abcd"),
            )
            .unwrap()
            .files
        };
        for kind in ["ext4", "xfs", "ntfs3", "fuseblk", "nfs4", "zfs"] {
            assert_eq!(files(kind, "rw"), Numbers::Lasting, "{kind}");
        }
        for kind in ["exfat", "vfat", "fuse", "fuse.sshfs", "fuse.mergerfs"] {
            assert_eq!(files(kind, "rw"), Numbers::MadeUp, "{kind}");
        }
        // Linux names the option only while it uses the numbers of the server.
        let options = "rw,vers=3.1.1,nounix,serverino,mapposix,rsize=4194304";
        assert_eq!(files("cifs", options), Numbers::FromServer);
        let without = options.replace("serverino,", "");
        assert_eq!(files("cifs", &without), Numbers::OnServer);
        assert_eq!(files("smb3", &without), Numbers::OnServer);
    }

    #[test]
    fn a_place_is_counted_from_the_top_of_the_filesystem() {
        let usb =
            Mount::read("7 1 8:1 / /run/media/ana/My\\040USB rw - exfat /dev/sdb1 rw").unwrap();
        let place = |mount: &Mount, path: &str| mount.place(Path::new(path));
        assert_eq!(
            place(&usb, "/run/media/ana/My USB/Films/Heat.mkv"),
            Some("/Films/Heat.mkv".into())
        );
        assert_eq!(place(&usb, "/run/media/ana/My USB"), Some("/".into()));
        assert_eq!(place(&usb, "/run/media/ana/Other"), None);
        // The same folder through a bind mount.
        let bound = Mount::read("8 1 8:1 /Films /srv/films rw - exfat /dev/sdb1 rw").unwrap();
        assert_eq!(
            place(&bound, "/srv/films/Heat.mkv"),
            Some("/Films/Heat.mkv".into())
        );
    }

    #[test]
    fn a_file_has_one_key_however_it_is_reached() {
        let folder = std::env::temp_dir().join(format!("kc-volumes-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("film.mkv");
        fs::write(&path, "x").unwrap();
        let file = fs::File::open(&path).unwrap();
        let meta = file.metadata().unwrap();
        let direct = key(&path, &meta).unwrap();
        assert_eq!(key(&path_of(&file), &meta).unwrap(), direct);
        assert_eq!(place(&path).unwrap(), place(&path_of(&file)).unwrap());
        assert_eq!(mount_id(&path).unwrap(), mount_id(&folder).unwrap());
        let mount = mount_of(&path).unwrap().unwrap();
        assert!(folder.starts_with(&mount.point), "{mount:?}");
        let moved = folder.join("moved.mkv");
        fs::rename(&path, &moved).unwrap();
        assert_eq!(key(&moved, &fs::metadata(&moved).unwrap()).unwrap(), direct);
        // What is no longer there says nothing about the drive.
        assert!(look_up(&path).is_err());
        fs::remove_dir_all(&folder).unwrap();
        assert!(place(&moved).is_err());
    }

    #[test]
    fn unreadable_lines_are_passed_over() {
        for line in [
            "",
            "36 35 98:0 /a /b rw",
            "x 35 98:0 / / rw - ext4 /dev/a rw",
            "3 - ext4",
            "3 1 8:1 / - ext4 /dev/a rw",
        ] {
            assert_eq!(Mount::read(line), None, "{line}");
        }
    }

    #[test]
    fn the_uuid_reads_as_udev_writes_it() {
        assert_eq!(uuid_text(&[0x34, 0x12, 0xcd, 0xab]), "abcd1234");
        assert_eq!(uuid_text(&[0x0a, 0x34, 0x07, 0xde, 0x01]), "0a3407de01");
    }
}
