//! What a Nib computer and a Nib device say to each other, and what carries it: the multiplexed
//! link, the TLS and pairing that secure it, finding peers on the network, and the messages of the
//! channels. Nothing here depends on the desktop, so both ends of a stream can be built on it.

pub mod auth;
pub mod camera_protocol;
pub mod clipboard;
pub mod mux;
pub mod sync;
#[cfg(any(test, feature = "test-support"))]
pub mod test_vectors;
pub mod wifi;
