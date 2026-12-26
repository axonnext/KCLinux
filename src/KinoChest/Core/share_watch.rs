//! Finds out what other computers change in a library on a network share.
//!
//! Linux reports only the changes that are made on this computer (see `folder_watch`). It does not
//! ask the server of a share about anyone else's. KinoChest therefore looks at the folders of the
//! library every few seconds. A folder has a new date after a file or a folder in it was added,
//! renamed or deleted. One question for each folder is enough to see that, and only a folder with
//! a new date is listed again. Now and then, every folder is listed whatever its date. A video that
//! is written over changes only its own date, and some servers never change those of the folders.
//!
//! A list can be an old one. Linux keeps those of an SMB share if the server allows it, and lets go
//! of one only when nobody has used it for a while. The server says so when a computer on the
//! network changes something. A NAS does not say what its own programs change. If a list
//! contradicts what the server says about the folder, the share is left alone until Linux has let
//! go of its lists. Then every folder is listed again. The changes are not reported before that,
//! as the scan that follows would read the old lists as well.
//!
//! What could not be looked for does not count as deleted. A share that is away has lost nothing.
use crate::Core::{
    folder_watch::WatchPaths,
    parser::{VideoExtension, is_ignored_entry_name, video_extension},
    resources, volumes,
};
use notify::{
    Event, EventHandler, EventKind,
    event::{CreateKind, RemoveKind},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io, mem,
    ops::Bound,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

/// How long the folders are left alone between two looks, at least.
pub(crate) const PAUSE: Duration = Duration::from_secs(10);
/// The pause is longer in a large library. On average, the server is asked about no more folders in
/// a second than this.
const FOLDERS_PER_SECOND: usize = 100;
/// A folder is listed at every so many looks even if its date stays the same.
const LISTED_EVERY: u8 = 8;
/// Linux lets go of a list between 30 and 60 seconds after it was last used.
const LISTS_KEPT: Duration = Duration::from_secs(65);
/// The share is left alone once, and then for twice as long. The Trash of a desktop can look at the
/// top folder of every share once a minute.
const RESTS: u32 = 2;
/// The share is not left alone any longer than this if KinoChest has work to do there.
const LONGEST_REST: Duration = Duration::from_secs(300);
/// If the lists may be old ones, all of them are read again after so many looks in any case.
const LOOKS_WITH_OLD_LISTS: u32 = 60;

/// Looks at the shares of a library from a thread of its own, until dropped.
pub(crate) struct ShareWatch {
    stopped: Arc<AtomicBool>,
    // The thread waits for this to go.
    _running: Sender<()>,
}

impl Drop for ShareWatch {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);
    }
}

impl ShareWatch {
    /// Tells `events` what others change in `shares`, in the way the system does. The first event
    /// names nothing. It says that all the folders are known from now on, and that anything may
    /// have changed before. `reported` collects what the system itself says has left, so that it
    /// is not said twice. Nothing should be read from the shares while `left_alone` is set.
    pub(crate) fn start(
        shares: Vec<PathBuf>,
        pause: Duration,
        reported: Arc<Mutex<WatchPaths>>,
        left_alone: Arc<AtomicBool>,
        mut events: impl EventHandler,
    ) -> Self {
        let (running, end) = mpsc::channel();
        let stopped = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&stopped);
        let work = move || {
            let mut started = Instant::now();
            let mut known = Known::new(shares.into_iter().map(Share::new).collect(), stop);
            known.list_shares();
            tell(&mut events, EventKind::Create(CreateKind::Any), Vec::new());
            let mut found = Changes::default();
            let (mut looks, mut rests) = (0, 0);
            loop {
                let go_on = if known.contradicted || looks >= LOOKS_WITH_OLD_LISTS {
                    rests += 1;
                    looks = 0;
                    left_alone.store(true, Ordering::Relaxed);
                    let undisturbed = lists_have_gone(&end, LISTS_KEPT * rests);
                    left_alone.store(false, Ordering::Relaxed);
                    undisturbed
                } else {
                    rests = 0;
                    looks += u32::from(known.shares.iter().any(|share| share.lists_are_kept));
                    let took = started.elapsed();
                    passes(&end, pause_after(took, known.folders.len(), pause))
                };
                if !go_on {
                    return;
                }
                started = Instant::now();
                known.forget_all(mem::take(&mut *reported.lock().unwrap()));
                found.add(known.look(rests));
                if known.stopped() {
                    return;
                }
                if known.contradicted {
                    continue;
                }
                let Changes { mut left, arrived } = mem::take(&mut found);
                // The system may have reported some of it in the meantime.
                let since = reported.lock().unwrap();
                left.retain(|path| !since.covers(path));
                drop(since);
                if !left.is_empty() {
                    tell(&mut events, EventKind::Remove(RemoveKind::Any), left);
                }
                if !arrived.is_empty() {
                    tell(&mut events, EventKind::Create(CreateKind::Any), arrived);
                }
            }
        };
        // If the thread cannot be started, `events` goes with it, which reports a failed watch.
        let _ = thread::Builder::new()
            .name("share-watch".into())
            .spawn(work);
        Self {
            stopped,
            _running: running,
        }
    }
}

