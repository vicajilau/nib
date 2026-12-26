use super::MAX_QUEUED;
use crate::daemon::sync::lock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};

/// How much is waiting to be written to the link, and a way to wait for it to shrink.
///
/// Only data is counted. Control frames (`Close`) are never held back: the thread reading the
/// link sends them, and if it waited on a full queue while the device waited on us, neither
/// would ever move again.
#[derive(Default)]
pub(crate) struct Backlog {
    pub(crate) queued: Mutex<usize>,
    pub(crate) drained: Condvar,
}

impl Backlog {
    pub(crate) fn add(&self, bytes: usize) {
        *lock(&self.queued) += bytes;
    }

    pub(crate) fn remove(&self, bytes: usize) {
        let mut queued = lock(&self.queued);
        *queued = queued.saturating_sub(bytes);
        self.drained.notify_all();
    }

    /// Waits until less than [`MAX_QUEUED`] is waiting, or `stop` is set.
    pub(crate) fn wait_for_room(&self, stop: &AtomicBool) {
        let mut queued = lock(&self.queued);
        while *queued >= MAX_QUEUED && !stop.load(Ordering::Relaxed) {
            queued = self
                .drained
                .wait_timeout(queued, std::time::Duration::from_millis(50))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
}
