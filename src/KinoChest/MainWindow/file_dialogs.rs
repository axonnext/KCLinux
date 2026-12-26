//! The desktop's file dialogs. KinoChest asks the desktop portal for them, and zenity where there is
//! no portal. A portal can also be installed and never start: since version 1.22 it waits for a
//! session that some desktops do not announce, XFCE 4.20 among them.
use log::{Level, LevelFilter, Log, Metadata, Record};
use rfd::AsyncFileDialog;
use slint::WindowHandle;
use std::{
    env,
    ffi::{OsStr, OsString},
    future::poll_fn,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    task::{Poll, Waker},
    thread,
    time::Duration,
};

const NO_DIALOG: &str =
    "This desktop has no file dialog for KinoChest to open. Install the package zenity.";

/// How long the desktop may take to start its portal.
const PATIENCE: Duration = Duration::from_secs(20);

pub(crate) struct Dialog {
    pub(crate) title: &'static str,
    pub(crate) wanted: Wanted,
    /// The folder that it opens in. Without one, the desktop decides.
    pub(crate) start: Option<PathBuf>,
}

pub(crate) enum Wanted {
    Folder,
    /// A file of this kind.
    File(Kind),
    /// A file to write, with the name that is suggested for it.
    NewFile(Kind, &'static str),
}

/// Files with this ending, and what they are called.
#[derive(Clone, Copy)]
pub(crate) struct Kind {
    pub(crate) name: &'static str,
    pub(crate) ending: &'static str,
}

/// Waits for the choice in a file dialog. There is none when it was closed without one, and an
/// error when the desktop has no dialog to show.
pub(crate) async fn choose(
    parent: WindowHandle,
    dialog: Dialog,
) -> Result<Option<PathBuf>, &'static str> {
    let chosen = if on_a_thread(portal_has_file_dialogs).await {
        ask_portal(parent, dialog).await
    } else {
        on_a_thread(move || ask_zenity(&dialog)).await
    };
    chosen.map(|path| path.as_deref().map(as_usual))
}

/// The path as it is usually written: KDE ends a folder's with a slash.
fn as_usual(path: &Path) -> PathBuf {
    path.components().collect()
}

/// Runs the work on a thread of its own and waits for it without holding up the window.
async fn on_a_thread<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let shared = Arc::new(Mutex::new((None::<T>, None::<Waker>)));
    let done = Arc::clone(&shared);
    thread::spawn(move || {
        let result = work();
        let mut done = done.lock().unwrap_or_else(PoisonError::into_inner);
        done.0 = Some(result);
        if let Some(waiting) = done.1.take() {
            waiting.wake();
        }
    });
    poll_fn(move |task| {
        let mut shared = shared.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(result) = shared.0.take() {
            return Poll::Ready(result);
        }
        shared.1 = Some(task.waker().clone());
        Poll::Pending
    })
    .await
}

fn portal_has_file_dialogs() -> bool {
    let ask = || {
        zbus::blocking::connection::Builder::session()?
            .method_timeout(PATIENCE)
            .build()?
            .call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &("org.freedesktop.portal.FileChooser", "version"),
            )
    };
    ask().is_ok()
}

async fn ask_portal(
    parent: WindowHandle,
    Dialog {
        title,
        wanted,
        start,
    }: Dialog,
) -> Result<Option<PathBuf>, &'static str> {
    // Anyone may have set a logger before, and then this one hears nothing.
    if log::set_logger(&Listener).is_ok() {
        log::set_max_level(LevelFilter::Error);
    }
    UNAVAILABLE.store(false, Ordering::Relaxed);
    let mut dialog = AsyncFileDialog::new().set_title(title).set_parent(&parent);
    if let Some(start) = start {
        dialog = dialog.set_directory(start);
    }
    let chosen = match wanted {
        Wanted::Folder => dialog.pick_folder().await,
        Wanted::File(kind) => {
            dialog
                .add_filter(kind.name, &[kind.ending])
                .pick_file()
                .await
        }
        Wanted::NewFile(kind, name) => {
            dialog
                .add_filter(kind.name, &[kind.ending])
                .set_file_name(name)
                .save_file()
                .await
        }
    };
    match chosen {
        Some(file) => Ok(Some(file.path().to_owned())),
        None if UNAVAILABLE.load(Ordering::Relaxed) => Err(NO_DIALOG),
        None => Ok(None),
    }
}

static UNAVAILABLE: AtomicBool = AtomicBool::new(false);

/// If the portal fails after all, rfd starts zenity. It only tells the log when that fails too.
struct Listener;

