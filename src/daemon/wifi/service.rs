//! What the rest of the application sees of the Wi-Fi transport: the trusted devices, the ones
//! found on the network, and connecting or pairing with them.
//!
//! Devices are named by keys, like the USB ones: `wifi:<fingerprint>` for a paired
//! device and `wifipair:<mDNS name>` for one that is waiting to be paired.

use super::bridge::{pair, PairedDevice, PairingFailure, WifiBridge};
use super::cable;
use super::discovery::{Discovery, Found};
use super::identity::{Fingerprint, Identity};
use super::link::Wire;
use super::trust::{TrustStore, TrustedDevice, CAP_POINTER};
use crate::daemon::auth::Token;
use crate::daemon::mux::DeviceHello;
use crate::daemon::sync::lock;
use crate::daemon::DaemonError;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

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

/// Asks the network which Nib apps are there, without waiting for the next time it is asked.
pub fn look_again() {
    if let Some(discovery) = discovery() {
        discovery.ask_again();
    }
}

fn seen() -> Vec<Found> {
    // This computer announces itself too when it is a display, and is not a device to stream to.
    let own = identity()
        .ok()
        .map(|identity| identity.fingerprint().to_hex());
    discovery()
        .map(Discovery::snapshot)
        .unwrap_or_default()
        .into_iter()
        .filter(|found| !own.as_deref().is_some_and(|own| found.claims(own)))
        .collect()
}

/// The devices on the network waiting to be paired that aren't one we already know. A known
/// device that opens its pairing window is the same device, so it keeps its single entry instead
/// of showing up a second time.
fn new_candidates<'a>(seen: &'a [Found], trusted_hex: &[String]) -> Vec<&'a Found> {
    seen.iter()
        .filter(|f| f.pairing && !trusted_hex.iter().any(|h| f.claims(h)))
        .collect()
}

/// What is known about whether a paired device that announces its pairing window still trusts
/// this computer. One is made per announcement, and dropped when the announcement ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Probe {
    /// The device is being asked.
    Pending,
    /// The device answered that it still trusts this computer.
    Trusted,
    /// It couldn't be asked (the device went away, say); try again later.
    Failed(Instant),
}

static PROBES: LazyLock<Mutex<HashMap<String, Probe>>> = LazyLock::new(Mutex::default);

const RETRY_AFTER: Duration = Duration::from_secs(30);

/// Which paired devices to ask whether they still trust this computer. A paired device that
/// opens its pairing window is either being used to add another computer, which changes
/// nothing here, or it forgot this computer while it was away. Only the device can say which,
/// so it is asked, once per announcement.
fn probes_to_start(
    seen: &[Found],
    trusted: &[Fingerprint],
    probes: &mut HashMap<String, Probe>,
    now: Instant,
) -> Vec<(Found, Fingerprint)> {
    // An announcement that ended, or that no longer asks for pairing, starts over next time.
    probes.retain(|name, _| seen.iter().any(|f| &f.fullname == name && f.pairing));
    let mut start = Vec::new();
    for found in seen.iter().filter(|f| f.pairing) {
        let Some(fingerprint) = trusted.iter().find(|t| found.claims(&t.to_hex())) else {
            continue;
        };
        let due = match probes.get(&found.fullname) {
            None => true,
            Some(Probe::Failed(at)) => now.duration_since(*at) >= RETRY_AFTER,
            Some(Probe::Pending | Probe::Trusted) => false,
        };
        if due {
            probes.insert(found.fullname.clone(), Probe::Pending);
            start.push((found.clone(), *fingerprint));
        }
    }
    start
}

/// Asks, in the background, the paired devices that need it. If one says it no longer trusts
/// this computer the entry is dropped here too, which turns its row into a new device to pair.
fn reconcile(seen: &[Found], trusted: &[Fingerprint]) {
    let due = probes_to_start(seen, trusted, &mut lock(&PROBES), Instant::now());
    let Ok(identity) = identity() else {
        return;
    };
    for (found, fingerprint) in due {
        let identity = identity.clone();
        std::thread::spawn(move || {
            let outcome = super::bridge::probe(found.addr, &identity, fingerprint);
            let mut probes = lock(&PROBES);
            match outcome {
                Ok(true) => {
                    probes.insert(found.fullname, Probe::Trusted);
                }
                Ok(false) => {
                    tracing::info!("A paired device no longer trusts this computer; forgetting it");
                    if let Err(e) = lock(&TRUST).remove(&fingerprint) {
                        tracing::error!("Couldn't forget the device: {e}");
                    }
                    probes.remove(&found.fullname);
                }
                Err(e) => {
                    tracing::info!("Couldn't ask a paired device if it still trusts us: {e}");
                    probes.insert(found.fullname, Probe::Failed(Instant::now()));
                }
            }
        });
    }
}

