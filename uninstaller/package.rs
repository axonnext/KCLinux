//! The package that KinoChest was installed from. Only an administrator may remove it, so the
//! desktop asks for a password.
use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// The package installs this beside the uninstaller. It takes no argument and removes the package
/// that it belongs to, so nothing can point an administrator's rights at anything else.
const SCRIPT: &str = "remove-package";

/// Why the package is still there.
#[derive(Debug, PartialEq, Eq)]
pub enum Kept {
    /// The question for the password was closed.
    Cancelled,
    Failed(String),
}

/// Nothing when KinoChest was built here, or was installed without a package.
pub fn script() -> Option<PathBuf> {
    let script = std::env::current_exe().ok()?.with_file_name(SCRIPT);
    script.is_file().then_some(script)
}

/// Waits until the package is removed.
pub fn remove(script: &Path) -> Result<(), Kept> {
    remove_with("pkexec", script)
}

fn remove_with(pkexec: &str, script: &Path) -> Result<(), Kept> {
    let done = Command::new(pkexec)
        .arg(script)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| {
            Kept::Failed(match error.kind() {
                ErrorKind::NotFound => {
                    "It takes pkexec to ask for an administrator’s password. Install polkit first."
                        .into()
                }
                _ => format!("pkexec could not be started. {error}"),
            })
        })?;
    match done.status.code() {
        Some(0) => Ok(()),
        Some(126) => Err(Kept::Cancelled),
        // KDE also answers so when its question is closed.
        Some(127) => Err(Kept::Failed(
            "No administrator’s password was entered, or this desktop cannot ask for one.".into(),
        )),
        _ => {
            let said = String::from_utf8_lossy(&done.stderr);
            let said = said.trim();
            Err(Kept::Failed(if said.is_empty() {
                format!("The package manager stopped ({}).", done.status)
            } else {
                said.into()
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `sh` in the place of pkexec, which runs the script and answers as it does.
    fn after(script: &str) -> Result<(), Kept> {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("kinochest-remove-{}-{number}", std::process::id()));
        std::fs::write(&path, script).unwrap();
        let answer = remove_with("sh", &path);
        std::fs::remove_file(path).unwrap();
        answer
    }

    #[test]
    fn the_answer_of_the_package_manager_is_passed_on() {
        assert_eq!(after("exit 0"), Ok(()));
        assert_eq!(after("exit 126"), Err(Kept::Cancelled));
        assert!(matches!(after("exit 127"), Err(Kept::Failed(_))));
        assert_eq!(
            after("echo 'dpkg: error: the database is locked' >&2; exit 2"),
            Err(Kept::Failed("dpkg: error: the database is locked".into()))
        );
        let Err(Kept::Failed(silent)) = after("exit 1") else {
            panic!("the package is still there");
        };
        assert!(silent.contains("exit status: 1"), "{silent}");
        let missing = remove_with("/nowhere/pkexec", Path::new("/nowhere"));
        assert!(matches!(missing, Err(Kept::Failed(reason)) if reason.contains("polkit")));
    }
}
