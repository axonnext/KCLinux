//! What KinoChest has to say while its main window is not there: why it could not start, or what
//! was not finished when it closed.
use super::{bindings::NoticeWindow, name_application};
use slint::{ComponentHandle, PlatformError};

/// Shows the text in a window of its own until it is closed.
pub(crate) fn notice(text: impl Into<String>) -> Result<(), PlatformError> {
    let text = text.into();
    show(&text).inspect_err(|error| {
        eprintln!("{text}\nKinoChest could not show this in a window. {error}");
    })
}

fn show(text: &str) -> Result<(), PlatformError> {
    let window = NoticeWindow::new()?;
    name_application()?;
    window.set_message(text.into());
    let weak = window.as_weak();
    window.on_dismissed(move || {
        if let Some(window) = weak.upgrade() {
            let _ = window.hide();
        }
    });
    window.run()
}
