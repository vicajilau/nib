//! How far behind the link is: the data waiting for it, and what that makes the connections
//! feeding it and the video do about it.

use crate::daemon::sync::lock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};

/// Most bytes of data waiting for the link before the connections feeding it are made to wait.
/// Without a limit a link slower than the video (a busy Wi-Fi) lets the backlog, and with it the
/// delay, grow without end.
pub const MAX_QUEUED: usize = 512 * 1024;

/// How much is waiting to be written to the link, and a way to wait for it to shrink.
///
/// Only data is counted. Control frames (`Close`) are never held back: the thread reading the
/// link sends them, and if it waited on a full queue while the device waited on us, neither
/// would ever move again.
#[derive(Default)]
pub(super) struct Backlog {
    pub(super) queued: Mutex<usize>,
    pub(super) drained: Condvar,
}

impl Backlog {
    pub(super) fn add(&self, bytes: usize) {
        *lock(&self.queued) += bytes;
    }

    pub(super) fn remove(&self, bytes: usize) {
        let mut queued = lock(&self.queued);
        *queued = queued.saturating_sub(bytes);
        self.drained.notify_all();
    }

    /// Waits until less than [`MAX_QUEUED`] is waiting, or `stop` is set.
    pub(super) fn wait_for_room(&self, stop: &AtomicBool) {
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

/// How much waiting for the link counts as the link being behind: the video should drop frames
/// from here, well before the limit makes the local ports stop being read.
const CONGESTED_AT: usize = MAX_QUEUED / 2;

/// Whether the link is behind, for whoever produces data that is worth nothing late.
#[derive(Clone)]
pub struct Congestion(Arc<Backlog>);

impl Congestion {
    pub(super) fn of(backlog: Arc<Backlog>) -> Self {
        Congestion(backlog)
    }

    pub fn is_congested(&self) -> bool {
        *lock(&self.0.queued) >= CONGESTED_AT
    }
}

/// The congestion of whichever link the stream has now. The video keeps running while the link
/// is replaced by a new one, so what it asks about the link has to follow the change. With no
/// link there is nothing waiting for it, so it is not behind.
#[derive(Clone, Default)]
pub struct SharedCongestion(Arc<std::sync::Mutex<Option<Congestion>>>);

impl SharedCongestion {
    /// Follows a new link, or none.
    pub fn follow(&self, link: Option<Congestion>) {
        *lock(&self.0) = link;
    }

    pub fn is_congested(&self) -> bool {
        lock(&self.0).as_ref().is_some_and(Congestion::is_congested)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shared_congestion_follows_the_link_it_is_given() {
        let behind = Arc::new(Backlog::default());
        behind.add(MAX_QUEUED);
        let shared = SharedCongestion::default();
        // No link, nothing waiting for it.
        assert!(!shared.is_congested());
        shared.follow(Some(Congestion(behind.clone())));
        assert!(shared.is_congested());
        // The next link starts clear, whatever the old one was holding.
        shared.follow(Some(Congestion(Arc::new(Backlog::default()))));
        assert!(!shared.is_congested());
        shared.follow(Some(Congestion(behind)));
        shared.follow(None);
        assert!(!shared.is_congested());
    }
}