pub fn key_for(fingerprint: &Fingerprint) -> String {
    format!("{KEY_PREFIX}{}", fingerprint.to_hex())
}

fn fingerprint_of(key: &str) -> Option<Fingerprint> {
    Fingerprint::from_hex(key.strip_prefix(KEY_PREFIX)?)
}

/// The entries for paired devices that are on a USB cable with Nib open, each another way of
/// reaching a device that also has its Wi-Fi entry. Only paired devices are offered: pairing is
/// done over Wi-Fi.
pub fn cable_keys() -> Vec<String> {
    if let Ok(identity) = identity() {
        cable::watch(identity);
    }
    let trusted: Vec<Fingerprint> = lock(&TRUST)
        .devices()
        .iter()
        .map(|d| d.fingerprint)
        .collect();
    cable::present()
        .iter()
        .filter(|f| trusted.contains(f))
        .map(cable::key_for)
        .collect()
}

/// Every Wi-Fi entry to list: each paired device, whether or not it is on the network right
/// now, and each device on the network that is waiting to be paired.
pub fn keys() -> Vec<String> {
    let trusted: Vec<Fingerprint> = lock(&TRUST)
        .devices()
        .iter()
        .map(|d| d.fingerprint)
        .collect();
    let trusted_hex: Vec<String> = trusted.iter().map(|f| f.to_hex()).collect();
    let on_network = seen();
    reconcile(&on_network, &trusted);
    let mut keys: Vec<String> = trusted.iter().map(key_for).collect();
    keys.extend(
        new_candidates(&on_network, &trusted_hex)
            .into_iter()
            .map(|f| format!("{PAIR_PREFIX}{}", f.fullname)),
    );
    keys
}

/// Whether an entry is a new device waiting to be paired, as opposed to one this computer is
/// already paired with. A paired device that announces its pairing window stays a paired one
/// (see `reconcile`): it is only offered for pairing if it says it forgot this computer.
pub fn is_pairing(key: &str) -> bool {
    is_pair_key(key)
}

/// Display name of a Wi-Fi entry, and whether it can be used right now.
pub fn details(key: &str) -> (String, bool) {
    if let Some(fingerprint) = cable::fingerprint_of(key) {
        let name = lock(&TRUST)
            .get(&fingerprint)
            .map(|d| d.name.clone())
            .unwrap_or_else(|| "Apple device".to_string());
        return (name, cable::device_of(&fingerprint).is_some());
    }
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
    let name = lock(&TRUST)
        .get(&fingerprint)
        .map(|d| d.name.clone())
        .unwrap_or_else(|| "Android device".to_string());
    (name, address_of(&fingerprint).is_some())
}

