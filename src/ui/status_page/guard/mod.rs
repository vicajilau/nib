//! The guard that stops one device from being started twice at once.

use super::*;

mod busy_button;
mod start_guard;
pub(super) use busy_button::BusyButton;
pub(super) use start_guard::StartGuard;

thread_local! {
    /// Devices whose stream is being started. Only touched from the GTK thread.
    static STARTING: RefCell<std::collections::HashSet<String>> = RefCell::default();
}

const BUSY: &str = "busy";
