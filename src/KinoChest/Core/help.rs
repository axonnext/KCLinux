//! Keep offline pages together. Never pair a newer home page with older topics.
use crate::Core::{
    axon_store::{installed, make_private},
    folders::app_folders,
    media_identity::read_options,
    parallel, resources,
};
use std::{
    fs,
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{Mutex, atomic::AtomicBool},
};

const HOME: &str = "KCL_Help.html";
pub(crate) const HOME_PAGE: &str = include_str!("../../../KCL_Help.html");
const TOPICS: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/help_files.rs"));

// Publish the home page after all its dependencies.
fn files() -> impl Iterator<Item = (&'static str, &'static [u8])> {
    TOPICS.iter().copied().chain([(HOME, HOME_PAGE.as_bytes())])
}

// Keep the working buffer independent of the file size and check one byte
// beyond the expected end. A short read alone does not mean end of file.
fn matches_bytes(mut file: impl Read, mut expected: &[u8]) -> io::Result<bool> {
    let mut buffer = [0_u8; 16 * 1024];
    loop {
        let size = buffer.len().min(expected.len().saturating_add(1));
        match file.read(&mut buffer[..size]) {
            Ok(0) => return Ok(expected.is_empty()),
            Ok(n) => match expected.strip_prefix(&buffer[..n]) {
                Some(rest) => expected = rest,
                None => return Ok(false),
            },
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
}

fn matches_bundle(root: &Path) -> io::Result<bool> {
    let check = |&(name, expected): &(&str, &[u8])| match read_options().open(root.join(name)) {
        Ok(page) => matches_bytes(page, expected),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    };
    // Another version differs in its home page. Look at that one before scheduling a whole window.
    if !check(&(HOME, HOME_PAGE.as_bytes()))? {
        return Ok(false);
    }
    let cancel = AtomicBool::new(false);
    for result in parallel::ordered(TOPICS, resources::io_limit(root), &cancel, &check) {
        if !result? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn extract(root: &Path) -> io::Result<()> {
    let mut dir = fs::DirBuilder::new();
    dir.mode(0o700);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true).mode(0o600);
    dir.create(root)?;
    let write = || -> io::Result<()> {
        dir.create(root.join("Help"))?;
        for (name, bytes) in files() {
            let mut file = options.open(root.join(name))?;
            file.write_all(bytes)?;
            file.flush()?;
        }
        Ok(())
    };
    if let Err(err) = write() {
        let _ = fs::remove_dir_all(root);
        return Err(err);
    }
    Ok(())
}

// The start of the name of a copy's folder. The version and a number follow.
const COPY: &str = "Help-";

// Only probe names for this build. A folder name is never proof of ownership
// or of a complete guide. Leave collisions, interrupted writes and old browser
// links alone and use the next name when the contents cannot be trusted.
fn fallback_folder(cache: &Path) -> io::Result<PathBuf> {
    make_private(cache)?;
    let version = env!("CARGO_PKG_VERSION");
    let mut slot = 0_u64;
    loop {
        let path = cache.join(format!("{COPY}{version}-{slot}"));
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_dir() && matches_bundle(&path).unwrap_or(false) => {
                return Ok(path);
            }
            Ok(_) => slot += 1,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                extract(&path)?;
                if !matches_bundle(&path)? {
                    return Err(io::Error::other(
                        "Could not verify the built-in Help files.",
                    ));
                }
                return Ok(path);
            }
            Err(e) => return Err(e),
        }
    }
}

/// The version in the name of a copy's folder: `1.0.9` in `Help-1.0.9-0`.
fn copied_version(folder: &str) -> Option<&str> {
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|c| c.is_ascii_digit());
    let (version, slot) = folder.strip_prefix(COPY)?.rsplit_once('-')?;
    (digits(slot) && version.split('.').count() == 3 && version.split('.').all(digits))
        .then_some(version)
}

/// Removes the copies other versions wrote. A browser can have shown them only before the
/// update. Nothing but the guide's kinds of file goes, and a folder with anything else in it
/// stays.
fn remove_other_versions(cache: &Path) {
    let real = |path: &Path, directory: bool| {
        fs::symlink_metadata(path).is_ok_and(|meta| {
            if directory {
                meta.is_dir()
            } else {
                meta.is_file()
            }
        })
    };
    let entries = |folder: &Path| -> Vec<PathBuf> {
        if !real(folder, true) {
            return Vec::new();
        }
        let listed = fs::read_dir(folder).into_iter().flatten().flatten();
        listed.map(|entry| entry.path()).collect()
    };
    for copy in entries(cache) {
        let version = copy.file_name().and_then(|name| name.to_str());
        if version
            .and_then(copied_version)
            .is_none_or(|version| version == env!("CARGO_PKG_VERSION"))
            || !real(&copy, true)
        {
            continue;
        }
        let topics = copy.join("Help");
        let pages = entries(&topics).into_iter().filter(|page| {
            page.extension()
                .and_then(|kind| kind.to_str())
                .is_some_and(|kind| ["css", "html", "js", "png"].contains(&kind))
        });
        for file in pages.chain([copy.join(HOME)]) {
            if real(&file, false) {
                let _ = fs::remove_file(file);
            }
        }
        // Only an empty folder can go.
        if real(&topics, true) {
            let _ = fs::remove_dir(topics);
        }
        let _ = fs::remove_dir(copy);
    }
}

