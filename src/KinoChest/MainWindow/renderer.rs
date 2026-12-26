//! Drawing where there is no working graphics card. The uninstaller compiles this file too.
use slint::PlatformError;
use std::{env, os::unix::process::CommandExt, process::Command};

/// Slint reads from this what it draws the windows with.
const RENDERER: &str = "SLINT_BACKEND";

/// Starts the program again to draw with the processor. Slint draws with the graphics card, and once
/// that has failed, as it does in some virtual machines, the same process cannot change over. Returns
/// the error if the program was already told what to draw with, or cannot be started.
pub(crate) fn without_graphics_card(error: PlatformError) -> PlatformError {
    if env::var_os(RENDERER).is_none()
        && let Ok(program) = env::current_exe()
    {
        // This only comes back when it did not work.
        let failed = Command::new(program)
            .args(env::args_os().skip(1))
            .env(RENDERER, "winit-software")
            .exec();
        eprintln!("KinoChest could not start again. {failed}");
    }
    error
}
