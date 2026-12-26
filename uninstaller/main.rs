// SPDX-License-Identifier: GPL-3.0-only
//! Uninstall KinoChest: a program of its own that removes everything related to KinoChest from the
//! computer. The package carries it and adds it to the applications menu beside KinoChest.
#[path = "../src/KinoChest/Core/folders.rs"]
mod folders;
mod package;
mod removal;
#[path = "../src/KinoChest/MainWindow/renderer.rs"]
mod renderer;
#[path = "../src/KinoChest/Core/video_files.rs"]
mod video_files;

mod window {
    include!(concat!(env!("OUT_DIR"), "/uninstaller.rs"));
}

use package::Kept;
use removal::Removal;
use slint::{
    CloseRequestResponse, ComponentHandle, LogicalSize, ModelRc, PlatformError, SharedString,
    VecModel,
};
use std::{path::PathBuf, thread};
use window::{Step, UninstallWindow};

/// Its entry in the applications menu has the same name.
const APP_ID: &str = "io.github.axonnext.KinoChest.Uninstall";

fn main() -> Result<(), PlatformError> {
    run().map_err(renderer::without_graphics_card)
}

fn run() -> Result<(), PlatformError> {
    let window = UninstallWindow::new()?;
    slint::set_xdg_app_id(APP_ID)?;
    let script = package::script();
    window.set_packaged(script.is_some());
    show_items(&window, find());

    let weak = window.as_weak();
    window.on_uninstall(move || {
        if let Some(window) = weak.upgrade() {
            uninstall(&window, script.clone());
        }
    });
    let weak = window.as_weak();
    window.on_leave(move || {
        if let Some(window) = weak.upgrade() {
            let _ = window.hide();
        }
    });
    grow_with_content(&window);
    let weak = window.as_weak();
    window.window().on_close_requested(move || {
        let busy = weak
            .upgrade()
            .is_some_and(|window| window.get_step() == Step::Remove);
        if busy {
            CloseRequestResponse::KeepWindowShown
        } else {
            CloseRequestResponse::HideWindow
        }
    });
    window.run()
}

/// Makes the window as high as its content when it asks for that.
fn grow_with_content(window: &UninstallWindow) {
    let weak = window.as_weak();
    window.on_ask_for_height(move || {
        if let Some(content) = weak.upgrade() {
            let window = content.window();
            let width = window.size().to_logical(window.scale_factor()).width;
            window.set_size(LogicalSize::new(width, content.get_content_height().ceil()));
        }
    });
}

fn find() -> Result<Removal, String> {
    let folders = folders::app_folders().map_err(|error| error.to_string())?;
    // Menu editors and desktops keep copies of an entry that the user changed, put on the desktop
    // or had started with the session.
    let mut entries_in = vec![
        folders.data.with_file_name("applications"),
        folders.config.with_file_name("autostart"),
    ];
    entries_in.extend(folders::user_folder("DESKTOP"));
    Removal::find(&folders, &entries_in)
}

/// Shows what there is to delete, or why nothing can be deleted yet.
fn show_items(window: &UninstallWindow, found: Result<Removal, String>) -> Option<Removal> {
    match found {
        Ok(removal) => {
            let items: Vec<SharedString> = removal
                .items()
                .iter()
                .map(|item: &PathBuf| item.display().to_string().into())
                .collect();
            window.set_items(ModelRc::new(VecModel::from(items)));
            window.set_problem("".into());
            window.set_blocked(false);
            Some(removal)
        }
        Err(problem) => {
            window.set_problem(problem.into());
            window.set_blocked(true);
            None
        }
    }
}

fn uninstall(window: &UninstallWindow, script: Option<PathBuf>) {
    let was_blocked = window.get_blocked();
    let Some(removal) = show_items(window, find()) else {
        return;
    };
    // The button only said to look again.
    if was_blocked {
        return;
    }
    window.set_step(Step::Remove);
    let weak = window.as_weak();
    thread::spawn(move || {
        // The package first: when it stays, everything stays.
        let removed = script.map_or(Ok(()), |script| package::remove(&script));
        let outcome = removed.map(|()| removal.delete());
        let _ = weak.upgrade_in_event_loop(move |window| show_outcome(&window, outcome));
    });
}

fn show_outcome(window: &UninstallWindow, outcome: Result<Result<(), String>, Kept>) {
    let left = match outcome {
        Err(kept) => {
            window.set_problem(
                match kept {
                    Kept::Cancelled => "KinoChest was not removed.".into(),
                    Kept::Failed(reason) => format!("KinoChest was not removed. {reason}"),
                }
                .into(),
            );
            window.set_step(Step::Ask);
            return;
        }
        Ok(deleted) => deleted.err(),
    };
    let (title, text) = match left {
        None if window.get_packaged() => (
            "KinoChest is uninstalled",
            "Everything related to KinoChest has been removed from your computer. Your movie and television files were not touched."
                .to_owned(),
        ),
        None => (
            "KinoChest’s files are removed",
            "Delete KinoChest’s program yourself. Your movie and television files were not touched."
                .to_owned(),
        ),
        Some(left) => (
            "KinoChest is only partly removed",
            format!("These could not be deleted. Delete them yourself.\n{left}"),
        ),
    };
    window.set_result_title(title.into());
    window.set_result(text.into());
    window.set_step(Step::Done);
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::{
        PhysicalSize, Rgb8Pixel,
        platform::{
            Platform, WindowAdapter, set_platform,
            software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
            update_timers_and_animations,
        },
    };
    use std::{
        rc::Rc,
        time::{Duration, Instant},
    };

    /// A desktop that never changes the size of a window by itself.
    struct Offscreen(Rc<MinimalSoftwareWindow>);

    impl Platform for Offscreen {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
            Ok(self.0.clone())
        }
    }

    #[test]
    fn a_message_never_pushes_the_buttons_out_of_the_window() {
        let offscreen = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        set_platform(Box::new(Offscreen(offscreen.clone()))).unwrap();
        let window = UninstallWindow::new().unwrap();
        grow_with_content(&window);
        window.show().unwrap();
        // The height for a width of nothing means nothing.
        assert_eq!(window.get_content_height(), 0.);

        // Draws the window, which lays it out, and waits for it to ask.
        let settled = || {
            let start = Instant::now();
            loop {
                offscreen.draw_if_needed(|renderer| {
                    let size = window.window().size();
                    let mut picture =
                        vec![Rgb8Pixel::default(); (size.width * size.height) as usize];
                    renderer.render(&mut picture, size.width as usize);
                });
                update_timers_and_animations();
                if start.elapsed() > Duration::from_millis(500) {
                    break window.window().size();
                }
                thread::sleep(Duration::from_millis(10));
            }
        };
        let needed = || window.get_content_height().ceil() as u32;
        window.window().set_size(PhysicalSize::new(560, 100));
        let before = settled();
        assert_eq!(before, PhysicalSize::new(560, needed()));

        window.set_problem("It is still there, for a reason that takes two lines to explain to whoever wanted to remove it from this computer.".into());
        let after = settled();
        assert!(after.height > before.height, "{before:?} {after:?}");
        assert_eq!(after, PhysicalSize::new(560, needed()));

        // The window becomes the active one, and the desktop gives it the height that it had.
        window.window().set_size(before);
        assert_eq!(settled(), after);

        // Without the message there is room to spare, and the window stays as it is.
        window.set_problem("".into());
        assert_eq!(settled(), after);
    }
}
