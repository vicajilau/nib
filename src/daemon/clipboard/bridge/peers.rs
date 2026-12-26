use super::super::protocol::Clip;
use super::super::server::Outgoing;
use crate::daemon::sync::lock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

/// The devices that share the clipboard right now, so that what one of them copies reaches
/// the others too: the last copy anywhere is the clipboard everywhere.
pub(super) struct Peer {
    id: u64,
    outgoing: Outgoing,
    /// What that bridge moved last, which is told about what it is sent here too.
    last: Arc<Mutex<Option<Clip>>>,
}

pub(super) static PEERS: LazyLock<Mutex<Vec<Peer>>> = LazyLock::new(Mutex::default);
pub(super) static NEXT_PEER: AtomicU64 = AtomicU64::new(1);

pub(super) fn join(outgoing: Outgoing, last: Arc<Mutex<Option<Clip>>>) -> u64 {
    let id = NEXT_PEER.fetch_add(1, Ordering::SeqCst);
    lock(&PEERS).push(Peer { id, outgoing, last });
    id
}

pub(super) fn leave(id: u64) {
    lock(&PEERS).retain(|p| p.id != id);
}

/// Sends a copy that came from the device `from` to every other device.
pub(super) fn forward(from: u64, clip: &Clip) {
    for peer in lock(&PEERS).iter().filter(|p| p.id != from) {
        *lock(&peer.last) = Some(clip.clone());
        peer.outgoing.send(clip);
    }
}
