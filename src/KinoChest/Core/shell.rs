//! Hands a video, a folder or a web page to the program that the desktop opens it with. Nothing that
//! stayed shut counts as opened. These calls can wait for a sleeping drive and for the desktop. Make
//! them on a background thread.
use std::{
    ffi::OsStr,
    io,
    os::unix::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

/// Who has a file that the desktop opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Opened {
    /// The program for its kind.
    Program,
    /// Nobody yet. The desktop has no program for its kind, and a window of its own is open: KDE
    /// asks for one, and XFCE says that there is none.
    Nobody,
}

/// Every desktop has it. It leaves the work to the desktop, or finds the program itself.
const XDG_OPEN: &str = "xdg-open";

/// When `xdg-open` is done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Desktop {
    /// KDE and XFCE: once the program has started, or once their window about it is closed.
    Asks,
    /// GNOME, Cinnamon and MATE: once the program has started, or at once if there is none.
    Answers,
    /// It can start the program itself, and is then busy for as long as that runs.
    Unknown,
}

impl Desktop {
    /// Goes by what `xdg-open` goes by.
    fn of_session(variable: impl Fn(&str) -> Option<String>) -> Self {
        let set = |name| variable(name).filter(|value| !value.is_empty());
        let Some(names) = set("XDG_CURRENT_DESKTOP") else {
            return match set("KDE_FULL_SESSION") {
                Some(_) => Self::Asks,
                None => Self::Unknown,
            };
        };
        names
            .to_ascii_lowercase()
            .split(':')
            .find_map(|name| match name {
                "kde" | "xfce" => Some(Self::Asks),
                "gnome" | "x-cinnamon" | "cinnamon" | "mate" => Some(Self::Answers),
                _ => None,
            })
            .unwrap_or(Self::Unknown)
    }

    /// How long it may take to say that there is no program. If it is still busy then, it is
    /// showing what it opened, or its window about it.
    fn time(self) -> Duration {
        Duration::from_secs(match self {
            Self::Asks | Self::Answers => 20,
            Self::Unknown => 2,
        })
    }
}

/// Opens a file with the program that the desktop has for its kind.
pub(crate) fn open_file(path: &Path) -> io::Result<Opened> {
    let desktop = Desktop::of_session(|name| std::env::var(name).ok());
    let busy = run(XDG_OPEN, path.as_os_str(), desktop.time())?;
    Ok(if busy && desktop == Desktop::Asks {
        Opened::Nobody
    } else {
        Opened::Program
    })
}

/// Opens a folder in the file manager.
pub(crate) fn open_folder(path: &Path) -> io::Result<()> {
    run(XDG_OPEN, path.as_os_str(), Desktop::Unknown.time()).map(|_| ())
}

/// Opens a web page in the browser.
pub(crate) fn open_page(url: &str) -> io::Result<()> {
    run(XDG_OPEN, url.as_ref(), Desktop::Unknown.time()).map(|_| ())
}

/// Whether `launcher` was still busy with it after that time. It is asked only once: when somebody
/// closes the window of the desktop without an answer, another launcher would open the next one.
fn run(launcher: &str, target: &OsStr, time: Duration) -> io::Result<bool> {
    let mut child = Command::new(launcher)
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // They belong to the start of KinoChest. With them, the window of a player could count as
        // an old one, and open behind the others.
        .env_remove("DESKTOP_STARTUP_ID")
        .env_remove("XDG_ACTIVATION_TOKEN")
        // The player stays open when KinoChest is closed in a terminal.
        .process_group(0)
        .spawn()
        .map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => io::Error::new(
                error.kind(),
                format!("{launcher} was not found. Install xdg-utils."),
            ),
            _ => error,
        })?;
    let started = Instant::now();
    loop {
        match child.try_wait()? {
            Some(status) if status.success() => return Ok(false),
            Some(_) => {
                return Err(io::Error::other(
                    "the desktop has no program for it. Choose a default application in its settings.",
                ));
            }
            None if started.elapsed() < time => thread::sleep(Duration::from_millis(20)),
            None => break,
        }
    }
    // Somebody has to wait for its end, or it stays in the list of processes until KinoChest is
    // closed.
    let _ = thread::Builder::new()
        .name("launcher-end".into())
        .spawn(move || child.wait());
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf};

    #[test]
    fn a_desktop_that_answers_is_given_the_time_to() {
        let desktop = |current: Option<&str>, session: Option<&str>| {
            Desktop::of_session(|name| match name {
                "XDG_CURRENT_DESKTOP" => current.map(str::to_owned),
                "KDE_FULL_SESSION" => session.map(str::to_owned),
                _ => None,
            })
        };
        for (current, session, expected) in [
            (Some("KDE"), Some("true"), Desktop::Asks),
            (Some("custom:KDE"), None, Desktop::Asks),
            (Some("XFCE"), None, Desktop::Asks),
            (None, Some("true"), Desktop::Asks),
            (Some(""), Some("true"), Desktop::Asks),
            (Some("GNOME"), None, Desktop::Answers),
            (Some("ubuntu:GNOME"), None, Desktop::Answers),
            (Some("X-Cinnamon"), None, Desktop::Answers),
            (Some("MATE"), None, Desktop::Answers),
            (Some("sway"), None, Desktop::Unknown),
            (Some("LXQt"), Some("true"), Desktop::Unknown),
            (None, None, Desktop::Unknown),
        ] {
            assert_eq!(desktop(current, session), expected, "{current:?}");
        }
        assert!(Desktop::Answers.time() > Desktop::Unknown.time());
    }

    /// A launcher that does this, in a folder of its own.
    fn launcher(name: &str, script: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("kinochest-launcher-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir(&folder).unwrap();
        let path = folder.join("open");
        fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    /// Another test can be starting a process just now, which has the new script open for a moment.
    fn try_run(path: &Path, target: &str, time: Duration) -> io::Result<bool> {
        loop {
            match run(path.to_str().unwrap(), target.as_ref(), time) {
                Err(error) if error.kind() == io::ErrorKind::ExecutableFileBusy => {
                    thread::sleep(Duration::from_millis(5));
                }
                result => return result,
            }
        }
    }

    #[test]
    fn a_launcher_is_asked_once_and_its_answer_counts() {
        const LONG: Duration = Duration::from_secs(20);
        let opens = launcher("opens", "printf '%s' \"$1\" > \"${0%/*}/given\"");
        let name = "/films/Amélie & \"Co\" (2001).mkv";
        assert!(!try_run(&opens, name, LONG).unwrap());
        assert_eq!(
            fs::read_to_string(opens.with_file_name("given")).unwrap(),
            name
        );

        // The desktop asked for a program, and the window was closed.
        let refuses = launcher("refuses", "echo asked >> \"${0%/*}/log\"; exit 4");
        let error = try_run(&refuses, name, LONG).unwrap_err().to_string();
        assert!(
            error.contains("no program") && !error.contains("exit"),
            "{error}"
        );
        let log = fs::read_to_string(refuses.with_file_name("log")).unwrap();
        assert_eq!(log, "asked\n");

        // A player that `xdg-open` started itself.
        let plays = launcher("plays", "exec sleep 2");
        assert!(try_run(&plays, name, Duration::from_millis(100)).unwrap());

        let missing = opens.with_file_name("missing");
        let error = try_run(&missing, name, LONG).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert!(error.to_string().contains("Install xdg-utils"));
        for path in [opens, refuses, plays] {
            fs::remove_dir_all(path.parent().unwrap()).unwrap();
        }
    }
}
