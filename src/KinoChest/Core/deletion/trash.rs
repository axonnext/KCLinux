//! The only path from a reviewed selection to the Trash, as the FreeDesktop.org Trash
//! specification (1.0) describes it. Nothing is ever deleted outright, and nothing is copied: a
//! file goes to the Trash of the drive that it is on.
use crate::Core::{
    axon_store::{make_private, rename_new},
    deletion::FileOutcome,
    folders::app_folders,
    media_identity, volumes,
};
use std::{
    collections::HashMap,
    ffi::{CString, OsStr, OsString},
    fs::{self, OpenOptions},
    io::{self, Write},
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
};

/// A file in the Trash has a record beside it, whose name ends with this.
const RECORD: &str = ".trashinfo";

/// Moves files and folders (with everything in them) to the Trash, one by one. One that the Trash
/// will not take (on a share that only its owner may write to, say) stays where it is, with the
/// reason. One that was not there to start with is said to be missing. Blocking: call it from
/// [`in_background`].
pub(crate) fn move_to_trash(
    root: &Path,
    root_id: &str,
    paths: &[PathBuf],
    identities: &HashMap<PathBuf, media_identity::Identity>,
) -> Vec<(PathBuf, FileOutcome)> {
    let same_drive = || !root_id.is_empty() && media_identity::check_root(root, root_id).is_ok();
    // All selected videos, including those covered by a whole folder, must
    // still be the same objects that were inspected before confirmation.
    if !paths.iter().all(|p| identities.contains_key(p))
        || identities
            .iter()
            .any(|(path, id)| !id.unchanged(root, path))
        || !same_drive()
    {
        return paths
            .iter()
            .map(|p| {
                (
                    p.clone(),
                    FileOutcome::Failed(
                        "The selection changed. Nothing was moved. Rescan and choose again.".into(),
                    ),
                )
            })
            .collect();
    }
    let bins = Bins::of_this_user();
    let results: Vec<_> = paths
        .iter()
        .map(|path| match &bins {
            Ok(bins) => bins.take(path),
            Err(error) => Err(io::Error::other(error.to_string())),
        })
        .collect();
    let reachable = same_drive() && root.is_dir();
    paths
        .iter()
        .zip(results)
        .map(|(path, result)| (path.clone(), what_became_of(path, result, reachable)))
        .collect()
}

/// Looks at the item after the move, which is certain only while the library's folder is
/// `reachable`: on a drive that went to sleep or was unplugged, everything looks gone.
fn what_became_of(path: &Path, result: io::Result<()>, reachable: bool) -> FileOutcome {
    let missing = |error: &io::Error| error.kind() == io::ErrorKind::NotFound;
    match (result, fs::symlink_metadata(path)) {
        _ if !reachable => FileOutcome::Unknown,
        (Err(e), Err(gone)) if missing(&e) && missing(&gone) => FileOutcome::Missing,
        (Err(reason), _) => FileOutcome::Failed(reason.to_string()),
        (Ok(()), Ok(_)) => FileOutcome::Failed("it is still there".into()),
        (Ok(()), Err(gone)) if missing(&gone) => FileOutcome::Moved,
        (Ok(()), Err(e)) => FileOutcome::Failed(format!("could not confirm the move: {e}")),
    }
}

/// Whether there is a Trash for the file at `path`, or KinoChest can make one. There is none on a
/// share whose top folder only its owner may write to, or on a drive that is mounted to be read
/// only. The question speaks of that, and Proceed still tries. Blocking.
pub(crate) fn has_trash(path: &Path) -> bool {
    Bins::of_this_user()
        .and_then(|bins| bins.takes(path))
        .unwrap_or(true)
}

/// The folders that this user's deleted files go to.
struct Bins {
    /// The user's own (`~/.local/share/Trash`), for what is on the same drive as the home folder.
    home: PathBuf,
    user: u32,
}

impl Bins {
    fn of_this_user() -> io::Result<Self> {
        Ok(Self {
            home: app_folders()?.data.with_file_name("Trash"),
            // SAFETY: getuid takes nothing and always succeeds.
            user: unsafe { libc::getuid() },
        })
    }

