//! What the rest of the application sees of the Wi-Fi transport: the trusted devices, the ones
//! found on the network, and connecting or pairing with them.
//!
//! Devices are named by keys, like the USB and ADB ones: `wifi:<fingerprint>` for a paired
//! device and `wifipair:<mDNS name>` for one that is waiting to be paired.

use super::bridge::{pair, PairedDevice, PairingFailure, WifiBridge};
use super::discovery::{Discovery, Found};
use super::identity::{Fingerprint, Identity};
use super::trust::{TrustStore, TrustedDevice, CAP_POINTER};
use crate::daemon::mux::DeviceHello;
use crate::daemon::DaemonError;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

pub const KEY_PREFIX: &str = "wifi:";
pub const PAIR_PREFIX: &str = "wifipair:";

pub fn is_paired_key(key: &str) -> bool {
    key.starts_with(KEY_PREFIX)
}

pub fn is_pair_key(key: &str) -> bool {
    key.starts_with(PAIR_PREFIX)
}

fn dir() -> PathBuf {
    glib::user_data_dir().join("nib").join("wifi")
}

fn identity() -> Result<Arc<Identity>, DaemonError> {
    static IDENTITY: OnceLock<Arc<Identity>> = OnceLock::new();
    if let Some(identity) = IDENTITY.get() {
        return Ok(identity.clone());
    }
    let identity = Identity::load_or_create(&dir(), "Nib").map_err(|e| {
        DaemonError::other(format!("Couldn't set up this computer's identity: {e}"))
    })?;
    Ok(IDENTITY.get_or_init(|| Arc::new(identity)).clone())
}

static TRUST: LazyLock<Mutex<TrustStore>> = LazyLock::new(|| {
    let path = dir().join("trusted");
    Mutex::new(TrustStore::load(path.clone()).unwrap_or_else(|e| {
        tracing::error!("Couldn't read the paired devices: {e}");
        TrustStore::load(path.with_extension("none")).expect("an absent file is an empty store")
    }))
});

fn discovery() -> Option<&'static Discovery> {
    static DISCOVERY: OnceLock<Option<Discovery>> = OnceLock::new();
    DISCOVERY
        .get_or_init(|| match Discovery::start() {
            Ok(discovery) => Some(discovery),
            Err(e) => {
                tracing::warn!("Wi-Fi discovery is unavailable: {e}");
                None
            }
        })
        .as_ref()
}

fn seen() -> Vec<Found> {
    discovery().map(Discovery::snapshot).unwrap_or_default()
}

/// The devices on the network waiting to be paired that aren't one we already know. A known
/// device that opens its pairing window is the same device, so it keeps its single entry instead
/// of showing up a second time.
fn new_candidates<'a>(seen: &'a [Found], trusted_hex: &[String]) -> Vec<&'a Found> {
    seen.iter()
        .filter(|f| f.pairing && !trusted_hex.iter().any(|h| f.claims(h)))
        .collect()
}

/// Whether the device with this fingerprint is on the network waiting to be paired.
fn waiting_to_pair(seen: &[Found], fingerprint_hex: &str) -> bool {
    seen.iter().any(|f| f.pairing && f.claims(fingerprint_hex))
}

pub fn key_for(fingerprint: &Fingerprint) -> String {
    format!("{KEY_PREFIX}{}", fingerprint.to_hex())
}

fn fingerprint_of(key: &str) -> Option<Fingerprint> {
    Fingerprint::from_hex(key.strip_prefix(KEY_PREFIX)?)
}

/// Every Wi-Fi entry to list: each paired device, whether or not it is on the network right
/// now, and each device on the network that is waiting to be paired.
pub fn keys() -> Vec<String> {
    let trusted: Vec<Fingerprint> = TRUST
        .lock()
        .unwrap()
        .devices()
        .iter()
        .map(|d| d.fingerprint)
        .collect();
    let trusted_hex: Vec<String> = trusted.iter().map(|f| f.to_hex()).collect();
    let mut keys: Vec<String> = trusted.iter().map(key_for).collect();
    keys.extend(
        new_candidates(&seen(), &trusted_hex)
            .into_iter()
            .map(|f| format!("{PAIR_PREFIX}{}", f.fullname)),
    );
    keys
}

/// Whether an entry is waiting to be paired: a new device doing so, or a paired one that has
/// opened its pairing window again (typically because it forgot this computer).
pub fn is_pairing(key: &str) -> bool {
    match fingerprint_of(key) {
        Some(fingerprint) => waiting_to_pair(&seen(), &fingerprint.to_hex()),
        None => is_pair_key(key),
    }
}

/// Display name of a Wi-Fi entry, and whether it can be used right now.
pub fn details(key: &str) -> (String, bool) {
    if let Some(fullname) = key.strip_prefix(PAIR_PREFIX) {
        let name = seen()
            .into_iter()
            .find(|f| f.fullname == fullname)
            .and_then(|f| f.name)
            .unwrap_or_else(|| "Android device".to_string());
        return (name, true);
    }
    let Some(fingerprint) = fingerprint_of(key) else {
        return ("Android device".to_string(), false);
    };
    let name = TRUST
        .lock()
        .unwrap()
        .get(&fingerprint)
        .map(|d| d.name.clone())
        .unwrap_or_else(|| "Android device".to_string());
    (name, address_of(&fingerprint).is_some())
}

