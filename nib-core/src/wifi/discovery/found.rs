use std::net::Ipv4Addr;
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
    /// Whether it is a computer that can be a display, not a phone or a tablet.
    pub computer: bool,
    pub addr: SocketAddr,
}

impl Found {
    /// Whether this advertisement claims to be the device with this fingerprint. A claim only;
    /// the handshake is what proves it.
    pub fn claims(&self, fingerprint_hex: &str) -> bool {
        fingerprint_hex.starts_with(&self.id)
    }
}

impl Found {
    /// Turns what an advertisement carries into a `Found`, or nothing if it is malformed.
    pub fn parse(
        fullname: &str,
        port: u16,
        addresses: &[Ipv4Addr],
        id: Option<&str>,
        pair: Option<&str>,
        name: Option<&str>,
    ) -> Option<Self> {
        let id = id?;
        if id.len() != 16 || !id.bytes().all(|b| b.is_ascii_hexdigit()) || port == 0 {
            return None;
        }
        // Prefer a routable address over a link-local one.
        let address = addresses
            .iter()
            .find(|a| !a.is_link_local() && !a.is_loopback() && !a.is_unspecified())
            .or_else(|| addresses.first())?;
        let name = name
            .map(|n| {
                n.chars()
                    .filter(|c| !c.is_control())
                    .take(64)
                    .collect::<String>()
                    .trim()
                    .to_string()
            })
            .filter(|n| !n.is_empty());
        Some(Found {
            fullname: fullname.to_string(),
            id: id.to_ascii_lowercase(),
            pairing: pair == Some("1"),
            name,
            computer: false,
            addr: SocketAddr::from((*address, port)),
        })
    }
}
