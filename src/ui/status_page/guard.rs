//! The guard that stops one device from being started twice at once.

use super::*;

thread_local! {
    /// Devices whose stream is being started. Only touched from the GTK thread.
    static STARTING: RefCell<std::collections::HashSet<String>> = RefCell::default();
}

/// Marks a device as starting for as long as it lives.
pub(super) struct StartGuard(String);

impl StartGuard {
    /// `None` if that device is already starting.
    pub(super) fn new(serial: &str) -> Option<Self> {
        STARTING
            .with(|s| s.borrow_mut().insert(serial.to_string()))
            .then(|| Self(serial.to_string()))
    }
}

impl Drop for StartGuard {
    fn drop(&mut self) {
        STARTING.with(|s| s.borrow_mut().remove(&self.0));
    }
}
