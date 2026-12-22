//! Finding Nib apps on the local network (mDNS, service `_nib._tcp`).
//!
//! What a device advertises is unauthenticated: anyone on the network can announce anything.
//! It is used only to learn where to connect, never to decide whom to trust. Trust comes from
//! the certificate fingerprint checked in the TLS handshake.

use crate::daemon::sync::lock;
use mdns_sd::{ServiceDaemon, ServiceEvent};
use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::thread;

const SERVICE: &str = "_nib._tcp.local.";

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

/// Turns what an advertisement carries into a `Found`, or nothing if it is malformed.
pub fn parse_found(
    fullname: &str,
    port: u16,
    addresses: &[Ipv4Addr],
    id: Option<&str>,
    pair: Option<&str>,
    name: Option<&str>,
) -> Option<Found> {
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
        addr: SocketAddr::from((*address, port)),
    })
}

/// Keeps a list of the Nib apps on the network up to date in the background.
pub struct Discovery {
    found: Arc<Mutex<HashMap<String, Found>>>,
    daemon: ServiceDaemon,
}

impl Discovery {
    pub fn start() -> Result<Self, mdns_sd::Error> {
        let daemon = ServiceDaemon::new()?;
        let events = daemon.browse(SERVICE)?;
        let found: Arc<Mutex<HashMap<String, Found>>> = Arc::default();
        let table = found.clone();
        thread::Builder::new()
            .name("nib-mdns".into())
            .spawn(move || {
                while let Ok(event) = events.recv() {
                    match event {
                        ServiceEvent::ServiceResolved(service) => {
                            let addresses =
                                service.get_addresses_v4().into_iter().collect::<Vec<_>>();
                            let parsed = parse_found(
                                service.get_fullname(),
                                service.get_port(),
                                &addresses,
                                service.get_property_val_str("id"),
                                service.get_property_val_str("pair"),
                                service.get_property_val_str("name"),
                            );
                            let mut table = lock(&table);
                            match parsed {
                                Some(found) => {
                                    table.insert(found.fullname.clone(), found);
                                }
                                None => {
                                    table.remove(service.get_fullname());
                                }
                            }
                        }
                        ServiceEvent::ServiceRemoved(_, fullname) => {
                            lock(&table).remove(&fullname);
                        }
                        _ => {}
                    }
                }
            })
            .map_err(|e| mdns_sd::Error::Msg(e.to_string()))?;
        Ok(Self { found, daemon })
    }

    /// The apps on the network right now.
    pub fn snapshot(&self) -> Vec<Found> {
        let mut all: Vec<Found> = lock(&self.found).values().cloned().collect();
        all.sort_by(|a, b| a.fullname.cmp(&b.fullname));
        all
    }
}

impl Drop for Discovery {
    fn drop(&mut self) {
        let _ = self.daemon.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0123456789abcdef";

    fn parse(id: Option<&str>, pair: Option<&str>, name: Option<&str>) -> Option<Found> {
        parse_found(
            "Nib._nib._tcp.local.",
            4000,
            &[Ipv4Addr::new(169, 254, 1, 1), Ipv4Addr::new(192, 168, 1, 9)],
            id,
            pair,
            name,
        )
    }

    #[test]
    fn a_well_formed_advertisement_is_understood() {
        let found = parse(Some(ID), None, None).unwrap();
        assert_eq!(found.addr, "192.168.1.9:4000".parse().unwrap());
        assert!(!found.pairing);
        assert_eq!(found.name, None);
        assert!(found.claims("0123456789abcdef0000000000000000"));
        assert!(!found.claims("ffffffffffffffff0000000000000000"));
    }

    #[test]
    fn a_pairing_device_announces_its_name() {
        let found = parse(Some(ID), Some("1"), Some("Redmi Pad 2 Pro")).unwrap();
        assert!(found.pairing);
        assert_eq!(found.name.as_deref(), Some("Redmi Pad 2 Pro"));
    }

    #[test]
    fn malformed_advertisements_are_ignored() {
        assert!(parse(None, None, None).is_none());
        assert!(parse(Some("short"), None, None).is_none());
        assert!(parse(Some("zzzzzzzzzzzzzzzz"), None, None).is_none());
        let no_port = parse_found("x", 0, &[Ipv4Addr::LOCALHOST], Some(ID), None, None);
        assert!(no_port.is_none());
        let no_address = parse_found("x", 4000, &[], Some(ID), None, None);
        assert!(no_address.is_none());
    }

    #[test]
    fn an_announced_name_cannot_carry_control_characters_or_grow_unbounded() {
        let found = parse(Some(ID), Some("1"), Some("Pad\n\x1b[31m")).unwrap();
        assert_eq!(found.name.as_deref(), Some("Pad[31m"));
        let long = "x".repeat(500);
        let found = parse(Some(ID), Some("1"), Some(&long)).unwrap();
        assert_eq!(found.name.unwrap().len(), 64);
        assert_eq!(parse(Some(ID), Some("1"), Some("   ")).unwrap().name, None);
    }

    #[test]
    fn only_a_literal_one_means_pairing() {
        assert!(!parse(Some(ID), Some("true"), None).unwrap().pairing);
        assert!(!parse(Some(ID), Some("0"), None).unwrap().pairing);
    }

    #[test]
    fn the_id_is_matched_case_insensitively_as_stored() {
        let found = parse(Some("0123456789ABCDEF"), None, None).unwrap();
        assert_eq!(found.id, "0123456789abcdef");
    }
}