fn tell(events: &mut impl EventHandler, kind: EventKind, paths: Vec<PathBuf>) {
    let mut event = Event::new(kind);
    event.paths = paths;
    events.handle_event(Ok(event));
}

/// How long to wait after a look at so many folders that took this long. Over a slow connection,
/// KinoChest waits as long as it has asked. A look that took several minutes was probably held up by
/// a server that was away for a while.
fn pause_after(took: Duration, folders: usize, least: Duration) -> Duration {
    let fair = Duration::from_secs((folders / FOLDERS_PER_SECOND) as u64);
    least.max(fair).max(took.min(Duration::from_secs(60)))
}

/// Waits. False when the watch has ended meanwhile.
fn passes(end: &Receiver<()>, time: Duration) -> bool {
    end.recv_timeout(time) == Err(RecvTimeoutError::Timeout)
}

/// Waits until KinoChest has not used the share for so long, which a scan can put off. False when
/// the watch has ended meanwhile.
fn lists_have_gone(end: &Receiver<()>, time: Duration) -> bool {
    let started = Instant::now();
    let mut unused = started;
    let mut reads = resources::library_reads();
    while unused.elapsed() < time && started.elapsed() < LONGEST_REST {
        if !passes(end, Duration::from_secs(1)) {
            return false;
        }
        let now = resources::library_reads();
        if now.is_none() || now != reads {
            unused = Instant::now();
            reads = now;
        }
    }
    true
}

/// A folder of the library that is on a share, with all that is in it.
#[derive(Debug)]
struct Share {
    path: PathBuf,
    /// Linux may keep the lists of its folders, and repeat old ones.
    lists_are_kept: bool,
    /// How `statx(2)` gets the dates that a folder has now.
    dates: libc::c_int,
    /// Stands in for the lists that Linux keeps, which it does for no local folder.
    #[cfg(test)]
    old_lists: Mutex<BTreeMap<PathBuf, Folder>>,
}

/// What a look has found, by full path.
#[derive(Debug, Default, PartialEq, Eq)]
struct Changes {
    /// Videos and folders that are gone, and videos that another file has replaced.
    left: Vec<PathBuf>,
    /// New videos and folders, and videos that were written over.
    arrived: Vec<PathBuf>,
}

/// The folders of the library that are on shares, as they were last seen.
struct Known {
    shares: Arc<[Share]>,
    folders: BTreeMap<PathBuf, Folder>,
    /// There was an old list among those that were read last.
    contradicted: bool,
    stopped: Arc<AtomicBool>,
}

/// What was in a folder when it was last listed, as far as it matters to a library.
#[derive(Clone, Debug, Default)]
struct Folder {
    /// `None` when it could not be read.
    dates: Option<Dates>,
    /// How often it has been looked at since.
    looks: u8,
    /// A number that stands for all the names in it, whether they matter or not.
    names: u64,
    /// The list was an old one.
    outdated: bool,
    folders: BTreeSet<OsString>,
    videos: BTreeMap<OsString, Video>,
}

/// Something here is different when the names in the folder have changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Dates {
    device: u64,
    number: u64,
    modified: (i64, u32),
    changed: (i64, u32),
    /// The server gives a newer date than Linux, which has a list from before.
    outdated: bool,
}

