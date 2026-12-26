use super::Congestion;
use crate::daemon::sync::lock;
use std::sync::Arc;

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
