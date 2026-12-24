//! Wi-Fi transport: a TLS 1.3 connection to the Nib app on the device, authenticated on both
//! ends by pinned certificate fingerprints.

// Not wired into the daemon yet; the items are used by the tests and by the next steps.
#![allow(dead_code)]

pub mod bridge;
pub mod cable;
pub mod discovery;
pub mod identity;
pub mod link;
pub mod pairing;
pub mod service;
pub mod tls;
pub mod trust;