    fn take(&self, path: &Path) -> io::Result<()> {
        fs::symlink_metadata(path)?;
        let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
            return Err(io::Error::other("it is not in a folder"));
        };
        // Where a file is does not depend on the links that lead to it.
        let folder = folder.canonicalize()?;
        let path = folder.join(name);
        let Some(top) = self.top_of_drive(&folder)? else {
            return put(&path, &self.home, None);
        };
        let (own, provided) = self.on_drive(top);
        if let Some(provided) = provided
            && put(&path, &provided, Some(top)).is_ok()
        {
            return Ok(());
        }
        if self.is_foreign(&own) {
            return Err(io::Error::other(format!(
                "{} belongs to another user",
                own.display()
            )));
        }
        put(&path, &own, Some(top))
    }

    /// Whether one of the folders is there for the file at `path`, or can be made.
    fn takes(&self, path: &Path) -> io::Result<bool> {
        let folder = path.parent().unwrap_or(path).canonicalize()?;
        let Some(top) = self.top_of_drive(&folder)? else {
            return Ok(can_be_filled(&self.home));
        };
        let (own, provided) = self.on_drive(top);
        Ok(provided.is_some_and(|bin| can_be_filled(&bin))
            || (!self.is_foreign(&own) && can_be_filled(&own)))
    }

    /// The top folder of the drive that `folder` is on, or `None` on that of the home folder.
    fn top_of_drive<'a>(&self, folder: &'a Path) -> io::Result<Option<&'a Path>> {
        let drive = mounted(folder)?;
        let home = self.home.ancestors().find_map(|dir| mounted(dir).ok());
        if home == Some(drive) {
            return Ok(None);
        }
        let same = |dir: &&Path| mounted(dir).is_ok_and(|found| found == drive);
        Ok(folder.ancestors().take_while(same).last().or(Some(folder)))
    }

    /// Anyone can make a folder on some drives. Never give the files to someone else.
    fn is_foreign(&self, own: &Path) -> bool {
        fs::symlink_metadata(own)
            .is_ok_and(|meta| !(meta.is_dir() && [0, self.user].contains(&meta.uid())))
    }

    /// This user's Trash at the top of a drive, and the one in the folder that an administrator can
    /// provide for everyone. That has to be a real folder with the sticky bit, or someone else could
    /// empty it.
    fn on_drive(&self, top: &Path) -> (PathBuf, Option<PathBuf>) {
        let shared = top.join(".Trash");
        let provided = fs::symlink_metadata(&shared)
            .is_ok_and(|meta| meta.is_dir() && meta.mode() & libc::S_ISVTX != 0);
        (
            top.join(format!(".Trash-{}", self.user)),
            provided.then(|| shared.join(self.user.to_string())),
        )
    }
}

/// Whether this user may write to a folder, or to the one that it would be made in.
fn can_be_filled(folder: &Path) -> bool {
    let there = folder.ancestors().find(|dir| dir.exists());
    let Some(name) = there.and_then(|dir| CString::new(dir.as_os_str().as_bytes()).ok()) else {
        return false;
    };
    let wanted = libc::W_OK | libc::X_OK;
    // SAFETY: name is NUL-terminated and lives until the call returns.
    unsafe { libc::faccessat(libc::AT_FDCWD, name.as_ptr(), wanted, libc::AT_EACCESS) == 0 }
}

/// What two folders must have in common for a file to be moved from one to the other: the
/// filesystem, and the place that it is mounted at.
fn mounted(folder: &Path) -> io::Result<(u64, u64)> {
    let device = fs::metadata(folder)?.dev();
    Ok((device, volumes::mount_id(folder).unwrap_or(0)))
}

/// Moves `path` into `bin`. Its record says where it came from: the full path in the user's own
/// Trash, and the path from the top of the drive in one that is on the drive.
fn put(path: &Path, bin: &Path, top: Option<&Path>) -> io::Result<()> {
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::other("it has no name"))?;
    let origin = match top {
        Some(top) => path
            .strip_prefix(top)
            .map_err(|_| io::Error::other("it is outside its drive"))?,
        None => path,
    };
    let record = format!(
        "[Trash Info]\nPath={}\nDeletionDate={}\n",
        encoded(origin),
        local_time()?
    );
    let (files, info) = (bin.join("files"), bin.join("info"));
    make_private(&files)
        .and_then(|()| make_private(&info))
        .map_err(|e| {
            let reason = format!(
                "there is no Trash at {} and none could be made ({e})",
                bin.display()
            );
            io::Error::other(reason)
        })?;
    for copy in 1..10_000_u32 {
        let taken = numbered(name, copy);
        let mut record_name = taken.clone();
        record_name.push(RECORD);
        let record_path = info.join(record_name);
        // The record reserves the name, and has to be there before the file is.
        let mut file = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&record_path)
        {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            result => result?,
        };
        let placed = file
            .write_all(record.as_bytes())
            .and_then(|()| rename_new(path, &files.join(&taken)));
        let Err(e) = placed else { return Ok(()) };
        let _ = fs::remove_file(&record_path);
        match e.kind() {
            // A file without a record has the name.
            io::ErrorKind::AlreadyExists => {}
            io::ErrorKind::CrossesDevices => {
                return Err(io::Error::other(
                    "it is on another filesystem than the drive’s Trash",
                ));
            }
            _ => return Err(e),
        }
    }
    Err(io::Error::other(
        "the Trash holds too many files of this name",
    ))
}