fn address_of(fingerprint: &Fingerprint) -> Option<std::net::SocketAddr> {
    let hex = fingerprint.to_hex();
    seen().into_iter().find(|f| f.claims(&hex)).map(|f| f.addr)
}

/// Forgets a paired device: it is refused from the next connection on. If it is on the network
/// right now it is told to forget this computer too; otherwise it keeps its entry until the
/// two next meet, and this computer simply never connects to it again.
pub fn forget(key: &str) {
    let Some(fingerprint) = fingerprint_of(key) else {
        return;
    };
    let reachable = address_of(&fingerprint);
    if let Err(e) = TRUST.lock().unwrap().remove(&fingerprint) {
        tracing::error!("Couldn't forget the device: {e}");
    }
    if let (Some(addr), Ok(identity)) = (reachable, identity()) {
        std::thread::spawn(move || {
            if let Err(e) = super::bridge::forget(addr, &identity, fingerprint) {
                tracing::info!("The device couldn't be told to forget this computer: {e}");
            }
        });
    }
}

/// Connects to a paired device found on the network.
pub fn connect(
    key: &str,
    ports: HashMap<u16, u16>,
) -> Result<(WifiBridge, DeviceHello), DaemonError> {
    let fingerprint = fingerprint_of(key)
        .ok_or_else(|| DaemonError::other("This isn't a paired Wi-Fi device"))?;
    if TRUST.lock().unwrap().get(&fingerprint).is_none() {
        return Err(DaemonError::other("This device is no longer paired"));
    }
    let addr = address_of(&fingerprint).ok_or_else(|| {
        DaemonError::other(
            "The device isn't on the network. Open the Nib app on it, on the same Wi-Fi",
        )
    })?;
    match WifiBridge::connect(addr, &*identity()?, fingerprint, ports) {
        // The device said it doesn't know this computer any more, so it was forgotten there.
        // Keeping the entry would only list a device that can't be used.
        Err(DaemonError::Unpaired) => {
            if let Err(e) = TRUST.lock().unwrap().remove(&fingerprint) {
                tracing::error!("Couldn't forget the device: {e}");
            }
            Err(DaemonError::Unpaired)
        }
        other => other,
    }
}

/// Pairs with a device that is waiting to be paired. `confirm` gets the six digits and says
/// whether the user saw the same ones on the device. Pointer input is all a new device gets.
pub fn pair_with(
    key: &str,
    confirm: impl FnOnce(&str) -> bool,
) -> Result<PairedDevice, PairingFailure> {
    let all = seen();
    let found = if let Some(fullname) = key.strip_prefix(PAIR_PREFIX) {
        all.iter().find(|f| f.fullname == fullname && f.pairing)
    } else {
        let hex = fingerprint_of(key).map(|f| f.to_hex());
        hex.and_then(|hex| all.iter().find(|f| f.pairing && f.claims(&hex)))
    }
    .ok_or_else(|| DaemonError::other("The device is no longer waiting to be paired"))?;
    let paired = pair(found.addr, &*identity()?, &glib::host_name(), confirm)?;
    TRUST
        .lock()
        .unwrap()
        .add(TrustedDevice {
            fingerprint: paired.fingerprint,
            capabilities: CAP_POINTER,
            name: paired.name.clone(),
        })
        .map_err(DaemonError::from)?;
    Ok(paired)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::SocketAddr;

    fn found(id: &str, pairing: bool) -> Found {
        Found {
            fullname: format!("Nib-{id}"),
            id: id.to_string(),
            pairing,
            name: None,
            addr: SocketAddr::from(([192, 168, 1, 2], 4000)),
        }
    }

    const KNOWN: &str = "0123456789abcdef";
    const OTHER: &str = "fedcba9876543210";

    fn known_hex() -> Vec<String> {
        vec![format!("{KNOWN}{}", "0".repeat(48))]
    }

    #[test]
    fn a_new_device_waiting_to_pair_is_offered() {
        let seen = [found(OTHER, true)];
        assert_eq!(new_candidates(&seen, &known_hex()).len(), 1);
    }

    #[test]
    fn a_known_device_that_opens_its_window_is_not_listed_twice() {
        let seen = [found(KNOWN, true), found(OTHER, true)];
        let candidates = new_candidates(&seen, &known_hex());
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].id, OTHER);
    }

    #[test]
    fn devices_not_waiting_to_pair_are_not_offered() {
        let seen = [found(OTHER, false)];
        assert!(new_candidates(&seen, &known_hex()).is_empty());
    }

    #[test]
    fn a_known_device_is_waiting_to_pair_only_while_it_says_so() {
        let hex = &known_hex()[0];
        assert!(waiting_to_pair(&[found(KNOWN, true)], hex));
        assert!(!waiting_to_pair(&[found(KNOWN, false)], hex));
        assert!(!waiting_to_pair(&[found(OTHER, true)], hex));
        assert!(!waiting_to_pair(&[], hex));
    }
}