impl Log for Listener {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() == Level::Error && metadata.target().starts_with("rfd::")
    }

    fn log(&self, record: &Record) {
        if self.enabled(record.metadata()) && record.args().to_string().contains("zenity") {
            UNAVAILABLE.store(true, Ordering::Relaxed);
        }
    }

    fn flush(&self) {}
}

fn ask_zenity(dialog: &Dialog) -> Result<Option<PathBuf>, &'static str> {
    let answer = Command::new("zenity")
        .args(zenity_arguments(dialog, env::home_dir()))
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|_| NO_DIALOG)?;
    let path = answer.stdout.strip_suffix(b"\n").unwrap_or(&answer.stdout);
    // It fails, and prints nothing, when it is closed without a choice.
    let chosen = answer.status.success() && !path.is_empty();
    Ok(chosen.then(|| PathBuf::from(OsStr::from_bytes(path))))
}

/// zenity shows the files that were used last when it is not told where to start. zenity 3 opens the
/// folder that it is told, and zenity 4 the one around it, with this one selected.
fn zenity_arguments(dialog: &Dialog, home: Option<PathBuf>) -> Vec<OsString> {
    let title = format!("--title={}", dialog.title);
    let mut arguments: Vec<OsString> = vec!["--file-selection".into(), title.into()];
    let (kind, name) = match dialog.wanted {
        Wanted::Folder => {
            arguments.push("--directory".into());
            (None, "")
        }
        Wanted::File(kind) => (Some(kind), ""),
        Wanted::NewFile(kind, name) => {
            arguments.push("--save".into());
            (Some(kind), name)
        }
    };
    if let Some(kind) = kind {
        arguments.push(format!("--file-filter={} | *.{}", kind.name, kind.ending).into());
    }
    if let Some(folder) = dialog.start.clone().or(home) {
        let mut start = OsString::from("--filename=");
        // Joining an empty name leaves the slash at the end that tells zenity it is a folder.
        start.push(folder.join(name));
        arguments.push(start);
    }
    arguments
}

#[cfg(test)]
mod tests {
    use super::*;

    const KIND: Kind = Kind {
        name: "AXON Next catalogue",
        ending: "axn2",
    };

    #[test]
    fn zenity_is_told_what_to_ask_for_and_where_to_start() {
        let ask = |wanted, start: Option<&str>, home: Option<&str>| {
            let dialog = Dialog {
                title: "Add Library",
                wanted,
                start: start.map(PathBuf::from),
            };
            zenity_arguments(&dialog, home.map(PathBuf::from))
                .into_iter()
                .map(|argument| argument.into_string().unwrap())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ask(Wanted::Folder, None, Some("/home/ana")),
            [
                "--file-selection",
                "--title=Add Library",
                "--directory",
                "--filename=/home/ana/"
            ]
        );
        assert_eq!(
            ask(Wanted::File(KIND), Some("/srv/films"), Some("/home/ana")),
            [
                "--file-selection",
                "--title=Add Library",
                "--file-filter=AXON Next catalogue | *.axn2",
                "--filename=/srv/films/"
            ]
        );
        assert_eq!(
            ask(
                Wanted::NewFile(KIND, "media_catalog.axn2"),
                Some("/srv"),
                None
            ),
            [
                "--file-selection",
                "--title=Add Library",
                "--save",
                "--file-filter=AXON Next catalogue | *.axn2",
                "--filename=/srv/media_catalog.axn2"
            ]
        );
        // Nothing is made up for a user without a home folder.
        assert_eq!(ask(Wanted::Folder, None, None).len(), 3);
    }

    #[test]
    fn the_path_of_a_folder_is_written_the_same_on_every_desktop() {
        // Paths compare as equal with and without the slash, their texts do not.
        let usual = |path: &str| as_usual(Path::new(path)).into_os_string();
        assert_eq!(usual("/home/ana/Videos/"), "/home/ana/Videos");
        assert_eq!(usual("/home/ana/Videos"), "/home/ana/Videos");
        assert_eq!(usual("/"), "/");
    }

    #[test]
    fn a_thread_hands_its_result_to_the_one_who_waits() {
        use std::{future::Future, pin::pin, task::Context, thread::Thread};
        struct Unpark(Thread);
        impl std::task::Wake for Unpark {
            fn wake(self: Arc<Self>) {
                self.0.unpark();
            }
        }
        let waker = Waker::from(Arc::new(Unpark(thread::current())));
        let mut task = Context::from_waker(&waker);
        for delay in [0, 30] {
            let mut waiting = pin!(on_a_thread(move || {
                thread::sleep(Duration::from_millis(delay));
                delay
            }));
            let result = loop {
                match waiting.as_mut().poll(&mut task) {
                    Poll::Ready(result) => break result,
                    Poll::Pending => thread::park(),
                }
            };
            assert_eq!(result, delay);
        }
    }
}
