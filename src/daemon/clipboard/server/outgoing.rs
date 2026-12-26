use super::Shared;
use crate::daemon::clipboard::protocol::{write_clip, Clip};
use crate::daemon::sync::lock;
use std::net::Shutdown;
use std::sync::Arc;

/// Sends copies to the app, from wherever the computer's clipboard is watched.
#[derive(Clone)]
pub struct Outgoing(pub(super) Arc<Shared>);

impl Outgoing {
    /// Sends `clip` to the app if it is connected. Whether it was is the answer; a failed
    /// write drops the connection, which the app opens again by itself.
    pub fn send(&self, clip: &Clip) -> bool {
        let mut client = lock(&self.0.client);
        let Some(stream) = client.as_mut() else {
            return false;
        };
        if write_clip(stream, clip).is_ok() {
            return true;
        }
        if let Some(stream) = client.take() {
            let _ = stream.shutdown(Shutdown::Both);
        }
        false
    }
}