/// Something here is different when the name stands for another file or another content.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Video {
    /// `None` on a share whose numbers change by themselves.
    number: Option<u64>,
    size: u64,
    modified: (i64, i64),
}

impl Share {
    fn new(path: PathBuf) -> Self {
        let smb = volumes::on_smb(&path);
        let lists_are_kept = smb && volumes::smb_lists_are_kept();
        Self {
            path,
            lists_are_kept,
            // Without lists, Linux asks an SMB server again after a second. On other shares it
            // can repeat for a minute what it was told before, unless it has to ask.
            dates: if smb && !lists_are_kept {
                libc::AT_STATX_SYNC_AS_STAT
            } else {
                libc::AT_STATX_FORCE_SYNC
            },
            #[cfg(test)]
            old_lists: Mutex::default(),
        }
    }

    fn of<'a>(shares: &'a [Self], path: &Path) -> Option<&'a Self> {
        shares.iter().find(|share| path.starts_with(&share.path))
    }

    /// The dates that a folder on this share has now.
    fn ask(&self, path: &Path) -> io::Result<Dates> {
        let found = volumes::status(
            path,
            self.dates,
            libc::STATX_TYPE | libc::STATX_INO | libc::STATX_MTIME | libc::STATX_CTIME,
        )?;
        if libc::mode_t::from(found.stx_mode) & libc::S_IFMT != libc::S_IFDIR {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        let modified = (found.stx_mtime.tv_sec, found.stx_mtime.tv_nsec);
        Ok(Dates {
            device: libc::makedev(found.stx_dev_major, found.stx_dev_minor),
            number: found.stx_ino,
            modified,
            changed: (found.stx_ctime.tv_sec, found.stx_ctime.tv_nsec),
            // Only the date of the top folder is kept with its list.
            outdated: self.lists_are_kept
                && path == self.path
                && volumes::smb_modified(path).is_ok_and(|now| now != modified),
        })
    }

    fn list(&self, path: &Path) -> io::Result<Folder> {
        // The dates come first. If the folder changes while it is read, they are old at the next
        // look.
        let dates = self.ask(path)?;
        #[cfg(test)]
        if let Some(old) = self.old_lists.lock().unwrap().get(path) {
            return Ok(Folder {
                dates: Some(dates),
                ..old.clone()
            });
        }
        let mut found = Folder {
            dates: Some(dates),
            outdated: dates.outdated,
            ..Folder::default()
        };
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            let name = entry.file_name();
            let kind = match entry.file_type() {
                Ok(kind) => kind,
                // It went away just now.
                Err(error) if gone(&error) => continue,
                Err(error) => return Err(error),
            };
            let mut number = DefaultHasher::new();
            (&name, kind.is_dir()).hash(&mut number);
            found.names = found.names.wrapping_add(number.finish());
            if is_ignored_entry_name(&name.to_string_lossy()) {
                continue;
            }
            if kind.is_dir() {
                found.folders.insert(name);
            } else if video_extension(Path::new(&name)) != VideoExtension::No {
                let video = match entry.metadata() {
                    Ok(meta) => Video::of(&meta),
                    Err(error) if gone(&error) => {
                        found.outdated |= self.lists_are_kept;
                        continue;
                    }
                    Err(_) => Video::default(),
                };
                found.videos.insert(name, video);
            }
        }
        if !volumes::numbers_last(path, dates.device)? {
            for video in found.videos.values_mut() {
                video.number = None;
            }
        }
        Ok(found)
    }
}

impl Changes {
    fn add(&mut self, more: Self) {
        self.left.extend(more.left);
        self.arrived.extend(more.arrived);
    }
}

impl Known {
    fn new(shares: Vec<Share>, stopped: Arc<AtomicBool>) -> Self {
        Self {
            shares: shares.into(),
            folders: BTreeMap::new(),
            contradicted: false,
            stopped,
        }
    }

    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    /// The first lists can be old ones already.
    fn list_shares(&mut self) {
        let shares = self.shares.iter().map(|share| share.path.clone());
        self.list_all(shares.collect());
        self.contradicted = self.folders.values().any(|folder| folder.outdated);
    }

