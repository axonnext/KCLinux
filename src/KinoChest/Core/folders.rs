//! Where KinoChest keeps its files, by the XDG Base Directory Specification:
//!
//! - `settings.axn2` and `keys.axn2`, in `$XDG_CONFIG_HOME/kinochest` (`~/.config/kinochest`)
//! - the catalogue and its posters, in `$XDG_DATA_HOME/kinochest` (`~/.local/share/kinochest`)
//! - what it can make again, in `$XDG_CACHE_HOME/kinochest` (`~/.cache/kinochest`)
//!
//! The uninstaller compiles this file too.
use std::{
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};

/// The name of KinoChest's folder in each of them.
const FOLDER: &str = "kinochest";
/// KinoChest holds a lock on this file of the data folder while it is open.
pub(crate) const LOCK_FILE: &str = "kinochest.lock";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppFolders {
    /// The settings and the keys.
    pub config: PathBuf,
    /// The catalogue and the posters.
    pub data: PathBuf,
    /// Files that can be deleted at any time.
    pub cache: PathBuf,
}

pub fn app_folders() -> io::Result<AppFolders> {
    folders_from(|name| env::var_os(name))
}

/// The folders that the environment gives. The specification has a relative path ignored, as if the
/// variable were not set.
pub(crate) fn folders_from(variable: impl Fn(&str) -> Option<OsString>) -> io::Result<AppFolders> {
    let absolute = |name| {
        variable(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    let home = absolute("HOME");
    let folder = |name, usual| {
        absolute(name)
            .or_else(|| home.as_ref().map(|home| home.join(usual)))
            .map(|base| base.join(FOLDER))
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    "Your home folder is not known. Set HOME and open KinoChest again.",
                )
            })
    };
    Ok(AppFolders {
        config: folder("XDG_CONFIG_HOME", ".config")?,
        data: folder("XDG_DATA_HOME", ".local/share")?,
        cache: folder("XDG_CACHE_HOME", ".cache")?,
    })
}

/// One of the user's own folders, such as `DOCUMENTS` or `DESKTOP`, by the name that the desktop
/// gives it in `user-dirs.dirs`. The desktop can have none.
pub(crate) fn user_folder(which: &str) -> Option<PathBuf> {
    let names = app_folders().ok()?.config.with_file_name("user-dirs.dirs");
    let home = env::var_os("HOME").map(PathBuf::from)?;
    folder_in(&fs::read_to_string(names).unwrap_or_default(), which, &home)
        .filter(|folder| folder.is_dir())
}

/// Desktops that name no folder for `DESKTOP` use the one that was there before they had names.
fn folder_in(names: &str, which: &str, home: &Path) -> Option<PathBuf> {
    named_folder(names, which, home).or_else(|| (which == "DESKTOP").then(|| home.join("Desktop")))
}

/// `XDG_DOCUMENTS_DIR="$HOME/Documents"`, or a full path in the quotes. A folder that is the home
/// folder itself is one that the user has none of.
fn named_folder(names: &str, which: &str, home: &Path) -> Option<PathBuf> {
    let name = format!("XDG_{which}_DIR=");
    let value = names
        .lines()
        .find_map(|line| line.trim().strip_prefix(&name))?;
    let mut folder = String::new();
    let mut letters = value.strip_prefix('"')?.strip_suffix('"')?.chars();
    while let Some(letter) = letters.next() {
        folder.push(match letter {
            '\\' => letters.next()?,
            letter => letter,
        });
    }
    let folder = match folder.strip_prefix("$HOME") {
        Some(inside) => home.join(inside.trim_start_matches('/')),
        None => PathBuf::from(folder),
    };
    let own = folder.is_absolute() && folder.components().ne(home.components());
    own.then_some(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folders_follow_the_base_directory_specification() {
        let with = |values: &'static [(&str, &str)]| {
            folders_from(move |name| {
                let (_, value) = values.iter().find(|(set, _)| *set == name)?;
                Some(OsString::from(value))
            })
        };
        let usual = with(&[("HOME", "/home/ana")]).unwrap();
        assert_eq!(usual.config, Path::new("/home/ana/.config/kinochest"));
        assert_eq!(usual.data, Path::new("/home/ana/.local/share/kinochest"));
        assert_eq!(usual.cache, Path::new("/home/ana/.cache/kinochest"));
        // An empty or a relative path counts as none.
        let odd = &[
            ("HOME", "/home/ana"),
            ("XDG_CONFIG_HOME", ""),
            ("XDG_DATA_HOME", "share"),
            ("XDG_CACHE_HOME", "./cache"),
        ];
        assert_eq!(with(odd).unwrap(), usual);
        let moved = with(&[
            ("HOME", "/home/ana"),
            ("XDG_CONFIG_HOME", "/srv/ana/config"),
            ("XDG_DATA_HOME", "/srv/ana/data"),
            ("XDG_CACHE_HOME", "/tmp/ana"),
        ])
        .unwrap();
        assert_eq!(moved.config, Path::new("/srv/ana/config/kinochest"));
        assert_eq!(moved.data, Path::new("/srv/ana/data/kinochest"));
        assert_eq!(moved.cache, Path::new("/tmp/ana/kinochest"));
        // Never fall back to the folder that the program was started from.
        for unknown in [&[][..], &[("HOME", "")], &[("HOME", "ana")]] {
            assert_eq!(with(unknown).unwrap_err().kind(), io::ErrorKind::NotFound);
        }
    }

    #[test]
    fn the_desktop_names_the_folders_of_the_user() {
        let names = r#"# Made by xdg-user-dirs-update
XDG_DESKTOP_DIR="$HOME/Schreibtisch"
XDG_DOWNLOAD_DIR="$HOME/"
XDG_DOCUMENTS_DIR="/srv/ana \"x\""
XDG_MUSIC_DIR="music"
XDG_PICTURES_DIR=
"#;
        let folder = |which| folder_in(names, which, Path::new("/home/ana"));
        assert_eq!(folder("DESKTOP"), Some("/home/ana/Schreibtisch".into()));
        assert_eq!(folder("DOCUMENTS"), Some(r#"/srv/ana "x""#.into()));
        for none in ["DOWNLOAD", "MUSIC", "PICTURES", "VIDEOS"] {
            assert_eq!(folder(none), None, "{none}");
        }
        let unnamed = |which| folder_in("", which, Path::new("/home/ana"));
        assert_eq!(unnamed("DESKTOP"), Some("/home/ana/Desktop".into()));
        assert_eq!(unnamed("DOCUMENTS"), None);
    }
}
