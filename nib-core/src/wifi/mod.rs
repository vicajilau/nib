//! The secure link over the network: a TLS 1.3 connection authenticated on both ends by pinned
//! certificate fingerprints, the pairing that makes a fingerprint trusted, and finding peers.

pub mod device;
pub mod discovery;
pub mod identity;
pub mod link;
pub mod pairing;
pub mod tls;
pub mod trust;
