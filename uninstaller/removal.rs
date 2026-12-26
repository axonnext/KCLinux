//! What KinoChest keeps for the user, and its removal: the settings and keys, the catalogues with
//! their watched history, the posters, and copies of its entries in the applications menu.
//!
//! Everything is looked at before anything is deleted. A library that is open, a movie or
//! television file among KinoChest's own, or a folder that the user may not change stops the
//! removal with nothing changed.
use crate::{
    folders::{AppFolders, LOCK_FILE},
    video_files::{VideoExtension, video_extension},
};
use std::{
    ffi::{CString, OsStr},
    fs::{self, File, Metadata, OpenOptions, TryLockError},
    io::{self, ErrorKind},
    os::unix::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
};

/// The entries that the package adds to the applications menu.
const ENTRIES: [&str; 3] = [
    "io.github.axonnext.KinoChest.desktop",
    "io.github.axonnext.KinoChest.Help.desktop",
    "io.github.axonnext.KinoChest.Uninstall.desktop",
];

/// How the names of what KinoChest puts in its folders begin.
const OWN: [&str; 6] = [
    "settings.axn2",
    "keys.axn2",
    "catalogue",
    "posters",
    LOCK_FILE,
    "Help-",
];

/// All that is deleted. KinoChest cannot open its library while this is kept.
pub struct Removal {
    items: Vec<PathBuf>,
    _library: Option<Held>,
}

/// The library's lock. It is given back at once, even if a program that is just being started still
/// has a copy of the open file.
struct Held(File);

impl Drop for Held {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

impl Removal {
    /// Finds what there is in KinoChest's folders, and the copies of its menu entries in
    /// `entries_in`. An error says what has to be done first.
    pub fn find(folders: &AppFolders, entries_in: &[PathBuf]) -> Result<Self, String> {
        let library = hold(&folders.data.join(LOCK_FILE))?;
        let mut items = Vec::new();
        for folder in [&folders.config, &folders.data, &folders.cache] {
            let Some(found) = look(folder)? else {
                continue;
            };
            if found.is_symlink() {
                // The user keeps this one elsewhere. Whatever else is there is not KinoChest's.
                for item in own_files(folder)? {
                    check(&item)?;
                    items.push(item);
                }
            } else {
                check(folder)?;
            }
            items.push(folder.clone());
        }
        for (folder, name) in entries_in
            .iter()
            .flat_map(|folder| ENTRIES.map(|name| (folder, name)))
        {
            let entry = folder.join(name);
            if look(&entry)?.is_some_and(|found| !found.is_dir()) {
                items.push(entry);
            }
        }
        Ok(Self {
            items,
            _library: library,
        })
    }

    pub fn items(&self) -> &[PathBuf] {
        &self.items
    }

    /// Deletes all of it. A link is deleted, and never followed. An error names what is left.
    pub fn delete(self) -> Result<(), String> {
        let mut failed = Vec::new();
        for item in &self.items {
            if let Err(error) = delete(item)
                && error.kind() != ErrorKind::NotFound
            {
                failed.push(format!("{} ({error})", item.display()));
            }
        }
        if failed.is_empty() {
            Ok(())
        } else {
            Err(failed.join("\n"))
        }
    }
}

fn delete(item: &Path) -> io::Result<()> {
    if item.symlink_metadata()?.is_dir() {
        fs::remove_dir_all(item)
    } else {
        fs::remove_file(item)
    }
}

/// Locks the library as KinoChest does while it is open.
fn hold(path: &Path) -> Result<Option<Held>, String> {
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)
    {
        Ok(file) => file,
        // No library has been opened. A link is not a lock of KinoChest's.
        Err(error)
            if error.kind() == ErrorKind::NotFound || error.raw_os_error() == Some(libc::ELOOP) =>
        {
            return Ok(None);
        }
        Err(error) => return Err(unreadable(path, &error)),
    };
    match file.try_lock() {
        Ok(()) => Ok(Some(Held(file))),
        Err(TryLockError::WouldBlock) => Err("KinoChest is open. Close it first.".into()),
        Err(TryLockError::Error(error)) => Err(unreadable(path, &error)),
    }
}

/// What is at the path itself, not where a link leads.
fn look(path: &Path) -> Result<Option<Metadata>, String> {
    match path.symlink_metadata() {
        Ok(found) => Ok(Some(found)),
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            Ok(None)
        }
        Err(error) => Err(unreadable(path, &error)),
    }
}

/// KinoChest's own files in a folder that it was linked to.
fn own_files(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let found = match list(folder) {
        // Nothing is there any more. The link still goes.
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        found => found.map_err(|error| unreadable(folder, &error))?,
    };
    let own = |path: &PathBuf| {
        path.file_name()
            .and_then(OsStr::to_str)
            .is_some_and(|name| OWN.iter().any(|own| name.starts_with(own)))
    };
    Ok(found.into_iter().filter(own).collect())
}

