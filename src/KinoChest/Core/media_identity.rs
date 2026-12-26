//! Identity checks for scan reconciliation and user-confirmed file operations.
//! These routines do disk I/O. Call them on the worker that owns the operation.
//!
//! On most filesystems, a file keeps the number that it has. FAT32 and exFAT, the filesystems of
//! USB sticks, memory cards and many external drives, have no numbers, so Linux makes them up each
//! time that such a drive is mounted. There, a number only tells whether a name still stands for
//! the same file a moment later ([`object_key`], [`file_key`]). It is never saved, and nothing that
//! was saved with it is compared with it ([`volumes::lasting_key`]).

use crate::Core::{
    models::FileFingerprint,
    parser::{VideoExtension, video_extension},
    volumes,
};
use std::{
    fs, io,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf},
    time::SystemTime,
};

/// A FIFO can replace a regular file between inspection and open. Never
/// wait for a writer when reading a catalogue or probing a video signature.
pub(crate) fn read_options() -> fs::OpenOptions {
    let mut options = fs::OpenOptions::new();
    options.read(true).custom_flags(libc::O_NONBLOCK);
    options
}

pub(crate) fn object_key(path: &Path) -> io::Result<[u64; 2]> {
    volumes::key(path, &fs::metadata(path)?)
}

pub(crate) fn file_key(file: &fs::File) -> io::Result<[u64; 2]> {
    volumes::key(&volumes::path_of(file), &file.metadata()?)
}

/// Whether `file`, opened as `path`, is another file than the one a number was saved for.
pub(crate) fn is_another_file(path: &Path, file: &fs::File, saved: Option<[u64; 2]>) -> bool {
    saved.is_some_and(|saved| {
        match file
            .metadata()
            .and_then(|meta| volumes::own_key(path, &meta))
        {
            Ok(key) => key.is_some_and(|key| key != saved),
            Err(_) => true,
        }
    })
}

/// Whether the drive that `folder` is on has no numbers that stay with its files.
pub(crate) fn numbers_change(folder: &Path) -> bool {
    fs::metadata(folder)
        .and_then(|meta| volumes::own_key(folder, &meta))
        .is_ok_and(|key| key.is_none())
}

/// Whether the open file is still the one at `path`. This only holds while KinoChest has it open.
pub(crate) fn same_object(file: &fs::File, path: &Path) -> bool {
    file.metadata().is_ok_and(|opened| is_at(&opened, path))
}

/// Whether the two are one folder, which can be mounted in two places.
pub(crate) fn same_folder(a: &Path, b: &Path) -> io::Result<bool> {
    Ok(is_at(&fs::metadata(a)?, b))
}

fn is_at(meta: &fs::Metadata, path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|there| (there.dev(), there.ino()) == (meta.dev(), meta.ino()))
}

/// Read the number of directory entries for the same object that was
/// fingerprinted. Existing links outside the scanned folder are allowed.
pub(crate) fn video_links(path: &Path, expected: Option<[u64; 2]>) -> Option<u64> {
    let meta = fs::metadata(path).ok()?;
    let same = expected.is_some() && volumes::lasting_key(path, &meta) == expected;
    (meta.is_file() && same).then(|| meta.nlink())
}

/// Never use a multiply named file as the application lock journal.
pub(crate) fn single_link(file: &fs::File) -> io::Result<bool> {
    Ok(file.metadata()?.nlink() == 1)
}

fn format_key([volume, index]: [u64; 2]) -> String {
    format!("linux-{volume:016x}-{index:x}")
}

pub(crate) fn object_id(path: &Path) -> io::Result<String> {
    object_key(path).map(format_key)
}

pub fn root_id(path: &Path) -> Option<String> {
    let root = path.canonicalize().ok()?;
    if !root.is_dir() {
        return None;
    }
    object_id(&root).ok()
}

pub fn check_root(folder: &Path, expected: &str) -> io::Result<()> {
    if !expected.is_empty() && root_id(folder).as_deref() != Some(expected) {
        return Err(io::Error::other(
            "The library drive changed or is offline. Reconnect the original drive.",
        ));
    }
    Ok(())
}

/// Resolve the directory just before handing it to the file manager.
/// The library itself is a valid target for videos at its top level.
pub fn reveal_directory(root: &Path, path: &Path, expected: &str) -> io::Result<PathBuf> {
    let base = root.canonicalize()?;
    let target = path.canonicalize()?;
    if !target.starts_with(&base) || !target.metadata()?.is_dir() {
        return Err(io::Error::other(
            "The folder is no longer inside this library. Rescan it first.",
        ));
    }
    check_root(&base, expected)?;
    Ok(target)
}

fn media(path: &Path) -> bool {
    match video_extension(path) {
        VideoExtension::Video => true,
        VideoExtension::Shared => crate::Core::signature::looks_like_video(path),
        VideoExtension::No => false,
    }
}

