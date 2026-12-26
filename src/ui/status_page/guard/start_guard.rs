use super::STARTING;

/// Marks a device as starting for as long as it lives.
pub(crate) struct StartGuard(String);

impl StartGuard {
    /// `None` if that device is already starting.
    pub(crate) fn new(serial: &str) -> Option<Self> {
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
