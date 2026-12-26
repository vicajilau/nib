use std::net::SocketAddr;

/// A Nib app seen on the network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The mDNS instance name; unique among what is on the network right now.
    pub fullname: String,
    /// The first 16 hex digits of the device's certificate fingerprint.
    pub id: String,
    /// Whether the device is waiting to be paired.
    pub pairing: bool,
    /// The name it gives itself, only announced while pairing.
    pub name: Option<String>,
    pub addr: SocketAddr,
}

impl Found {
    /// Whether this advertisement claims to be the device with this fingerprint. A claim only;
    /// the handshake is what proves it.
    pub fn claims(&self, fingerprint_hex: &str) -> bool {
        fingerprint_hex.starts_with(&self.id)
    }
}
