//! The documents' files. One is replaced through a temporary file that is read back first.
use super::*;
use std::os::unix::fs::OpenOptionsExt;

/// A temporary file's name begins and ends with these, the process ID and a serial between.
const TEMP_PREFIX: &str = ".kinochest-";

const TEMP_SUFFIX: &str = ".tmp";

/// A regular file, not a link.
fn plain_file(meta: &fs::Metadata) -> bool {
    meta.is_file()
}

/// What a document's text was when it was last read or written. A later read that finds the
/// same text finds the same videos, however the file's times were kept.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Stamp {
    len: usize,
    hash: u64,
}

pub(super) fn stamp_of(text: &str) -> Stamp {
    Stamp {
        len: text.len(),
        hash: crate::Core::posters::fnv1a64(text),
    }
}

/// The text of the document at `path`; `None` when there is none. Why it cannot be read is said
/// as a sentence.
pub(super) fn read_text(path: &Path) -> Result<Option<String>, String> {
    match fs::symlink_metadata(path) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("It could not be opened ({err}).")),
        Ok(meta) if !plain_file(&meta) => return Err("It is not a regular file.".into()),
        Ok(_) => {}
    }
    let file = match crate::Core::media_identity::read_options().open(path) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("It could not be opened ({err}).")),
        Ok(file) => file,
    };
    let unreadable = |err: io::Error| format!("It could not be read ({err}).");
    let meta = file.metadata().map_err(unreadable)?;
    if !meta.is_file() {
        return Err("It is not a regular file.".into());
    }
    if meta.len() > LARGEST_FILE {
        return Err("It is larger than 1 GiB.".into());
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    (&file)
        .take(LARGEST_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(unreadable)?;
    if bytes.len() as u64 > LARGEST_FILE {
        return Err("It is larger than 1 GiB.".into());
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| "It is not UTF-8 text.".to_string())
}

/// Why the document at `path` stops a library being read.
pub(super) fn unreadable(path: &Path, reason: &str) -> String {
    format!(
        "The catalogue file {} cannot be used. {reason} Correct the file, or move it out of the \
         catalogue folder to catalogue the library afresh.",
        path.display()
    )
}

/// Why the document at `path` stops the open library being saved. Moved out of the folder, the
/// document is written again from the open library (see [`NO_DOCUMENT`]).
pub(super) fn unsaveable(path: &Path, reason: &str) -> String {
    format!(
        "The catalogue file {} cannot be used. {reason} Correct the file, or move it out of the \
         catalogue folder for KinoChest to write it again from the open library.",
        path.display()
    )
}

/// Why a save of some of a library's videos failed when the library's document was not there
/// to change: it was moved or deleted after the library opened. The open library is then
/// saved whole instead.
pub(crate) const NO_DOCUMENT: &str = "Its catalogue file has been moved or deleted.";

/// Creates a new temporary file in `folder`, open to write and read back.
fn new_temp(folder: &Path) -> io::Result<(PathBuf, File)> {
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let mut options = fs::OpenOptions::new();
    options.read(true).write(true).create_new(true).mode(0o600);
    loop {
        let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
        let path = folder.join(format!(
            "{TEMP_PREFIX}{}-{serial}{TEMP_SUFFIX}",
            std::process::id()
        ));
        match options.open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
}

/// The process that made a temporary file in the catalogue folder, from its name; `None` for
/// any other name.
pub(super) fn temp_owner(name: &str) -> Option<u32> {
    let (pid, serial) = name
        .strip_prefix(TEMP_PREFIX)?
        .strip_suffix(TEMP_SUFFIX)?
        .split_once('-')?;
    let (pid, serial) = (pid.parse::<u32>().ok()?, serial.parse::<u64>().ok()?);
    (name == format!("{TEMP_PREFIX}{pid}-{serial}{TEMP_SUFFIX}")).then_some(pid)
}

/// Compare every byte and require EOF at the expected position. A second
/// library-sized byte vector need not be resident during the disk check.
pub(crate) fn verify_bytes(mut file: impl Read, text: &[u8]) -> io::Result<()> {
    let mismatch =
        || io::Error::other("The new catalogue file did not read back as it was written.");
    let mut buffer = vec![0; text.len().clamp(1, 64 * 1024)];
    for expected in text.chunks(buffer.len()) {
        let bytes = &mut buffer[..expected.len()];
        file.read_exact(bytes)?;
        if bytes != expected {
            return Err(mismatch());
        }
    }
    if file.read(&mut buffer[..1])? != 0 {
        return Err(mismatch());
    }
    Ok(())
}

/// Replaces the document at `path` with `text`: written to a temporary file in `folder`,
/// flushed, read back, and only then renamed over the document, so the document is always
/// either the old text or the new.
pub(super) fn replace_file(folder: &Path, path: &Path, text: &[u8]) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if !plain_file(&meta) => {
            return Err(io::Error::other(
                "The catalogue file is not a regular file.",
            ));
        }
        Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err),
        _ => {}
    }
    let (temp, mut file) = new_temp(folder)?;
    let result = (|| {
        file.write_all(text)?;
        file.sync_all()?;
        file.rewind()?;
        verify_bytes(&file, text)?;
        if !axon_store::owns_sibling(&temp, &file) {
            return Err(io::Error::other(
                "The new catalogue file was replaced before it could be used.",
            ));
        }
        fs::rename(&temp, path)
    })();
    if let Err(err) = result {
        if axon_store::owns_sibling(&temp, &file) {
            let _ = fs::remove_file(&temp);
        }
        return Err(err);
    }
    drop(file);
    axon_store::sync_parent(path)
}