fn list(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut found = fs::read_dir(folder)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<io::Result<Vec<_>>>()?;
    found.sort_unstable();
    Ok(found)
}

/// Whether all of it can be deleted.
fn check(item: &Path) -> Result<(), String> {
    let Some(found) = look(item)? else {
        return Ok(());
    };
    if found.is_dir() {
        if !may_change(item) {
            return Err(format!(
                "You may not change {}. Give yourself permission first.",
                item.display()
            ));
        }
        for inside in list(item).map_err(|error| unreadable(item, &error))? {
            if look(&inside)?.is_some_and(|inside| is_another_drive(&found, &inside)) {
                return Err(format!(
                    "Another drive is mounted in {}. Unmount it first.",
                    inside.display()
                ));
            }
            check(&inside)?;
        }
    } else if found.is_file() && video_extension(item) != VideoExtension::No {
        return Err(format!(
            "{} is a video. Move it to another folder first. Movie and television files are never deleted.",
            item.display()
        ));
    }
    Ok(())
}

/// Whether another drive is mounted at something in a folder. Only folders tell: on a system that
/// stacks file systems, as one started from a USB stick does, files are said to be on the drive
/// that holds them and not on that of their folder.
fn is_another_drive(folder: &Metadata, inside: &Metadata) -> bool {
    inside.is_dir() && inside.dev() != folder.dev()
}