    /// Lists folders that are not known yet, and all the folders in them.
    fn list_all(&mut self, mut folders: Vec<PathBuf>) {
        while let Some(path) = folders.pop() {
            if self.stopped() {
                return;
            }
            let Some(share) = Share::of(&self.shares, &path) else {
                continue;
            };
            // The next look tries one again that cannot be read.
            let mut found = share.list(&path).unwrap_or_default();
            // Not all of them should be due at the same look.
            found.looks = (self.folders.len() % usize::from(LISTED_EVERY)) as u8;
            folders.extend(found.folders.iter().map(|name| path.join(name)));
            self.folders.insert(path, found);
        }
    }

    /// Compares every folder with what is known of it. After one of the `rests`, every folder is
    /// listed, as Linux should have let go of old lists.
    fn look(&mut self, rests: u32) -> Changes {
        self.contradicted = false;
        let shares = Arc::clone(&self.shares);
        let mut changes = Changes::default();
        // All of them are asked for before one is listed. Linux gives up the file numbers of an SMB
        // server if it finds a folder at a new place before it has missed it at the old one.
        for (share, path, there) in self.ask_all(&shares, rests) {
            if self.stopped() {
                break;
            }
            if there {
                self.list_again(share, &path, rests, &mut changes);
            } else if let Some(parent) = path.parent()
                && self.folders.contains_key(parent)
                && self.folders.contains_key(&path)
            {
                // The folder that it was in can have its date from before.
                self.list_again(share, parent, rests, &mut changes);
                self.contradicted |=
                    share.lists_are_kept && rests < RESTS && self.folders.contains_key(&path);
            }
        }
        changes
    }

    /// The folders to list again, and those that are not there any more (`false`).
    fn ask_all<'a>(&mut self, shares: &'a [Share], rests: u32) -> Vec<(&'a Share, PathBuf, bool)> {
        let mut found = Vec::new();
        let mut away: Option<&Path> = None;
        for (path, folder) in &mut self.folders {
            if self.stopped.load(Ordering::Relaxed) {
                break;
            }
            let Some(share) = Share::of(shares, path) else {
                continue;
            };
            if away == Some(&share.path) {
                continue;
            }
            folder.looks = folder.looks.saturating_add(1);
            let due = folder.looks >= LISTED_EVERY || (rests > 0 && share.lists_are_kept);
            match share.ask(path) {
                Ok(now) if folder.dates == Some(now) && !due => {}
                // The empty folder shows that the share is mounted on.
                Ok(now)
                    if *path == share.path
                        && folder.dates.is_some_and(|dates| dates.device != now.device) =>
                {
                    away = Some(&share.path);
                }
                Ok(_) => found.push((share, path.clone(), true)),
                // Asking for each folder of a share that is away could take hours.
                Err(_) if share.ask(&share.path).is_err() => away = Some(&share.path),
                Err(error) if gone(&error) && folder.dates.is_some() => {
                    found.push((share, path.clone(), false));
                }
                Err(_) => {}
            }
        }
        found
    }

    /// Lists a known folder again, to compare it with what it held before.
    fn list_again(&mut self, share: &Share, path: &Path, rests: u32, changes: &mut Changes) {
        let Some(before) = self.folders.get(path) else {
            return;
        };
        // Files would look deleted if part of the list was taken for all of it.
        let Ok(mut now) = share.list(path) else {
            return;
        };
        // Something has changed in the folder, and the list does not show it. That can also have
        // been a file that came and went.
        let doubtful = share.lists_are_kept
            && before.names == now.names
            && before.videos == now.videos
            && before.dates.is_some_and(|dates| Some(dates) != now.dates);
        if (now.outdated && rests < RESTS) || (doubtful && rests == 0) {
            self.contradicted = true;
            return;
        }
        let before = self.folders.remove(path).unwrap_or_default();
        // It is due again when it would have been.
        now.looks = before.looks % LISTED_EVERY;
        let full = |name: &OsString| path.join(name);
        for name in before.folders.difference(&now.folders) {
            self.forget_below(&full(name));
            changes.left.push(full(name));
        }
        for (name, old) in &before.videos {
            match now.videos.get(name) {
                Some(new) if new == old => {}
                Some(new) if !new.replaces(old) => changes.arrived.push(full(name)),
                _ => changes.left.push(full(name)),
            }
        }
        let new = |name: &&OsString| !before.videos.contains_key(*name);
        changes
            .arrived
            .extend(now.videos.keys().filter(new).map(full));
        let folders: Vec<_> = now.folders.difference(&before.folders).map(full).collect();
        changes.arrived.extend(folders.iter().cloned());
        self.folders.insert(path.to_owned(), now);
        self.list_all(folders);
    }

    /// Takes out what the system has reported, which is then no longer missed.
    fn forget_all(&mut self, reported: WatchPaths) {
        for path in reported.into_scope().unwrap_or_default() {
            if let (Some(parent), Some(name)) = (path.parent(), path.file_name())
                && let Some(folder) = self.folders.get_mut(parent)
            {
                folder.folders.remove(name);
                folder.videos.remove(name);
            }
            self.forget_below(&path);
        }
    }

    fn forget_below(&mut self, path: &Path) {
        let from = (Bound::Included(path), Bound::Unbounded);
        let below: Vec<_> = self
            .folders
            .range::<Path, _>(from)
            .map(|(folder, _)| folder)
            .take_while(|folder| folder.starts_with(path))
            .cloned()
            .collect();
        for folder in below {
            self.folders.remove(&folder);
        }
    }
}