/// The home page of the pages that the package installed. A system can leave them out, or have
/// those of another version. KinoChest then writes its own copy to its cache.
fn resolve(
    package: Option<&Path>,
    cache: &Path,
    known: &mut Option<PathBuf>,
) -> io::Result<PathBuf> {
    if let Some(folder) = package
        && matches_bundle(folder).unwrap_or(false)
    {
        return Ok(folder.join(HOME));
    }
    if let Some(folder) = known.as_ref()
        && matches_bundle(folder).unwrap_or(false)
    {
        return Ok(folder.join(HOME));
    }
    let folder = fallback_folder(cache)?;
    let home = folder.join(HOME);
    *known = Some(folder);
    Ok(home)
}

pub(crate) fn home() -> io::Result<PathBuf> {
    // A detached browser may still need these links after KinoChest exits.
    static KNOWN: Mutex<Option<PathBuf>> = Mutex::new(None);
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    let cache = app_folders()?.cache;
    let home = resolve(installed("doc/kinochest").as_deref(), &cache, &mut known)?;
    remove_other_versions(&cache);
    Ok(home)
}

// Resolve and verify the complete offline guide before opening a topic.
pub(crate) fn licence() -> io::Result<PathBuf> {
    Ok(home()?.with_file_name("Help").join("licence.html"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::unix::fs::symlink,
        time::{SystemTime, UNIX_EPOCH},
    };

    /// A guide as the package installs it, and an empty cache folder beside it.
    struct Installation {
        base: PathBuf,
        package: PathBuf,
        cache: PathBuf,
    }

    impl Installation {
        fn new() -> Self {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let base = std::env::temp_dir().join(format!("kc-help-{}-{stamp}", std::process::id()));
            fs::create_dir(&base).unwrap();
            let package = base.join("doc");
            extract(&package).unwrap();
            Self {
                cache: base.join("cache"),
                package,
                base,
            }
        }

        /// What a program that has just started opens.
        fn home(&self) -> PathBuf {
            resolve(Some(&self.package), &self.cache, &mut None).unwrap()
        }

        fn copies(&self) -> usize {
            fs::read_dir(&self.cache).unwrap().count()
        }
    }

    impl Drop for Installation {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.base);
        }
    }

    fn complete(home: &Path) -> bool {
        matches_bundle(home.parent().unwrap()).unwrap()
    }

    #[test]
    fn prefer_the_installed_guide_and_check_every_page_again() {
        let app = Installation::new();
        let mut known = None;
        let open =
            |known: &mut Option<PathBuf>| resolve(Some(&app.package), &app.cache, known).unwrap();
        assert_eq!(open(&mut known), app.package.join(HOME));
        assert!(known.is_none());
        assert!(!app.cache.exists());
        let topic = TOPICS
            .iter()
            .find(|(name, _)| name.ends_with(".html"))
            .unwrap()
            .0;
        fs::remove_file(app.package.join(topic)).unwrap();
        let copy = open(&mut known);
        assert!(copy.starts_with(&app.cache));
        assert!(complete(&copy));
        assert_eq!(open(&mut known), copy);
        let stale = copy.with_file_name(topic);
        fs::write(&stale, "stale").unwrap();
        let fresh = open(&mut known);
        assert_ne!(fresh, copy);
        assert!(complete(&fresh));
        assert_eq!(fs::read_to_string(stale).unwrap(), "stale");
        assert!(!app.package.join(topic).exists());
    }

    #[test]
    fn a_system_without_the_installed_guide_opens_a_copy() {
        let app = Installation::new();
        for package in [None, Some(app.base.join("absent"))] {
            let home = resolve(package.as_deref(), &app.cache, &mut None).unwrap();
            assert!(home.starts_with(&app.cache));
            assert!(complete(&home));
        }
        assert_eq!(app.copies(), 1);
    }

    #[test]
    fn restarts_reuse_one_copy_and_a_repair_preserves_open_browser_links() {
        let app = Installation::new();
        fs::remove_file(app.package.join(HOME)).unwrap();
        let first = app.home();
        for _ in 0..3 {
            assert_eq!(app.home(), first);
        }
        assert_eq!(app.copies(), 1);
        fs::write(app.package.join(HOME), HOME_PAGE).unwrap();
        assert_eq!(app.home(), app.package.join(HOME));
        assert!(complete(&first));
    }

    #[test]
    fn a_restart_leaves_damaged_guides_and_unrelated_files_intact() {
        let app = Installation::new();
        fs::remove_file(app.package.join(HOME)).unwrap();
        let old = app.home();
        let note = old.with_file_name("notes.txt");
        fs::write(&note, "keep").unwrap();
        let mut changed = HOME_PAGE.as_bytes().to_vec();
        changed[0] ^= 1;
        fs::write(&old, &changed).unwrap();
        let replacement = app.home();
        assert_ne!(replacement, old);
        assert!(complete(&replacement));
        assert_eq!(app.home(), replacement);
        assert_eq!(fs::read(&old).unwrap(), changed);
        assert_eq!(fs::read_to_string(note).unwrap(), "keep");
        assert_eq!(app.copies(), 2);
    }

    #[test]
    fn copies_that_other_versions_wrote_go_and_everything_else_stays() {
        let app = Installation::new();
        fs::remove_file(app.package.join(HOME)).unwrap();
        let current = app.home();
        let cache = &app.cache;
        for copy in ["Help-0.9.9-0", "Help-0.9.10-12"] {
            extract(&cache.join(copy)).unwrap();
        }
        // An earlier guide can have had pages this one lacks.
        fs::write(cache.join("Help-0.9.9-0/Help/older.html"), "old").unwrap();
        // Two with a file of the user's own.
        for copy in ["Help-0.9.8-0", "Help-0.9.8-1"] {
            extract(&cache.join(copy)).unwrap();
        }
        let notes = [
            cache.join("Help-0.9.8-0/notes.txt"),
            cache.join("Help-0.9.8-1/Help/notes.txt"),
        ];
        for note in &notes {
            fs::write(note, "keep").unwrap();
        }
        // Folders and files that only look alike.
        let others = [
            "Help-mine",
            "Help-0.9.9",
            "Help-0.9-0",
            "Help-0.9.x-0",
            "Backup of Help-0.9.9-0",
        ];
        for other in others {
            fs::create_dir(cache.join(other)).unwrap();
            fs::write(cache.join(other).join(HOME), "keep").unwrap();
        }
        fs::write(cache.join("Help-0.9.7-0"), "a file").unwrap();
        remove_other_versions(cache);
        assert!(complete(&current));
        assert!(!cache.join("Help-0.9.9-0").exists());
        assert!(!cache.join("Help-0.9.10-12").exists());
        for note in &notes {
            assert_eq!(fs::read_to_string(note).unwrap(), "keep");
        }
        assert!(!cache.join("Help-0.9.8-0").join(HOME).exists());
        for other in others {
            assert!(cache.join(other).join(HOME).exists(), "{other}");
        }
        assert!(cache.join("Help-0.9.7-0").is_file());
        // Without a cache there is nothing to do.
        remove_other_versions(&app.base.join("missing"));
    }

    #[test]
    fn copies_behind_a_link_are_left_alone() {
        let app = Installation::new();
        fs::create_dir(&app.cache).unwrap();
        let elsewhere = app.base.join("elsewhere");
        extract(&elsewhere).unwrap();
        symlink(&elsewhere, app.cache.join("Help-0.9.9-0")).unwrap();
        let linked = app.cache.join("Help-0.9.9-1");
        fs::create_dir(&linked).unwrap();
        symlink(elsewhere.join("Help"), linked.join("Help")).unwrap();
        symlink(elsewhere.join(HOME), linked.join(HOME)).unwrap();
        remove_other_versions(&app.cache);
        assert!(matches_bundle(&elsewhere).unwrap());
        assert!(app.cache.join("Help-0.9.9-0").is_symlink());
        assert!(linked.join("Help").is_symlink() && linked.join(HOME).is_symlink());
        // Nor through a cache that is a link itself.
        let real = app.base.join("real");
        fs::create_dir(&real).unwrap();
        extract(&real.join("Help-0.9.9-0")).unwrap();
        symlink(&real, app.base.join("cache-link")).unwrap();
        remove_other_versions(&app.base.join("cache-link"));
        assert!(matches_bundle(&real.join("Help-0.9.9-0")).unwrap());
    }

    #[test]
    fn links_are_followed_in_the_package_and_not_among_the_copies() {
        let app = Installation::new();
        // A distribution can link the documents of one package to those of another.
        let elsewhere = app.base.join("elsewhere");
        fs::rename(&app.package, &elsewhere).unwrap();
        symlink(&elsewhere, &app.package).unwrap();
        assert_eq!(app.home(), app.package.join(HOME));
        fs::remove_file(&app.package).unwrap();
        let first = app.home();
        let folder = first.parent().unwrap();
        fs::remove_dir_all(folder).unwrap();
        symlink(&elsewhere, folder).unwrap();
        let second = app.home();
        assert_ne!(first, second);
        assert!(complete(&second));
        assert!(folder.is_symlink());
    }
}