fn may_change(folder: &Path) -> bool {
    let Ok(folder) = CString::new(folder.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: The path is a live, NUL-terminated string.
    unsafe { libc::access(folder.as_ptr(), libc::R_OK | libc::W_OK | libc::X_OK) == 0 }
}

fn unreadable(path: &Path, error: &io::Error) -> String {
    format!("{} could not be read. {error}", path.display())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::unix::fs::{PermissionsExt, symlink},
        sync::atomic::{AtomicU32, Ordering},
    };

    /// A home folder with everything that KinoChest leaves in one, and with what is not its own.
    struct Home(PathBuf);

    impl Home {
        fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let name = format!(
                "kinochest-uninstall-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            let home = Self(std::env::temp_dir().join(name));
            for file in [
                ".config/kinochest/settings.axn2",
                ".config/kinochest/settings.axn2.unreadable-1-2-3",
                ".config/kinochest/keys.axn2",
                ".local/share/kinochest/kinochest.lock",
                ".local/share/kinochest/catalogue/films-0123456789abcdef.axn2",
                ".local/share/kinochest/posters/movies/0123456789abcdef.jpg",
                ".local/share/kinochest/exports/films.axn2",
                ".cache/kinochest/Help-1.0.0-1/KCL_Help.html",
                ".config/other/settings.axn2",
                ".local/share/applications/other.desktop",
                "Videos/A film (2020)/A film.mkv",
            ] {
                home.write(file);
            }
            home
        }

        fn at(&self, path: &str) -> PathBuf {
            self.0.join(path)
        }

        fn write(&self, path: &str) {
            let path = self.at(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "contents").unwrap();
        }

        fn folders(&self) -> AppFolders {
            AppFolders {
                config: self.at(".config/kinochest"),
                data: self.at(".local/share/kinochest"),
                cache: self.at(".cache/kinochest"),
            }
        }

        fn find(&self) -> Result<Removal, String> {
            let entries_in = [self.at(".local/share/applications"), self.at("Desktop")];
            Removal::find(&self.folders(), &entries_in)
        }

        /// Every file that is there, by its path in the home folder.
        fn files(&self) -> Vec<String> {
            fn add(folder: &Path, files: &mut Vec<PathBuf>) {
                for path in list(folder).unwrap() {
                    if path.symlink_metadata().unwrap().is_dir() {
                        add(&path, files);
                    } else {
                        files.push(path);
                    }
                }
            }
            let mut files = Vec::new();
            add(&self.0, &mut files);
            files
                .iter()
                .map(|path| path.strip_prefix(&self.0).unwrap().display().to_string())
                .collect()
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const NOT_ITS_OWN: [&str; 3] = [
        ".config/other/settings.axn2",
        ".local/share/applications/other.desktop",
        "Videos/A film (2020)/A film.mkv",
    ];

    #[test]
    fn everything_of_kinochest_goes_and_nothing_else() {
        let home = Home::new();
        for entry in ENTRIES {
            home.write(&format!(".local/share/applications/{entry}"));
        }
        home.write("Desktop/io.github.axonnext.KinoChest.desktop");
        let removal = home.find().unwrap();
        assert_eq!(removal.items().len(), 3 + 3 + 1);
        removal.delete().unwrap();
        assert_eq!(home.files(), NOT_ITS_OWN);
        for folder in [
            ".config/kinochest",
            ".local/share/kinochest",
            ".cache/kinochest",
        ] {
            assert!(!home.at(folder).exists(), "{folder}");
        }
        // There is nothing left to find, and that is no error.
        let removal = home.find().unwrap();
        assert!(removal.items().is_empty());
        removal.delete().unwrap();
    }

    #[test]
    fn an_open_library_stops_the_removal_and_the_removal_keeps_the_library_closed() {
        let home = Home::new();
        let before = home.files();
        let path = home.at(".local/share/kinochest/kinochest.lock");
        let open = File::open(&path).unwrap();
        open.try_lock().unwrap();
        assert_eq!(
            home.find().err().unwrap(),
            "KinoChest is open. Close it first."
        );
        open.unlock().unwrap();
        let removal = home.find().unwrap();
        let second = File::open(&path).unwrap();
        assert!(matches!(second.try_lock(), Err(TryLockError::WouldBlock)));
        assert_eq!(home.files(), before);
        removal.delete().unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn a_video_is_never_deleted() {
        let home = Home::new();
        let video = ".local/share/kinochest/catalogue/New/Pilot.MKV";
        home.write(video);
        let before = home.files();
        let reason = home.find().err().unwrap();
        assert!(
            reason.contains(&home.at(video).display().to_string()),
            "{reason}"
        );
        assert!(
            reason.contains("Move it to another folder first."),
            "{reason}"
        );
        assert_eq!(home.files(), before);

        // A link to a video is only a link.
        let linked = home.at(".local/share/kinochest/catalogue/New/Pilot.MKV");
        fs::remove_file(&linked).unwrap();
        symlink(home.at("Videos/A film (2020)/A film.mkv"), &linked).unwrap();
        symlink(
            home.at("Videos"),
            home.at(".local/share/kinochest/catalogue/Videos"),
        )
        .unwrap();
        home.find().unwrap().delete().unwrap();
        assert_eq!(home.files(), NOT_ITS_OWN);
    }

    #[test]
    fn a_linked_folder_loses_only_what_is_kinochests() {
        let home = Home::new();
        let (usual, elsewhere) = (home.at(".local/share/kinochest"), home.at("Big drive"));
        fs::rename(&usual, &elsewhere).unwrap();
        symlink(&elsewhere, &usual).unwrap();
        home.write("Big drive/letters.txt");
        home.write("Big drive/A home video.mp4");
        let open = File::open(elsewhere.join(LOCK_FILE)).unwrap();
        open.try_lock().unwrap();
        assert!(home.find().is_err());
        open.unlock().unwrap();
        home.find().unwrap().delete().unwrap();
        assert!(usual.symlink_metadata().is_err());
        let mut left = NOT_ITS_OWN.map(String::from).to_vec();
        left.extend(
            [
                "Big drive/A home video.mp4",
                "Big drive/exports/films.axn2",
                "Big drive/letters.txt",
            ]
            .map(String::from),
        );
        left.sort();
        assert_eq!(home.files(), left);

        // The drive is away.
        symlink(home.at("Nowhere"), &usual).unwrap();
        home.find().unwrap().delete().unwrap();
        assert!(usual.symlink_metadata().is_err());
    }

    #[test]
    fn a_folder_that_may_not_be_changed_stops_the_removal() {
        // The administrator may change everything.
        // SAFETY: It only reads the number of the user.
        if unsafe { libc::geteuid() } == 0 {
            return;
        }
        let home = Home::new();
        let before = home.files();
        let posters = home.at(".local/share/kinochest/posters/movies");
        fs::set_permissions(&posters, fs::Permissions::from_mode(0o500)).unwrap();
        let reason = home.find().err().unwrap();
        assert!(reason.contains(&posters.display().to_string()), "{reason}");
        assert_eq!(home.files(), before);
        fs::set_permissions(&posters, fs::Permissions::from_mode(0o700)).unwrap();
        home.find().unwrap().delete().unwrap();
        assert_eq!(home.files(), NOT_ITS_OWN);
    }

    #[test]
    fn only_a_folder_tells_that_another_drive_is_mounted() {
        let look = |path: &str| fs::symlink_metadata(path).unwrap();
        let (root, mounted, file) = (look("/"), look("/proc"), look("/proc/version"));
        assert!(mounted.dev() != root.dev() && file.dev() != root.dev());
        assert!(is_another_drive(&root, &mounted));
        assert!(!is_another_drive(&root, &file));
        assert!(!is_another_drive(&mounted, &mounted));
    }
}
