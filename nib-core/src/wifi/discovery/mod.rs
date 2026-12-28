//! Finding Nib apps on the local network, and announcing this one (mDNS, service `_nib._tcp`).
//!
//! What a device advertises is unauthenticated: anyone on the network can announce anything.
//! It is used only to learn where to connect, never to decide whom to trust. Trust comes from
//! the certificate fingerprint checked in the TLS handshake.

use crate::sync::lock;
use mdns_sd::RecvTimeoutError;
use mdns_sd::{ServiceDaemon, ServiceEvent};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

mod advertiser;
mod found;
pub use advertiser::{id_of, properties, Advertiser};
pub use found::Found;

const SERVICE: &str = "_nib._tcp.local.";

/// How often the network is asked again. Multicast over Wi-Fi is lossy: an announcement that is
/// missed is not repeated for a long time, so a device that is there could stay unseen.
const ASK_AGAIN: Duration = Duration::from_secs(20);

/// Keeps a list of the Nib apps on the network up to date in the background.
pub struct Discovery {
    found: Arc<Mutex<HashMap<String, Found>>>,
    daemon: ServiceDaemon,
    again: Arc<AtomicBool>,
}

impl Discovery {
    pub fn start() -> Result<Self, mdns_sd::Error> {
        let daemon = ServiceDaemon::new()?;
        let mut events = daemon.browse(SERVICE)?;
        let asker = daemon.clone();
        let found: Arc<Mutex<HashMap<String, Found>>> = Arc::default();
        let table = found.clone();
        let again: Arc<AtomicBool> = Arc::default();
        let wanted = again.clone();
        thread::Builder::new()
            .name("nib-mdns".into())
            .spawn(move || {
                let mut asked = Instant::now();
                loop {
                    let event = match events.recv_timeout(Duration::from_secs(1)) {
                        Ok(event) => event,
                        Err(RecvTimeoutError::Timeout) => {
                            if !wanted.swap(false, Ordering::Relaxed) && asked.elapsed() < ASK_AGAIN
                            {
                                continue;
                            }
                            asked = Instant::now();
                            // Browse again: the query makes everyone on the network answer.
                            let _ = asker.stop_browse(SERVICE);
                            match asker.browse(SERVICE) {
                                Ok(again) => events = again,
                                Err(_) => break,
                            }
                            continue;
                        }
                        Err(RecvTimeoutError::Disconnected) => break,
                    };
                    match event {
                        ServiceEvent::ServiceResolved(service) => {
                            let addresses =
                                service.get_addresses_v4().into_iter().collect::<Vec<_>>();
                            let kind = service.get_property_val_str(advertiser::KIND);
                            let parsed = Found::parse(
                                service.get_fullname(),
                                service.get_port(),
                                &addresses,
                                service.get_property_val_str("id"),
                                service.get_property_val_str("pair"),
                                service.get_property_val_str("name"),
                            )
                            .map(|found| Found {
                                computer: kind == Some(advertiser::COMPUTER),
                                ..found
                            });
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
        Ok(Self {
            found,
            daemon,
            again,
        })
    }

    /// Asks the network now instead of waiting for the next time, within a second.
    pub fn ask_again(&self) {
        self.again.store(true, Ordering::Relaxed);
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
    use std::net::Ipv4Addr;

    const ID: &str = "0123456789abcdef";

    fn parse(id: Option<&str>, pair: Option<&str>, name: Option<&str>) -> Option<Found> {
        Found::parse(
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
        let no_port = Found::parse("x", 0, &[Ipv4Addr::LOCALHOST], Some(ID), None, None);
        assert!(no_port.is_none());
        let no_address = Found::parse("x", 4000, &[], Some(ID), None, None);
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

    mod from_anywhere {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            /// What another machine advertises is read or refused, and a device is only ever
            /// taken with a well formed id, a port and an address.
            #[test]
            fn an_advertisement_is_read_or_refused(
                fullname in ".{0,40}",
                port in any::<u16>(),
                addresses in proptest::collection::vec(any::<[u8; 4]>(), 0..4),
                id in proptest::option::of(".{0,24}"),
                pair in proptest::option::of(".{0,4}"),
                name in proptest::option::of(".{0,200}"),
            ) {
                let addresses: Vec<Ipv4Addr> = addresses.into_iter().map(Ipv4Addr::from).collect();
                if let Some(found) = Found::parse(
                    &fullname, port, &addresses, id.as_deref(), pair.as_deref(), name.as_deref(),
                ) {
                    prop_assert_eq!(found.id.len(), 16);
                    prop_assert!(port != 0);
                    prop_assert!(!addresses.is_empty());
                    if let Some(name) = found.name {
                        prop_assert!(name.chars().count() <= 64);
                        prop_assert!(!name.chars().any(char::is_control));
                    }
                }
            }
        }
    }
}