/// Whether the entry is a computer that is a display, which it says on the network: so only while
/// it is there to say it.
pub fn is_computer(key: &str) -> bool {
    if let Some(fullname) = key.strip_prefix(PAIR_PREFIX) {
        return seen()
            .into_iter()
            .any(|f| f.fullname == fullname && f.computer);
    }
    let Some(fingerprint) = fingerprint_of(key) else {
        return false;
    };
    let hex = fingerprint.to_hex();
    seen().into_iter().any(|f| f.claims(&hex) && f.computer)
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
    if let Err(e) = lock(&TRUST).remove(&fingerprint) {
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
    token: Token,
) -> Result<(WifiBridge, DeviceHello), DaemonError> {
    let fingerprint = fingerprint_of(key)
        .ok_or_else(|| DaemonError::other("This isn't a paired Wi-Fi device"))?;
    if lock(&TRUST).get(&fingerprint).is_none() {
        return Err(DaemonError::other("This device is no longer paired"));
    }
    let addr = address_of(&fingerprint).ok_or_else(|| {
        DaemonError::other(
            "The device isn't on the network. Open the Nib app on it, on the same Wi-Fi",
        )
    })?;
    match WifiBridge::connect(addr, &*identity()?, fingerprint, ports, token) {
        // The device said it doesn't know this computer any more, so it was forgotten there.
        // Keeping the entry would only list a device that can't be used.
        Err(DaemonError::Unpaired) => {
            if let Err(e) = lock(&TRUST).remove(&fingerprint) {
                tracing::error!("Couldn't forget the device: {e}");
            }
            Err(DaemonError::Unpaired)
        }
        other => other,
    }
}

/// Connects to a paired device through the USB cable it is plugged in with.
pub fn connect_cable(
    key: &str,
    ports: HashMap<u16, u16>,
    token: Token,
) -> Result<(WifiBridge, DeviceHello), DaemonError> {
    let fingerprint = cable::fingerprint_of(key)
        .ok_or_else(|| DaemonError::other("This isn't a device on a cable"))?;
    if lock(&TRUST).get(&fingerprint).is_none() {
        return Err(DaemonError::other("This device is no longer paired"));
    }
    let id = cable::device_of(&fingerprint).ok_or_else(|| {
        DaemonError::other("The device isn't on the cable. Plug it in and open the Nib app on it")
    })?;
    let wire = crate::daemon::usbmuxd::connect(id, cable::DEVICE_PORT).map(Wire::Tunnel);
    WifiBridge::connect_over(wire, &*identity()?, fingerprint, ports, token)
}

/// Pairs with a device that is waiting to be paired. `confirm` gets the six digits and says
/// whether the user saw the same ones on the device. Pointer input is all a new device gets.
pub fn pair_with(
    key: &str,
    confirm: impl FnOnce(&str) -> bool,
) -> Result<PairedDevice, PairingFailure> {
    let fullname = key
        .strip_prefix(PAIR_PREFIX)
        .ok_or_else(|| DaemonError::other("This device isn't waiting to be paired"))?;
    let found = seen()
        .into_iter()
        .find(|f| f.fullname == fullname && f.pairing)
        .ok_or_else(|| DaemonError::other("The device is no longer waiting to be paired"))?;
    let paired = pair(found.addr, &*identity()?, &glib::host_name(), confirm)?;
    lock(&TRUST)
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
            computer: false,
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

    fn trusted() -> Vec<Fingerprint> {
        let mut bytes = [0u8; 32];
        bytes[..8].copy_from_slice(&[0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef]);
        vec![Fingerprint(bytes)]
    }

    #[test]
    fn a_paired_device_that_opens_its_window_is_asked_once() {
        let seen = [found(KNOWN, true)];
        let mut probes = HashMap::new();
        let now = Instant::now();
        let first = probes_to_start(&seen, &trusted(), &mut probes, now);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].1, trusted()[0]);
        // Not again while the answer is pending or known.
        assert!(probes_to_start(&seen, &trusted(), &mut probes, now).is_empty());
        probes.insert(seen[0].fullname.clone(), Probe::Trusted);
        assert!(probes_to_start(&seen, &trusted(), &mut probes, now).is_empty());
    }

    #[test]
    fn devices_that_are_not_pairing_or_not_paired_are_not_asked() {
        let mut probes = HashMap::new();
        let now = Instant::now();
        assert!(probes_to_start(&[found(KNOWN, false)], &trusted(), &mut probes, now).is_empty());
        assert!(probes_to_start(&[found(OTHER, true)], &trusted(), &mut probes, now).is_empty());
    }

    #[test]
    fn a_new_announcement_is_asked_again() {
        let seen = [found(KNOWN, true)];
        let mut probes = HashMap::new();
        let now = Instant::now();
        probes_to_start(&seen, &trusted(), &mut probes, now);
        probes.insert(seen[0].fullname.clone(), Probe::Trusted);
        // The window closes: the answer is forgotten.
        probes_to_start(&[found(KNOWN, false)], &trusted(), &mut probes, now);
        assert!(probes.is_empty());
        assert_eq!(
            probes_to_start(&seen, &trusted(), &mut probes, now).len(),
            1
        );
    }

    #[test]
    fn a_failed_question_is_retried_only_after_a_while() {
        let seen = [found(KNOWN, true)];
        let now = Instant::now();
        let mut probes = HashMap::from([(seen[0].fullname.clone(), Probe::Failed(now))]);
        assert!(probes_to_start(&seen, &trusted(), &mut probes, now).is_empty());
        let later = now + RETRY_AFTER;
        assert_eq!(
            probes_to_start(&seen, &trusted(), &mut probes, later).len(),
            1
        );
    }
}