impl Video {
    fn of(meta: &fs::Metadata) -> Self {
        Self {
            number: Some(meta.ino()),
            size: meta.len(),
            modified: (meta.mtime(), meta.mtime_nsec()),
        }
    }

    /// Whether this is another file than `old`, and not the same one with another content.
    fn replaces(&self, old: &Self) -> bool {
        matches!((self.number, old.number), (Some(new), Some(old)) if new != old)
    }
}

fn gone(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Core::folder_watch::Left;

    /// A folder that is looked at as if it were on a share.
    struct Library {
        root: PathBuf,
        known: Known,
    }

    impl Library {
        fn new(name: &str, files: &[&str]) -> Self {
            let root =
                std::env::temp_dir().join(format!("kinochest-share-{name}-{}", std::process::id()));
            for file in files {
                write(&root.join(file), b"video");
            }
            let mut known = Known::new(vec![Share::new(root.clone())], Arc::default());
            known.list_shares();
            Self { root, known }
        }

        fn path(&self, name: &str) -> PathBuf {
            self.root.join(name)
        }

        /// The clock of a filesystem can stand still for some milliseconds.
        fn change(&self, how: impl FnOnce(&Path) -> io::Result<()>) {
            thread::sleep(Duration::from_millis(20));
            how(&self.root).unwrap();
        }

        fn look(&mut self) -> Changes {
            self.look_after(0)
        }

        fn look_after(&mut self, rests: u32) -> Changes {
            let mut changes = self.known.look(rests);
            changes.left.sort();
            changes.arrived.sort();
            changes
        }

        fn found(&self, left: &[&str], arrived: &[&str]) -> Changes {
            let paths = |names: &[&str]| names.iter().map(|name| self.path(name)).collect();
            Changes {
                left: paths(left),
                arrived: paths(arrived),
            }
        }

        fn share(&mut self) -> &mut Share {
            &mut Arc::get_mut(&mut self.known.shares).unwrap()[0]
        }

        /// From now on, every list is the one from before, as with a server that grants them.
        fn keep_lists(&mut self) {
            let lists = self.known.folders.clone();
            let share = self.share();
            share.lists_are_kept = true;
            share.old_lists = Mutex::new(lists);
        }

        fn let_go_of_lists(&mut self) {
            self.share().old_lists = Mutex::default();
        }

        /// As if a video in the list of this folder were gone.
        fn outdate(&mut self, name: &str) {
            let path = self.path(name);
            let lists = self.share().old_lists.get_mut().unwrap();
            lists.get_mut(&path).unwrap().outdated = true;
            self.known.folders.get_mut(&path).unwrap().looks = LISTED_EVERY;
        }

        /// As on a server that leaves the dates of its folders alone.
        fn keep_dates(&mut self) {
            let share = &self.known.shares[0];
            for (path, folder) in &mut self.known.folders {
                if let Ok(dates) = share.ask(path) {
                    folder.dates = Some(dates);
                }
            }
        }

        /// Every folder has been listed again after that many looks.
        fn look_until_listed(&mut self) -> Vec<Changes> {
            (0..LISTED_EVERY)
                .map(|_| self.look())
                .filter(|changes| *changes != Changes::default())
                .collect()
        }
    }

    impl Drop for Library {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn write(path: &Path, content: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    #[test]
    fn a_look_finds_what_others_delete_rename_move_and_add() {
        let files = ["Show/Season 01/E01.mkv", "Show/Season 01/E02.mkv", "Up.mkv"];
        let mut library = Library::new("changes", &files);
        assert_eq!(library.look(), Changes::default());

        library.change(|root| fs::remove_file(root.join("Show/Season 01/E01.mkv")));
        assert_eq!(
            library.look(),
            library.found(&["Show/Season 01/E01.mkv"], &[])
        );
        assert_eq!(library.look(), Changes::default());

        // A folder is named without what is in it, which is looked at in its new place.
        library.change(|root| fs::rename(root.join("Show"), root.join("Old Show")));
        assert_eq!(library.look(), library.found(&["Show"], &["Old Show"]));
        library.change(|root| {
            fs::rename(
                root.join("Old Show/Season 01/E02.mkv"),
                root.join("Special.mkv"),
            )
        });
        assert_eq!(
            library.look(),
            library.found(&["Old Show/Season 01/E02.mkv"], &["Special.mkv"])
        );

        library.change(|root| {
            write(&root.join("New/Season 01/E01.mkv"), b"video");
            fs::remove_dir_all(root.join("Old Show"))
        });
        assert_eq!(library.look(), library.found(&["Old Show"], &["New"]));
        library.change(|root| fs::remove_file(root.join("New/Season 01/E01.mkv")));
        assert_eq!(
            library.look(),
            library.found(&["New/Season 01/E01.mkv"], &[])
        );
        assert!(library.look_until_listed().is_empty());
    }

    #[test]
    fn only_videos_and_the_folders_that_a_scan_reads_count() {
        let files = [
            "Up.mkv",
            "Up.srt",
            "@eaDir/Up.mkv",
            "#recycle/Old.mkv",
            ".Trash-1000/files/Gone.mkv",
        ];
        let mut library = Library::new("others", &files);
        library.change(|root| {
            for name in &files[1..] {
                fs::remove_file(root.join(name))?;
            }
            fs::write(root.join("notes.txt"), "Watch this")
        });
        assert_eq!(library.look(), Changes::default());
        assert!(library.look_until_listed().is_empty());
        assert_eq!(library.known.folders.len(), 1);
    }

    #[test]
    fn another_file_with_the_name_of_a_video_is_told_from_the_same_file_written_over() {
        let mut library = Library::new("replaced", &["Films/Up.mkv"]);
        library.change(|root| {
            fs::write(root.join("Films/Up.part"), b"video")?;
            fs::rename(root.join("Films/Up.part"), root.join("Films/Up.mkv"))
        });
        assert_eq!(library.look(), library.found(&["Films/Up.mkv"], &[]));
        // Only the date of the video itself changes now.
        library.change(|root| fs::write(root.join("Films/Up.mkv"), b"a longer video"));
        assert_eq!(
            library.look_until_listed(),
            [library.found(&[], &["Films/Up.mkv"])]
        );
        // Without lasting numbers, another file cannot be told from the same one written over.
        let numbered = Video {
            number: Some(4),
            size: 1,
            modified: (2, 3),
        };
        let other = Video {
            number: Some(5),
            ..numbered
        };
        let unknown = Video {
            number: None,
            ..numbered
        };
        assert!(other.replaces(&numbered));
        assert!(!numbered.replaces(&numbered));
        assert!(!unknown.replaces(&numbered) && !numbered.replaces(&unknown));
    }

    #[test]
    fn a_share_that_is_away_has_lost_nothing() {
        let mut library = Library::new("away", &["Show/E01.mkv", "Up.mkv"]);
        let elsewhere = library.root.with_extension("away");
        fs::rename(&library.root, &elsewhere).unwrap();
        assert!(library.look_until_listed().is_empty());

        // It is back, and one video was deleted meanwhile.
        fs::rename(&elsewhere, &library.root).unwrap();
        library.change(|root| fs::remove_file(root.join("Up.mkv")));
        assert_eq!(library.look(), library.found(&["Up.mkv"], &[]));

        // Another filesystem shows in its place: the folder that it was mounted on.
        let root = library.root.clone();
        let folder = library.known.folders.get_mut(&root).unwrap();
        folder.dates.as_mut().unwrap().device += 1;
        library.change(|root| fs::remove_dir_all(root.join("Show")));
        assert!(library.look_until_listed().is_empty());
    }

    #[test]
    fn a_folder_that_cannot_be_read_has_lost_nothing() {
        use std::os::unix::fs::PermissionsExt;
        let mut library = Library::new("locked", &["Private/Up.mkv"]);
        let set = |path: &Path, mode| fs::set_permissions(path, fs::Permissions::from_mode(mode));
        library.change(|root| set(&root.join("Private"), 0o000));
        if fs::read_dir(library.path("Private")).is_err() {
            assert!(library.look_until_listed().is_empty());
        } else {
            eprintln!("skipped: this user reads every folder");
        }
        library.change(|root| set(&root.join("Private"), 0o755));
        assert!(library.look_until_listed().is_empty());

        // The same goes for one that could not be read at first. Its videos are new afterwards.
        let folder = library.path("Private");
        library.known.folders.insert(folder, Folder::default());
        assert_eq!(library.look(), library.found(&[], &["Private/Up.mkv"]));
    }

    #[test]
    fn a_server_that_never_changes_the_dates_of_its_folders_hides_nothing() {
        let files = ["Show/Season 01/E01.mkv", "Show/Season 02/E01.mkv"];
        let mut library = Library::new("dates", &files);
        // A folder that is gone cannot give its date.
        library.change(|root| fs::remove_dir_all(root.join("Show/Season 01")));
        library.keep_dates();
        assert_eq!(library.look(), library.found(&["Show/Season 01"], &[]));
        // For a video, it takes until the folder is listed anyway.
        library.change(|root| fs::remove_file(root.join("Show/Season 02/E01.mkv")));
        library.keep_dates();
        assert_eq!(
            library.look_until_listed(),
            [library.found(&["Show/Season 02/E01.mkv"], &[])]
        );
    }

    #[test]
    fn what_an_old_list_hides_is_found_after_the_share_was_left_alone() {
        let files = ["Show/E01.mkv", "Show/E02.mkv", "Film/Film.mkv", "Up.mkv"];
        let mut library = Library::new("old-lists", &files);
        library.keep_lists();
        let old = |library: &mut Library, rests| {
            assert_eq!(library.look_after(rests), Changes::default());
            assert!(library.known.contradicted);
        };
        // Only the date of its folder tells that a video is gone.
        library.change(|root| fs::remove_file(root.join("Show/E01.mkv")));
        old(&mut library, 0);
        old(&mut library, 0);
        library.let_go_of_lists();
        assert_eq!(library.look_after(1), library.found(&["Show/E01.mkv"], &[]));
        assert!(!library.known.contradicted);

        // The list still has a folder that the server does not find.
        library.keep_lists();
        library.change(|root| fs::rename(root.join("Film"), root.join("Old Film")));
        library.keep_dates();
        old(&mut library, 0);
        // Something has used the list in the first pause.
        old(&mut library, 1);
        library.let_go_of_lists();
        assert_eq!(
            library.look_after(2),
            library.found(&["Film"], &["Old Film"])
        );
        assert!(!library.known.contradicted);

        // The list names a video that the server does not find. After two pauses, it has to do.
        library.keep_lists();
        library.outdate("Show");
        old(&mut library, 0);
        old(&mut library, 1);
        assert_eq!(library.look_after(2), Changes::default());
        assert!(!library.known.contradicted);
        library.let_go_of_lists();
        assert!(library.look_until_listed().is_empty());
        assert!(!library.known.contradicted);
    }

    #[test]
    fn a_new_date_without_new_names_is_believed_after_one_pause() {
        let mut library = Library::new("came-and-went", &["Show/E01.mkv", "Up.mkv"]);
        let came_and_went = |root: &Path| {
            fs::write(root.join("Show/temporary"), b"")?;
            fs::remove_file(root.join("Show/temporary"))
        };
        // Where Linux keeps no lists, none can be old.
        library.change(came_and_went);
        assert_eq!(library.look(), Changes::default());
        assert!(!library.known.contradicted);

        library.share().lists_are_kept = true;
        library.change(came_and_went);
        assert_eq!(library.look(), Changes::default());
        assert!(library.known.contradicted);
        assert_eq!(library.look_after(1), Changes::default());
        assert!(!library.known.contradicted);
        // A list that shows a change is a new one.
        library.change(|root| fs::remove_file(root.join("Up.mkv")));
        assert_eq!(library.look(), library.found(&["Up.mkv"], &[]));
        library.change(|root| fs::remove_dir_all(root.join("Show")));
        assert_eq!(library.look(), library.found(&["Show"], &[]));
        assert!(!library.known.contradicted);
    }

    #[test]
    fn lists_are_all_read_again_once_they_are_new() {
        let mut library = Library::new("anew", &["Show/E01.mkv", "Film/Up.mkv"]);
        library.change(|root| {
            fs::remove_file(root.join("Show/E01.mkv"))?;
            fs::remove_file(root.join("Film/Up.mkv"))
        });
        library.keep_dates();
        for folder in library.known.folders.values_mut() {
            folder.looks = 0;
        }
        assert_eq!(library.look(), Changes::default());
        // On other shares, there are no old lists.
        assert_eq!(library.look_after(1), Changes::default());
        library.share().lists_are_kept = true;
        library.keep_dates();
        assert_eq!(
            library.look_after(1),
            library.found(&["Film/Up.mkv", "Show/E01.mkv"], &[])
        );
    }

    #[test]
    fn what_the_system_has_reported_is_not_found_again() {
        let files = ["Show/E01.mkv", "Show/E02.mkv", "Old/E01.mkv", "Up.mkv"];
        let mut library = Library::new("reported", &files);
        library.change(|root| {
            fs::remove_file(root.join("Show/E01.mkv"))?;
            fs::rename(root.join("Old"), root.join("New"))
        });
        let mut reported = WatchPaths::default();
        reported.record(&Left::Paths(vec![
            library.path("Show/E01.mkv"),
            library.path("Old"),
            library.path("New"),
        ]));
        library.known.forget_all(reported);
        assert_eq!(library.look(), library.found(&[], &["New"]));
        library.change(|root| fs::remove_file(root.join("New/E01.mkv")));
        assert_eq!(library.look(), library.found(&["New/E01.mkv"], &[]));

        // The names are lost after too many reports. Then everything is reported.
        library.change(|root| fs::remove_file(root.join("Up.mkv")));
        let mut reported = WatchPaths::default();
        reported.record(&Left::Anything);
        library.known.forget_all(reported);
        assert_eq!(library.look(), library.found(&["Up.mkv"], &[]));
    }

    #[test]
    fn large_libraries_and_slow_connections_get_longer_pauses() {
        let seconds = Duration::from_secs;
        assert_eq!(pause_after(Duration::ZERO, 0, PAUSE), seconds(10));
        assert_eq!(pause_after(seconds(2), 999, PAUSE), seconds(10));
        assert_eq!(pause_after(seconds(2), 3000, PAUSE), seconds(30));
        assert_eq!(pause_after(seconds(45), 3000, PAUSE), seconds(45));
        assert_eq!(pause_after(seconds(180), 3000, PAUSE), seconds(60));
    }

    #[test]
    fn the_folders_are_not_all_listed_at_the_same_look() {
        let files: Vec<String> = (0..40).map(|n| format!("Film {n:02}/Film.mkv")).collect();
        let files: Vec<&str> = files.iter().map(String::as_str).collect();
        let mut library = Library::new("spread", &files);
        let assert_spread = |library: &Library| {
            let mut due = [0; LISTED_EVERY as usize];
            for folder in library.known.folders.values() {
                due[usize::from(folder.looks)] += 1;
            }
            assert!(due.iter().all(|&count| (5..=6).contains(&count)), "{due:?}");
        };
        assert_spread(&library);
        library.look_until_listed();
        assert_spread(&library);
        // Not even after all of them were.
        library.share().lists_are_kept = true;
        library.look_after(1);
        assert_spread(&library);
    }
}
