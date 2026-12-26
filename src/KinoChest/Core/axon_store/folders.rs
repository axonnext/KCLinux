//! The settings and keys files in KinoChest's folders, and the lock on the library. What the package
//! installs is read from the `share` folder beside the program's own.
use super::*;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};

/// Makes a folder of KinoChest's own, and those above it, for this user alone. One that is there
/// stays as it is, and may be a link to a folder elsewhere.
pub(crate) fn make_private(folder: &Path) -> io::Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)
}

impl AppFolders {
    pub fn settings(&self) -> PathBuf {
        self.config.join(CONFIG_AXN2_FILE)
    }

    /// Holds the library for this program until the file is closed. Every library is written by one
    /// KinoChest at a time.
    pub(crate) fn lock_library(&self) -> io::Result<File> {
        make_private(&self.config)?;
        make_private(&self.data)?;
        let path = self.data.join(LOCK_FILE);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            // Never wait for a pipe or write through a link in the file's place.
            .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
            .open(&path)?;
        file.try_lock().map_err(|error| match error {
            fs::TryLockError::WouldBlock => {
                io::Error::new(io::ErrorKind::WouldBlock, "KinoChest is already open.")
            }
            fs::TryLockError::Error(error) => error,
        })?;
        if !media_identity::single_link(&file)? || !owns_sibling(&path, &file) {
            return Err(io::Error::other(
                "The KinoChest lock file is linked or was replaced.",
            ));
        }
        Ok(file)
    }
}

/// What the package installs as `name` in its `share` folder, which is beside the folder of the
/// program: `/usr/bin` and `/usr/share`. A build has the two in `target`.
pub(crate) fn installed(name: &str) -> Option<PathBuf> {
    installed_beside(&std::env::current_exe().ok()?, name)
}

pub(super) fn installed_beside(program: &Path, name: &str) -> Option<PathBuf> {
    let prefix = program.parent()?.parent()?;
    Some(prefix.join("share").join(name))
}

/// Where the keys are: beside the settings file. The file is written only once there are keys to
/// keep, and one that was copied there before KinoChest first started is read, not replaced.
pub fn keys_file_path(config_path: &Path) -> PathBuf {
    config_path.with_file_name(KEYS_AXN2_FILE)
}