/// The walk never descends through a directory link. Check this again when
/// using a previously discovered path, since metadata on the leaf follows
/// links in its parents. The root itself can be a user-selected directory link.
pub(crate) fn plain_parent(root: &Path, path: &Path) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    if parent == root {
        return true;
    }
    let Ok(relative) = parent.strip_prefix(root) else {
        return false;
    };
    let mut current = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return false;
        };
        current.push(name);
        let Ok(meta) = fs::symlink_metadata(&current) else {
            return false;
        };
        if !meta.is_dir() {
            return false;
        }
    }
    true
}

/// Follow a linked *file* only for playback and only inside the selected root.
/// Never follow a linked parent when choosing a target for removal.
pub fn playable(root: &Path, path: &Path) -> io::Result<PathBuf> {
    let base = root.canonicalize()?;
    let target = path.canonicalize()?;
    if !plain_parent(root, path) {
        return Err(io::Error::other(
            "The video's folder changed. Rescan the library.",
        ));
    }
    if !target.starts_with(&base)
        || target == base
        || !target.metadata()?.is_file()
        || !media(path)
        || (target != path && !media(&target))
    {
        return Err(io::Error::other(
            "Choose a supported media file inside this library.",
        ));
    }
    Ok(target)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    object: [u64; 2],
    /// The same, or `None` on a drive whose numbers do not last.
    lasting: Option<[u64; 2]>,
    size: u64,
    modified: SystemTime,
    canonical: PathBuf,
    directory: bool,
}

impl Identity {
    pub fn capture(root: &Path, path: &Path, directory: bool) -> io::Result<Self> {
        let changed = || {
            io::Error::other("The selected item changed or cannot be verified. Rescan the library.")
        };
        let relative = path.strip_prefix(root).map_err(|_| changed())?;
        // A path that climbs out of the library names nothing in it.
        if !relative
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
        {
            return Err(changed());
        }
        let base = root.canonicalize()?;
        let canonical = path.canonicalize()?;
        if canonical == base || canonical != base.join(relative) {
            return Err(changed());
        }
        let meta = fs::symlink_metadata(path)?;
        let valid_kind = if directory {
            meta.is_dir()
        } else {
            meta.is_file() && media(path)
        };
        if !valid_kind {
            return Err(changed());
        }
        Ok(Self {
            object: volumes::key(path, &meta)?,
            lasting: volumes::lasting_key(path, &meta),
            size: meta.len(),
            modified: meta.modified()?,
            canonical,
            directory,
        })
    }

    pub fn fingerprint(&self) -> FileFingerprint {
        FileFingerprint::from_metadata(self.size, self.modified).with_object(self.lasting)
    }

    pub fn matches_catalog(&self, expected: &FileFingerprint) -> bool {
        expected.modified_unix_secs != 0
            && (self.lasting.is_none()
                || expected.object.is_none_or(|key| Some(key) == self.lasting))
            && FileFingerprint::from_metadata(self.size, self.modified) == expected.content_stamp()
    }

