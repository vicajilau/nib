//! How far behind the link is: the data waiting for it, and what that makes the connections
//! feeding it and the video do about it.

use crate::daemon::sync::lock;
use std::sync::Arc;

mod backlog;
mod shared_congestion;
pub(super) use backlog::Backlog;
pub use shared_congestion::SharedCongestion;

/// Most bytes of data waiting for the link before the connections feeding it are made to wait.
/// Without a limit a link slower than the video (a busy Wi-Fi) lets the backlog, and with it the
/// delay, grow without end.
pub const MAX_QUEUED: usize = 512 * 1024;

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
