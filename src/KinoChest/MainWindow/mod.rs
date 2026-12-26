//! The native desktop shell owns the generated windows, the splash screen, the event loop and the
//! prompts shown outside the main window.
pub(crate) mod file_dialogs;
mod focus;
mod menu_bar;
#[cfg(test)]
pub(crate) mod offscreen;
pub(crate) mod prompts;
mod renderer;
mod splash;

pub(crate) mod bindings {
    slint::include_modules!();
}

use bindings::SplashWindow;
pub(crate) use focus::watch_focus;
#[cfg(test)]
pub(crate) use menu_bar::MenuKey;
pub(crate) use menu_bar::arrange_menu_bar;
pub(crate) use renderer::without_graphics_card;
use slint::{ComponentHandle, PlatformError};
use splash::SPLASH_TIME;
use std::{cell::RefCell, rc::Rc};

/// The name that the desktop knows KinoChest by. Its entry in the applications menu has the same
/// one, so that the windows get KinoChest's icon and stay together on the panel.
pub(crate) const APP_ID: &str = "io.github.axonnext.KinoChest";

/// Tells the desktop which application the windows belong to. The first one has to be made before
/// this and shown after it.
fn name_application() -> Result<(), PlatformError> {
    slint::set_xdg_app_id(APP_ID)
}

/// Shows the splash screen before anything else opens.
pub(crate) fn open_splash() -> Result<SplashWindow, PlatformError> {
    let splash = SplashWindow::new()?;
    name_application()?;
    splash.show()?;
    Ok(splash)
}

/// Asks for the size that the window prefers. On X11, Slint opens a window at its smallest size
/// instead where the display is scaled to anything but 100%.
fn open_at_its_size(ui: &bindings::MainWindow) {
    ui.window().set_size(slint::LogicalSize::new(
        ui.get_opening_width(),
        ui.get_opening_height(),
    ));
}

/// Runs the event loop until the last window is closed. The main window opens before the splash
/// screen closes, so one is always open, and `opened` is told once it is on screen. (Were the
/// main window not to open, the event loop would end with the splash screen, and the error is
/// returned, as `run` would return it.)
pub(crate) fn run_event_loop(
    ui: &bindings::MainWindow,
    splash: SplashWindow,
    opened: impl Fn(&bindings::MainWindow) + 'static,
) -> Result<(), PlatformError> {
    let show_failed: Rc<RefCell<Option<PlatformError>>> = Rc::default();
    {
        let weak = ui.as_weak();
        let splash = splash.clone_strong();
        let show_failed = show_failed.clone();
        slint::Timer::single_shot(SPLASH_TIME, move || {
            if let Some(ui) = weak.upgrade() {
                open_at_its_size(&ui);
                match ui.show() {
                    Ok(()) => opened(&ui),
                    Err(err) => *show_failed.borrow_mut() = Some(err),
                }
            }
            let _ = splash.hide();
        });
    }
    let result = slint::run_event_loop().and_then(|()| show_failed.take().map_or(Ok(()), Err));
    let _ = ui.hide();
    result
}