    pub fn unchanged(&self, root: &Path, path: &Path) -> bool {
        Self::capture(root, path, self.directory).is_ok_and(|current| current == *self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(case: &str) -> Self {
            let stamp = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "kinochest-identity-{case}-{}-{stamp}",
                std::process::id()
            ));
            // Only take ownership after creating a fresh directory exclusively.
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn directory(&self, name: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::create_dir(&path).unwrap();
            path
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_size_without_a_usable_timestamp_cannot_authorize_a_file_change() {
        let scratch = Scratch::new("epoch");
        let root = scratch.directory("Movies");
        let path = root.join("Movie.mkv");
        fs::write(&path, b"first").unwrap();
        let mut selected = Identity::capture(&root, &path, false).unwrap();
        selected.modified = SystemTime::UNIX_EPOCH;
        let fingerprint = FileFingerprint::from_metadata(5, selected.modified);
        assert!(!selected.matches_catalog(&fingerprint));
    }

    #[test]
    fn same_size_and_timestamp_do_not_authorize_a_replacement_file() {
        let scratch = Scratch::new("replace");
        let root = scratch.directory("Movies");
        let path = root.join("Movie.mkv");
        fs::write(&path, b"first").unwrap();
        let selected = Identity::capture(&root, &path, false).unwrap();
        let fingerprint =
            FileFingerprint::from_metadata(5, selected.modified).with_object(Some(selected.object));
        let file = fs::File::open(&path).unwrap();
        assert_eq!(file_key(&file).unwrap(), selected.object);
        assert!(same_object(&file, &path));
        let mut different = fingerprint;
        different.modified_subsec_nanos ^= 1;
        assert!(!selected.matches_catalog(&different));
        assert!(selected.matches_catalog(&fingerprint));
        assert!(!selected.matches_catalog(&FileFingerprint::default()));
        assert!(selected.unchanged(&root, &path));

        // Keep the original object alive to prevent filesystem ID reuse.
        fs::rename(&path, root.join("Original.mkv")).unwrap();
        fs::write(&path, b"other").unwrap();
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(selected.modified)
            .unwrap();
        let replacement = Identity::capture(&root, &path, false).unwrap();
        assert!(!replacement.matches_catalog(&fingerprint));
        assert_eq!(file_key(&file).unwrap(), selected.object);
        assert!(!same_object(&file, &path));
        assert_eq!(replacement.modified, selected.modified);
        assert!(!selected.unchanged(&root, &path));
    }

    #[test]
    fn sibling_with_a_shared_prefix_is_outside_the_library() {
        let scratch = Scratch::new("sibling");
        let root = scratch.directory("Movies");
        let sibling = scratch.directory("Movies-Archive");
        let expected = root_id(&root).unwrap();
        let inside = root.join("Movie.mkv");
        fs::write(&inside, b"movie").unwrap();
        fs::write(sibling.join("Movie.mkv"), b"movie").unwrap();
        assert_eq!(
            playable(&root, &inside).unwrap(),
            inside.canonicalize().unwrap()
        );
        assert_eq!(
            reveal_directory(&root, &root, &expected).unwrap(),
            root.canonicalize().unwrap()
        );
        assert!(Identity::capture(&root, &root, true).is_err());
        for outside in [sibling, root.join("..").join("Movies-Archive")] {
            let path = outside.join("Movie.mkv");
            assert!(path.is_file());
            assert!(playable(&root, &path).is_err());
            assert!(reveal_directory(&root, &outside, &expected).is_err());
            assert!(Identity::capture(&root, &path, false).is_err());
            assert!(Identity::capture(&root, &outside, true).is_err());
        }
    }

    #[test]
    fn numbers_count_only_where_they_stay_with_their_files() {
        let scratch = Scratch::new("fat32");
        let root = scratch.directory("Movies");
        let (path, other) = (root.join("Alien.mkv"), root.join("Heat.mkv"));
        fs::write(&path, b"video").unwrap();
        fs::write(&other, b"video").unwrap();
        let first = Identity::capture(&root, &path, false).unwrap();
        let second = object_key(&other).unwrap();
        let file = fs::File::open(&path).unwrap();
        assert!(!numbers_change(&root));
        assert!(!is_another_file(&path, &file, None));
        assert!(!is_another_file(&path, &file, Some(first.object)));
        assert!(is_another_file(&path, &file, Some(second)));
        assert!(!first.matches_catalog(&first.fingerprint().with_object(Some(second))));

        volumes::pretend_fat(&root);
        assert!(numbers_change(&root) && numbers_change(&path));
        assert!(!numbers_change(&scratch.0), "only below that folder");
        // A number that came with the library from another drive says nothing.
        assert!(!is_another_file(&path, &file, Some(second)));
        let now = Identity::capture(&root, &path, false).unwrap();
        assert_eq!(now.fingerprint(), first.fingerprint().content_stamp());
        assert!(now.matches_catalog(&first.fingerprint().with_object(Some(second))));
        assert!(now.unchanged(&root, &path));
        fs::write(&path, b"longer video").unwrap();
        assert!(!now.unchanged(&root, &path));
        // A library is known by its place on the drive.
        let drive = root_id(&root).unwrap();
        check_root(&root, &drive).unwrap();
        let elsewhere = scratch.0.join("Elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        volumes::pretend_fat(&elsewhere);
        assert!(check_root(&elsewhere, &drive).is_err());
    }

    #[test]
    fn moving_the_library_preserves_its_identity_but_reusing_its_path_does_not() {
        let scratch = Scratch::new("move");
        let root = scratch.directory("Movies");
        let expected = root_id(&root).unwrap();
        let moved = scratch.0.join("Relocated");
        fs::rename(&root, &moved).unwrap();
        assert!(check_root(&root, &expected).is_err());
        check_root(&moved, &expected).unwrap();
        fs::create_dir(&root).unwrap();
        assert_ne!(root_id(&root).unwrap(), expected);
        assert!(check_root(&root, &expected).is_err());
        assert!(reveal_directory(&root, &root, &expected).is_err());
    }

    #[test]
    fn playback_follows_internal_file_links_but_removal_never_follows_links() {
        use std::os::unix::fs::symlink;

        let scratch = Scratch::new("links");
        let root = scratch.directory("Movies");
        let outside = scratch.directory("Archive");
        let video = root.join("Original.mkv");
        fs::write(&video, b"movie").unwrap();
        let alias = root.join("Alias.mkv");
        symlink(video.canonicalize().unwrap(), &alias).unwrap();
        assert_eq!(
            playable(&root, &alias).unwrap(),
            video.canonicalize().unwrap()
        );
        assert!(Identity::capture(&root, &alias, false).is_err());

        let nested = root.join("Originals");
        fs::create_dir(&nested).unwrap();
        fs::write(nested.join("Another.mkv"), b"movie").unwrap();
        symlink(&nested, root.join("DirectoryLink")).unwrap();
        assert!(playable(&root, &root.join("DirectoryLink/Another.mkv")).is_err());

        fs::write(outside.join("Another.mkv"), b"movie").unwrap();
        let linked = root.join("Linked");
        symlink(outside.canonicalize().unwrap(), &linked).unwrap();
        let external = linked.join("Another.mkv");
        assert!(external.is_file());
        assert!(playable(&root, &external).is_err());
        assert!(reveal_directory(&root, &linked, &root_id(&root).unwrap()).is_err());
        assert!(Identity::capture(&root, &external, false).is_err());
    }
}
