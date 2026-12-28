use super::SERVICE;
use crate::wifi::identity::Fingerprint;
use mdns_sd::{ServiceDaemon, ServiceInfo};
use std::collections::HashMap;

/// How a device announces itself on the local network, as the apps do: enough for a paired
/// computer to recognise it (the start of its fingerprint) and, only while its pairing window is
/// open, its name, so that the network does not learn the name otherwise.
pub struct Advertiser {
    daemon: ServiceDaemon,
    port: u16,
    id: String,
    instance: String,
    host: String,
    registered: Option<String>,
}

/// The property that says what kind of device announces itself, and its value for a computer.
pub const KIND: &str = "kind";
pub const COMPUTER: &str = "computer";

/// What the announcement says. The name is only given while pairing.
pub fn properties(id: &str, pairing_as: Option<&str>) -> HashMap<String, String> {
    // What kind of device it is, for the list of whoever finds it.
    let mut properties = HashMap::from([
        ("id".to_string(), id.to_string()),
        (KIND.to_string(), COMPUTER.to_string()),
    ]);
    if let Some(name) = pairing_as {
        properties.insert("pair".into(), "1".into());
        properties.insert("name".into(), name.to_string());
    }
    properties
}

/// The first 16 hex digits of the fingerprint: what is announced as the device's `id`.
pub fn id_of(fingerprint: &Fingerprint) -> String {
    fingerprint.to_hex()[..16].to_string()
}

impl Advertiser {
    /// Starts announcing a device that listens on `port`.
    pub fn start(port: u16, fingerprint: &Fingerprint) -> Result<Self, mdns_sd::Error> {
        let id = id_of(fingerprint);
        let mut advertiser = Self {
            daemon: ServiceDaemon::new()?,
            port,
            // Two computers on one network must not share an instance name.
            instance: format!("Nib-{}", &id[..8]),
            host: format!("nib-{id}.local."),
            id,
            registered: None,
        };
        advertiser.announce(None)?;
        Ok(advertiser)
    }

    /// Announces the device again: with its name while it is pairing (`Some`), without otherwise.
    pub fn announce(&mut self, pairing_as: Option<&str>) -> Result<(), mdns_sd::Error> {
        // The same name is registered again over the old one: unregistering first would tell
        // everyone the device is gone, and a missed announcement afterwards leaves it unseen.
        let info = ServiceInfo::new(
            SERVICE,
            &self.instance,
            &self.host,
            "",
            self.port,
            properties(&self.id, pairing_as),
        )?
        .enable_addr_auto();
        self.registered = Some(info.get_fullname().to_string());
        self.daemon.register(info)
    }
}

impl Drop for Advertiser {
    fn drop(&mut self) {
        if let Some(name) = self.registered.take() {
            let _ = self.daemon.unregister(&name);
        }
        let _ = self.daemon.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wifi::discovery::Found;
    use std::net::Ipv4Addr;

    #[test]
    fn the_name_is_only_announced_while_pairing() {
        let quiet = properties("0123456789abcdef", None);
        assert!(!quiet.contains_key("name") && !quiet.contains_key("pair"));
        assert_eq!(quiet["id"], "0123456789abcdef");
        let pairing = properties("0123456789abcdef", Some("My PC"));
        assert_eq!(pairing["pair"], "1");
        // A computer says so, whether it is pairing or not.
        assert_eq!(quiet[KIND], COMPUTER);
        assert_eq!(pairing[KIND], COMPUTER);
        assert_eq!(pairing["name"], "My PC");
    }

    #[test]
    fn what_is_announced_is_what_a_computer_understands() {
        let fingerprint = Fingerprint([0xab; 32]);
        let id = id_of(&fingerprint);
        assert_eq!(id.len(), 16);
        let props = properties(&id, Some("My PC"));
        let found = Found::parse(
            "Nib._nib._tcp.local.",
            4000,
            &[Ipv4Addr::new(192, 168, 1, 9)],
            props.get("id").map(String::as_str),
            props.get("pair").map(String::as_str),
            props.get("name").map(String::as_str),
        )
        .unwrap();
        assert!(found.pairing);
        assert_eq!(found.name.as_deref(), Some("My PC"));
        assert!(found.claims(&fingerprint.to_hex()));
    }

    /// Needs multicast on the network, so it is not run with the others: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn a_computer_that_announces_itself_is_found_by_one_that_looks() {
        use crate::wifi::discovery::Discovery;
        use std::time::{Duration, Instant};
        let fingerprint = Fingerprint([0x5a; 32]);
        let discovery = Discovery::start().unwrap();
        let mut advertiser = Advertiser::start(4242, &fingerprint).unwrap();
        let wait = |wanted: &dyn Fn(&Found) -> bool| {
            let until = Instant::now() + Duration::from_secs(10);
            while Instant::now() < until {
                if let Some(found) = discovery.snapshot().into_iter().find(|f| wanted(f)) {
                    return Some(found);
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            None
        };
        let found = wait(&|f| f.claims(&fingerprint.to_hex())).expect("it was found");
        assert_eq!(found.addr.port(), 4242);
        assert!(!found.pairing);
        advertiser.announce(Some("My PC")).unwrap();
        let found = wait(&|f| f.claims(&fingerprint.to_hex()) && f.pairing).expect("pairing seen");
        assert_eq!(found.name.as_deref(), Some("My PC"));
        advertiser.announce(None).unwrap();
        wait(&|f| f.claims(&fingerprint.to_hex()) && !f.pairing).expect("quiet again");
    }
}
