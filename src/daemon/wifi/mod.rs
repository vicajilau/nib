//! Wi-Fi transport: a TLS 1.3 connection to the Nib app on the device, authenticated on both
//! ends by pinned certificate fingerprints.

pub mod bridge;
pub mod cable;
pub mod service;

pub use nib_core::wifi::{discovery, identity, link, pairing, tls, trust};