/// `Film.mkv`, `Film.2.mkv`, `Film.3.mkv` …, each short enough for the name of its record as well.
fn numbered(name: &OsStr, copy: u32) -> OsString {
    const LONGEST: usize = 255 - RECORD.len();
    let mut end = OsString::new();
    if copy > 1 {
        end.push(format!(".{copy}"));
    }
    let mut stem = name.as_bytes();
    // The dot in the name of a folder can come before many words.
    if let Some(extension) = Path::new(name).extension().filter(|e| e.len() < 16) {
        stem = &stem[..stem.len() - extension.len() - 1];
        end.push(".");
        end.push(extension);
    }
    let mut len = stem.len().min(LONGEST - end.len());
    while len < stem.len() && len > 0 && stem[len] & 0xC0 == 0x80 {
        // Never cut a letter in two.
        len -= 1;
    }
    let mut taken = OsString::from_vec(stem[..len].to_vec());
    taken.push(end);
    taken
}

/// A path as a record holds it: every byte but the plainest as `%XX`.
fn encoded(path: &Path) -> String {
    use std::fmt::Write;
    let mut text = String::new();
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            text.push(char::from(byte));
        } else {
            let _ = write!(text, "%{byte:02X}");
        }
    }
    text
}

/// The time now on the user's clock, as `YYYY-MM-DDThh:mm:ss`.
fn local_time() -> io::Result<String> {
    // SAFETY: time only returns a number when it is given no place for it.
    let now = unsafe { libc::time(std::ptr::null_mut()) };
    // SAFETY: a zeroed tm is valid. localtime_r fills it and keeps no reference to either.
    let mut day: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&now, &mut day) }.is_null() {
        return Err(io::Error::last_os_error());
    }
    Ok(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        day.tm_year + 1900,
        day.tm_mon + 1,
        day.tm_mday,
        day.tm_hour,
        day.tm_min,
        day.tm_sec
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::unix::fs::{PermissionsExt, symlink},
        time::{SystemTime, UNIX_EPOCH},
    };

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(base: &Path) -> Self {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = base.join(format!("kc-trash-{}-{stamp}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path.canonicalize().unwrap())
        }

        fn file(&self, name: &str, text: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
            path
        }

        fn bins(&self) -> Bins {
            Bins {
                home: self.0.join("share/Trash"),
                // SAFETY: getuid takes nothing and always succeeds.
                user: unsafe { libc::getuid() },
            }
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn scratch() -> Scratch {
        Scratch::new(&std::env::temp_dir())
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut found: Vec<_> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        found.sort();
        found
    }

    /// Where the record of `name` in `bin` says that it came from.
    fn origin(bin: &Path, name: &str) -> String {
        let text = fs::read_to_string(bin.join("info").join(format!("{name}{RECORD}"))).unwrap();
        let lines: Vec<_> = text.lines().collect();
        let [head, path, date] = lines[..] else {
            panic!("{text}")
        };
        assert_eq!(head, "[Trash Info]");
        let date = date.strip_prefix("DeletionDate=").unwrap();
        let shape: String = date
            .chars()
            .map(|c| if c.is_ascii_digit() { '0' } else { c })
            .collect();
        assert_eq!(shape, "0000-00-00T00:00:00");
        path.strip_prefix("Path=").unwrap().to_owned()
    }

    #[test]
    fn a_file_goes_to_the_trash_with_a_record_of_its_place() {
        let scratch = scratch();
        let bins = scratch.bins();
        let film = scratch.file("Films/Été 100%.mkv", "film");
        bins.take(&film).unwrap();
        assert!(!film.exists());
        assert_eq!(names(&bins.home.join("files")), ["Été 100%.mkv"]);
        assert_eq!(
            fs::read_to_string(bins.home.join("files/Été 100%.mkv")).unwrap(),
            "film"
        );
        assert_eq!(
            origin(&bins.home, "Été 100%.mkv"),
            format!("{}/Films/%C3%89t%C3%A9%20100%25.mkv", scratch.0.display())
        );
        for folder in ["", "files", "info"] {
            let mode = fs::metadata(bins.home.join(folder)).unwrap().permissions();
            assert_eq!(mode.mode() & 0o777, 0o700);
        }
    }

    #[test]
    fn a_folder_goes_whole_and_is_recorded_once() {
        let scratch = scratch();
        let bins = scratch.bins();
        scratch.file("Films/Arrival (2016)/Arrival.mkv", "film");
        scratch.file("Films/Arrival (2016)/Subs/en.srt", "text");
        bins.take(&scratch.0.join("Films/Arrival (2016)")).unwrap();
        assert!(names(&scratch.0.join("Films")).is_empty());
        let moved = bins.home.join("files/Arrival (2016)");
        assert_eq!(names(&moved), ["Arrival.mkv", "Subs"]);
        assert!(moved.join("Subs/en.srt").is_file());
        assert_eq!(names(&bins.home.join("info")).len(), 1);
    }

    #[test]
    fn nothing_in_the_trash_is_ever_replaced() {
        let scratch = scratch();
        let bins = scratch.bins();
        // Someone moved a file here by hand, and a record was left behind.
        scratch.file("share/Trash/files/Film.mkv", "by hand");
        scratch.file("share/Trash/info/Film.2.mkv.trashinfo", "left behind");
        for text in ["first", "second"] {
            bins.take(&scratch.file("Films/Film.mkv", text)).unwrap();
        }
        let files = bins.home.join("files");
        assert_eq!(names(&files), ["Film.3.mkv", "Film.4.mkv", "Film.mkv"]);
        let text = |name| fs::read_to_string(files.join(name)).unwrap();
        assert_eq!(text("Film.mkv"), "by hand");
        assert_eq!(text("Film.3.mkv"), "first");
        assert_eq!(text("Film.4.mkv"), "second");
        assert_eq!(
            names(&bins.home.join("info")),
            [
                "Film.2.mkv.trashinfo",
                "Film.3.mkv.trashinfo",
                "Film.4.mkv.trashinfo"
            ]
        );
    }

    #[test]
    fn a_drive_that_went_away_leaves_the_answer_open() {
        let scratch = scratch();
        let gone = scratch.0.join("Gone.mkv");
        let film = scratch.file("Film.mkv", "film");
        let missing = || Err(io::ErrorKind::NotFound.into());
        assert_eq!(what_became_of(&gone, Ok(()), true), FileOutcome::Moved);
        assert_eq!(what_became_of(&gone, missing(), true), FileOutcome::Missing);
        assert_eq!(
            what_became_of(&film, Err(io::Error::other("the drive is full")), true),
            FileOutcome::Failed("the drive is full".into())
        );
        assert_eq!(
            what_became_of(&film, Ok(()), true),
            FileOutcome::Failed("it is still there".into())
        );
        for result in [Ok(()), missing()] {
            assert_eq!(what_became_of(&gone, result, false), FileOutcome::Unknown);
        }
    }

    #[test]
    fn a_trash_that_cannot_be_made_is_known_before() {
        let scratch = scratch();
        let bins = scratch.bins();
        let film = scratch.file("Films/Film.mkv", "film");
        assert!(bins.takes(&film).unwrap());
        assert!(!bins.home.exists());
        // An administrator may write anywhere.
        if bins.user != 0 {
            let closed = scratch.0.join("Closed");
            fs::create_dir(&closed).unwrap();
            fs::set_permissions(&closed, fs::Permissions::from_mode(0o500)).unwrap();
            assert!(!can_be_filled(&closed.join(".Trash-1000")));
        }
        // The one on a drive has to be this user's own.
        let own = scratch.0.join(".Trash-1000");
        assert!(!bins.is_foreign(&own));
        fs::create_dir(&own).unwrap();
        assert!(!bins.is_foreign(&own));
        fs::remove_dir(&own).unwrap();
        fs::write(&own, "in the way").unwrap();
        assert!(bins.is_foreign(&own));
    }

    #[test]
    fn a_missing_file_leaves_no_record() {
        let scratch = scratch();
        let bins = scratch.bins();
        let error = bins.take(&scratch.0.join("Gone.mkv")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert!(!bins.home.exists());
    }

    #[test]
    fn a_link_to_the_library_does_not_change_the_recorded_place() {
        let scratch = scratch();
        let bins = scratch.bins();
        scratch.file("Drive/Films/Film.mkv", "film");
        symlink(scratch.0.join("Drive"), scratch.0.join("Link")).unwrap();
        bins.take(&scratch.0.join("Link/Films/Film.mkv")).unwrap();
        assert_eq!(
            origin(&bins.home, "Film.mkv"),
            format!("{}/Drive/Films/Film.mkv", scratch.0.display())
        );
    }

    #[test]
    fn a_long_name_leaves_room_for_its_record() {
        let scratch = scratch();
        let bins = scratch.bins();
        let name = format!("{}.mkv", "é".repeat(125));
        assert_eq!(name.len(), 254);
        for _ in 0..2 {
            bins.take(&scratch.file(&name, "film")).unwrap();
        }
        let kept = names(&bins.home.join("files"));
        assert_eq!(kept.len(), 2);
        assert!(kept[0].ends_with("é.2.mkv") && kept[1].ends_with("é.mkv"));
        assert!(kept.iter().all(|name| name.len() + RECORD.len() <= 255));
        assert!(origin(&bins.home, &kept[1]).ends_with(&format!("{}.mkv", "%C3%A9".repeat(125))));
        let folder = OsString::from(format!("No. {}", "x".repeat(251)));
        assert_eq!(numbered(&folder, 7).len(), 255 - RECORD.len());
        assert!(numbered(&folder, 7).to_str().unwrap().ends_with("x.7"));
        assert_eq!(numbered(OsStr::new(".hidden"), 2), ".hidden.2");
    }

    #[test]
    fn a_drive_keeps_its_own_trash_with_paths_from_its_top() {
        let scratch = scratch();
        let top = scratch.0.join("Drive");
        let bins = scratch.bins();
        let film = scratch.file("Drive/Films/A film.mkv", "film");
        let (own, provided) = bins.on_drive(&top);
        assert_eq!(own, top.join(format!(".Trash-{}", bins.user)));
        assert_eq!(provided, None);
        put(&film, &own, Some(&top)).unwrap();
        assert_eq!(origin(&own, "A film.mkv"), "Films/A%20film.mkv");

        // A folder for every user counts only if nobody can empty that of another one.
        let shared = top.join(".Trash");
        fs::create_dir(&shared).unwrap();
        let set = |mode| fs::set_permissions(&shared, fs::Permissions::from_mode(mode)).unwrap();
        set(0o777);
        assert_eq!(bins.on_drive(&top).1, None);
        set(0o1777);
        assert_eq!(
            bins.on_drive(&top).1,
            Some(shared.join(bins.user.to_string()))
        );
        fs::rename(&shared, top.join("elsewhere")).unwrap();
        symlink("elsewhere", &shared).unwrap();
        assert_eq!(bins.on_drive(&top).1, None);
    }

    #[test]
    fn a_file_on_another_drive_stays_on_that_drive() {
        let shared_memory = Path::new("/dev/shm");
        let home = scratch();
        if !shared_memory.is_dir() || mounted(shared_memory).ok() == mounted(&home.0).ok() {
            return;
        }
        let drive = Scratch::new(shared_memory);
        let bins = home.bins();
        let own = shared_memory.join(format!(".Trash-{}", bins.user));
        let ours = !own.exists();
        let film = drive.file("Films/Film.mkv", "film");
        bins.take(&film).unwrap();
        assert!(!film.exists());
        assert!(!bins.home.exists());
        let inside = format!(
            "{}/",
            drive.0.strip_prefix(shared_memory).unwrap().display()
        );
        let found: Vec<_> = names(&own.join("files"))
            .into_iter()
            .filter(|name| origin(&own, name).starts_with(&inside))
            .collect();
        assert_eq!(found.len(), 1);
        fs::remove_file(own.join("files").join(&found[0])).unwrap();
        fs::remove_file(own.join("info").join(format!("{}{RECORD}", found[0]))).unwrap();
        if ours {
            fs::remove_dir_all(own).unwrap();
        }
    }

    #[test]
    fn the_reason_names_the_trash_that_could_not_be_made() {
        let scratch = scratch();
        let bins = scratch.bins();
        let film = scratch.file("Film.mkv", "film");
        fs::write(scratch.0.join("share"), "in the way").unwrap();
        let error = bins.take(&film).unwrap_err().to_string();
        assert!(
            error.contains(bins.home.to_str().unwrap()) && error.contains("no Trash"),
            "{error}"
        );
        assert!(film.is_file());
    }
}
