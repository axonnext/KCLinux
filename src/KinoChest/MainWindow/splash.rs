//! The splash screen's timing.
use std::time::Duration;

/// How long the splash screen stays at startup before the main window opens in its place.
pub(super) const SPLASH_TIME: Duration = Duration::from_secs(3);
