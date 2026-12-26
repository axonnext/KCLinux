//! Files read and replaced whole. A replacement is complete on the drive before it takes the name.
use super::*;
use std::{
    ffi::CString,
    os::unix::{
        ffi::OsStrExt,
        fs::{OpenOptionsExt, PermissionsExt},
    },
};

/// Renames without ever replacing what is there.
pub(crate) fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    let text = |path: &Path| CString::new(path.as_os_str().as_bytes()).map_err(io::Error::other);
    let (source, target) = (text(from)?, text(to)?);
    // SAFETY: both paths are NUL-terminated and live until the call returns.
    let result = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            source.as_ptr(),
            libc::AT_FDCWD,
            target.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if result == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    // Some filesystems, network ones above all, do not know the flag.
    if matches!(error.raw_os_error(), Some(libc::EINVAL | libc::ENOSYS)) {
        return match fs::symlink_metadata(to) {
            Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
            Err(_) => fs::rename(from, to),
        };
    }
    Err(error)
}

/// Reserve a private file next to the destination.
fn new_sibling(path: &Path, purpose: &str) -> io::Result<(PathBuf, File)> {
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    let mode = match fs::metadata(path) {
        Ok(meta) => meta.permissions().mode() & 0o600,
        Err(err) if err.kind() == io::ErrorKind::NotFound => 0o600,
        Err(err) => return Err(err),
    };
    options.mode(mode);
    loop {
        let mut name = path
            .file_name()
            .ok_or(io::ErrorKind::InvalidInput)?
            .to_owned();
        let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
        name.push(format!(
            ".{purpose}-{}-{}-{serial}",
            unix_now(),
            std::process::id()
        ));
        let sibling = path.with_file_name(name);
        match options.open(&sibling) {
            Ok(file) => return Ok((sibling, file)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
}

pub(crate) fn sync_parent(path: &Path) -> io::Result<()> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    File::open(dir)?.sync_all()
}

/// Keep the original create handle open while checking the sibling's name.
/// A replacement must neither be published nor removed during cleanup.
pub(crate) fn owns_sibling(path: &Path, file: &File) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file())
        && media_identity::same_object(file, path)
}

/// Stage and flush the new bytes before checking that the source revision is still current.
/// No expensive serialization or file copy should separate that check from the rename.
pub(super) fn atomic_write(
    path: &Path,
    content: &[u8],
    verify: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    let (tmp, mut file) = new_sibling(path, "tmp")?;
    let written = file.write_all(content).and_then(|()| file.sync_all());
    let publish = || {
        verify()?;
        if !owns_sibling(&tmp, &file) {
            return Err(io::Error::other("The staged settings file was replaced."));
        }
        // A rename onto a link replaces the link itself, even if reading
        // through it returned the exact revision we expected.
        match fs::symlink_metadata(path) {
            Ok(meta) if !meta.is_file() => {
                return Err(io::Error::other("The settings path is not a regular file."));
            }
            Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err),
            _ => {}
        }
        fs::rename(&tmp, path)
    };
    if let Err(err) = written.and_then(|()| publish()) {
        if owns_sibling(&tmp, &file) {
            let _ = fs::remove_file(tmp);
        }
        return Err(err);
    }
    drop(file);
    sync_parent(path).map_err(|err| {
        io::Error::other(format!(
            "the file was replaced, but its directory could not be flushed: {err}"
        ))
    })
}

/// Keep a durable, exclusively created copy. Never truncate an earlier recovery copy.
pub(super) fn write_backup(
    path: &Path,
    purpose: &str,
    mut original: impl Read,
) -> io::Result<PathBuf> {
    let (backup, mut copy) = new_sibling(path, purpose)?;
    let saved = io::copy(&mut original, &mut copy).and_then(|_| copy.sync_all());
    if let Err(err) = saved {
        if owns_sibling(&backup, &copy) {
            let _ = fs::remove_file(backup);
        }
        return Err(err);
    }
    if !owns_sibling(&backup, &copy) {
        return Err(io::Error::other("The settings backup was replaced."));
    }
    drop(copy);
    sync_parent(&backup)?;
    Ok(backup)
}

