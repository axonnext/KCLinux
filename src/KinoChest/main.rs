// SPDX-License-Identifier: GPL-3.0-only
// The four source directories are also the four top-level Rust modules.
#[allow(non_snake_case)]
mod Controls;
#[allow(non_snake_case)]
mod Core;
#[allow(non_snake_case)]
mod MainWindow;
#[allow(non_snake_case)]
mod ViewModels;

use Core::{
    catalogue::{CATALOGUE_FOLDER, Catalogue},
    folders::app_folders,
    help, shell,
};
use MainWindow::{prompts::notice, without_graphics_card};
use slint::PlatformError;
use std::{io::ErrorKind, sync::Arc};

fn main() -> Result<(), PlatformError> {
    run().map_err(without_graphics_card)
}

/// KinoChest Help in the applications menu starts KinoChest with this. The guide opens in the browser,
/// and KinoChest closes again. A system can leave out the installed guide, which KinoChest then has a
/// copy of.
const GUIDE: &str = "--guide";

fn run() -> Result<(), PlatformError> {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|option| option == GUIDE)
    {
        return match help::home().and_then(|page| shell::open_file(&page)) {
            Ok(_) => Ok(()),
            Err(error) => notice(format!("Could not open the help file: {error}")),
        };
    }
    let folders = match app_folders() {
        Ok(folders) => folders,
        Err(error) => return notice(format!("Could not open KinoChest’s folders. {error}")),
    };
    // Hold the library writer lock until shutdown.
    let _writer_lock = match folders.lock_library() {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::WouldBlock => {
            return notice("KinoChest is already open. Its window may be on another workspace.");
        }
        Err(error) => {
            return notice(format!(
                "Could not lock the catalogue in {}. {error}",
                folders.data.display()
            ));
        }
    };
    let catalogue = match Catalogue::open(&folders.data.join(CATALOGUE_FOLDER)) {
        Ok(opened) => Arc::new(opened),
        Err(error) => return notice(error),
    };
    ViewModels::run(&folders, catalogue)
}
