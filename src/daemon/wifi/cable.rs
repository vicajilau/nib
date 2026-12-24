//! iPhones and iPads on a USB cable, reached through `usbmuxd` (see `usbmuxd`).
//!
//! The app listens on a fixed port that only the cable reaches, and speaks the same protocol as
//! it does over Wi-Fi: the same TLS with both certificates pinned, and the same pairing, which
//! is done over Wi-Fi first. A device on a cable is therefore only listed once its certificate is
//! one that this computer trusts, as another way to reach a device it already knows, and is
//! named by that certificate's fingerprint with a different prefix: `iosusb:<fingerprint>`.

use super::bridge::identify;
use super::identity::{Fingerprint, Identity};
use super::link::Wire;
use crate::daemon::sync::lock;
use crate::daemon::usbmuxd;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, Once};
use std::time::Duration;

pub const KEY_PREFIX: &str = "iosusb:";

/// The port of the device the app listens on for the cable. Nothing on the network reaches it.
pub const DEVICE_PORT: u16 = 6100;

/// How often the cable is looked at.
const POLL: Duration = Duration::from_secs(2);

/// The devices on a cable where Nib answers, by the id `usbmuxd` gave them, with the certificate
/// each presented.
static ANSWERING: LazyLock<Mutex<HashMap<u32, Fingerprint>>> = LazyLock::new(Mutex::default);

pub fn is_key(key: &str) -> bool {
    key.starts_with(KEY_PREFIX)
}

pub fn key_for(fingerprint: &Fingerprint) -> String {
    format!("{KEY_PREFIX}{}", fingerprint.to_hex())
}

pub fn fingerprint_of(key: &str) -> Option<Fingerprint> {
    Fingerprint::from_hex(key.strip_prefix(KEY_PREFIX)?)
}

/// The fingerprints of the devices on a cable where Nib is open.
pub fn present() -> Vec<Fingerprint> {
    let mut found: Vec<Fingerprint> = lock(&ANSWERING).values().copied().collect();
    found.sort_by_key(|f| f.to_hex());
    found.dedup();
    found
}

/// The id `usbmuxd` gives the device with this certificate, if it is on a cable now.
pub fn device_of(fingerprint: &Fingerprint) -> Option<u32> {
    lock(&ANSWERING)
        .iter()
        .find(|(_, f)| *f == fingerprint)
        .map(|(id, _)| *id)
}

/// Starts looking at the cable, once, for as long as the application runs. The device list asks
/// for it every few seconds, and finding out who is there takes a handshake, so it is done here.
pub fn watch(identity: Arc<Identity>) {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        let spawned = std::thread::Builder::new()
            .name("nib-cable".into())
            .spawn(move || loop {
                refresh(&identity);
                std::thread::sleep(POLL);
            });
        if let Err(e) = spawned {
            tracing::warn!("Couldn't start looking at the USB cable: {e}");
        }
    });
}

/// Drops the devices that are no longer plugged in.
fn forget_unplugged(known: &mut HashMap<u32, Fingerprint>, plugged: &[u32]) {
    known.retain(|id, _| plugged.contains(id));
}

fn refresh(identity: &Identity) {
    let plugged = usbmuxd::devices().unwrap_or_default();
    let ids: Vec<u32> = plugged.iter().map(|d| d.id).collect();
    forget_unplugged(&mut lock(&ANSWERING), &ids);
    for device in plugged {
        let known = lock(&ANSWERING).contains_key(&device.id);
        match usbmuxd::connect(device.id, DEVICE_PORT) {
            // Nothing listens there: the app is not open, or this is not a device that has it.
            Err(_) => {
                lock(&ANSWERING).remove(&device.id);
            }
            Ok(tunnel) if known => drop(tunnel),
            Ok(tunnel) => match identify(Ok(Wire::Tunnel(tunnel)), identity) {
                Ok(fingerprint) => {
                    tracing::info!("Nib is open on a device on the USB cable");
                    lock(&ANSWERING).insert(device.id, fingerprint);
                }
                Err(e) => tracing::debug!("A device on the cable didn't identify itself: {e}"),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fingerprint(first: u8) -> Fingerprint {
        let mut bytes = [0u8; 32];
        bytes[0] = first;
        Fingerprint(bytes)
    }

    #[test]
    fn a_key_names_its_certificate_and_nothing_else_is_one() {
        let f = fingerprint(0xab);
        let key = key_for(&f);
        assert!(is_key(&key));
        assert_eq!(fingerprint_of(&key), Some(f));
        assert!(!is_key(&format!("wifi:{}", f.to_hex())));
        assert_eq!(fingerprint_of(&format!("wifi:{}", f.to_hex())), None);
    }

    #[test]
    fn a_device_that_was_unplugged_is_forgotten() {
        let mut known = HashMap::from([(1, fingerprint(1)), (2, fingerprint(2))]);
        forget_unplugged(&mut known, &[2, 3]);
        assert_eq!(known.keys().copied().collect::<Vec<_>>(), vec![2]);
    }
}