/// Only regular files can hold a settings revision. Opening a FIFO
/// without this flag can stall startup or the settings worker indefinitely.
pub(super) fn open_settings_file(path: &Path) -> io::Result<File> {
    let file = match media_identity::read_options().open(path) {
        // A link whose target is offline still occupies its settings path.
        // Only a missing directory entry counts as a confirmed removal.
        Err(err) if err.kind() == io::ErrorKind::NotFound => match fs::symlink_metadata(path) {
            Ok(_) => return Err(io::Error::other("The settings file is unavailable.")),
            Err(other) => return Err(other),
        },
        result => result?,
    };
    if !file.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected a regular settings file.",
        ));
    }
    Ok(file)
}

pub(super) fn backup_unreadable_file(path: &Path) -> io::Result<PathBuf> {
    write_backup(path, "unreadable", open_settings_file(path)?)
}

pub(super) fn same_file_bytes(first: &Path, second: &Path) -> io::Result<bool> {
    use std::io::{BufRead, BufReader};
    let mut a = BufReader::new(open_settings_file(first)?);
    let mut b = BufReader::new(open_settings_file(second)?);
    loop {
        let left = a.fill_buf()?;
        let right = b.fill_buf()?;
        let len = left.len().min(right.len());
        if len == 0 {
            return Ok(left.is_empty() && right.is_empty());
        }
        if left[..len] != right[..len] {
            return Ok(false);
        }
        a.consume(len);
        b.consume(len);
    }
}

/// Compare with the bytes actually parsed, including a possible BOM or invalid UTF-8.
/// Use a bounded buffer even if a much larger document has since appeared in its place.
pub(super) fn verify_revision(path: &Path, expected: Option<&[u8]>) -> io::Result<()> {
    use std::io::{BufRead, BufReader};
    let changed = || {
        io::Error::other(format!(
            "{} changed while it was being read. Retry the operation.",
            path.display()
        ))
    };
    let mut file = match open_settings_file(path) {
        Ok(file) => BufReader::new(file),
        Err(e) if e.kind() == io::ErrorKind::NotFound && expected.is_none() => return Ok(()),
        Err(e) => return Err(e),
    };
    let mut remaining = expected.ok_or_else(changed)?;
    loop {
        let chunk = file.fill_buf()?;
        if chunk.is_empty() {
            return if remaining.is_empty() {
                Ok(())
            } else {
                Err(changed())
            };
        }
        remaining = remaining.strip_prefix(chunk).ok_or_else(changed)?;
        let len = chunk.len();
        file.consume(len);
    }
}

/// Bound file reads before allocating a string or invoking the parser. Allow room for an
/// optional three-byte UTF-8 BOM and one byte to distinguish an oversized revision.
fn read_axon_bytes(path: &Path) -> io::Result<Vec<u8>> {
    let limit = axon_parser_options().limits.max_input;
    let mut bytes = Vec::new();
    open_settings_file(path)?
        .take(limit as u64 + 4)
        .read_to_end(&mut bytes)?;
    if bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes).len() > limit {
        return Err(io::Error::new(
            io::ErrorKind::FileTooLarge,
            "AXON input limit exceeded",
        ));
    }
    Ok(bytes)
}

pub(super) fn read_axon_text(path: &Path) -> io::Result<String> {
    String::from_utf8(read_axon_bytes(path)?)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "not UTF-8 text"))
}

/// An editor may move the old file aside before publishing its replacement.
/// Only previously seen files need this check. Other errors propagate.
pub(super) fn read_if_present(path: &Path, confirm_removal: bool) -> io::Result<Option<String>> {
    let attempts = if confirm_removal {
        SETTINGS_READ_ATTEMPTS
    } else {
        1
    };
    for attempt in 1..=attempts {
        match read_axon_text(path) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                if attempt < attempts {
                    thread::sleep(SETTINGS_READ_PAUSE);
                }
            }
            result => return result.map(Some),
        }
    }
    Ok(None)
}
