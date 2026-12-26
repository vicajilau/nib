//! Devices this machine has paired with, and what each one may do.
//!
//! The file is one device per line: `fingerprint<TAB>capabilities<TAB>name`. The capabilities are
//! a number so that the format can say more later without changing; pairing writes
//! [`CAP_POINTER`] and nothing reads it back. Every paired device can send pointer and keyboard
//! input; what lets typing through is the permission the user gives GNOME's portal.

use super::identity::{write_private, Fingerprint};
use std::fs;
use std::io;
use std::path::PathBuf;

/// What pairing records for a device: pointer and touch input.
pub const CAP_POINTER: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustedDevice {
    pub fingerprint: Fingerprint,
    pub capabilities: u32,
    pub name: String,
}

pub struct TrustStore {
    path: PathBuf,
    devices: Vec<TrustedDevice>,
}

impl TrustStore {
    /// Reads the store at `path`; a missing file is an empty store. Lines that don't parse are
    /// dropped rather than trusted.
    pub fn load(path: PathBuf) -> io::Result<Self> {
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e),
        };
        let devices = text.lines().filter_map(parse_line).collect();
        Ok(TrustStore { path, devices })
    }

    pub fn devices(&self) -> &[TrustedDevice] {
        &self.devices
    }

    pub fn get(&self, fingerprint: &Fingerprint) -> Option<&TrustedDevice> {
        self.devices.iter().find(|d| d.fingerprint == *fingerprint)
    }

    /// Trusts a device that just passed pairing. A device paired again keeps its place and gets
    /// the new details.
    pub fn add(&mut self, device: TrustedDevice) -> io::Result<()> {
        match self
            .devices
            .iter_mut()
            .find(|d| d.fingerprint == device.fingerprint)
        {
            Some(existing) => *existing = device,
            None => self.devices.push(device),
        }
        self.save()
    }

    /// Forgets a device. It is refused from the next connection on. Returns whether it was known.
    pub fn remove(&mut self, fingerprint: &Fingerprint) -> io::Result<bool> {
        let before = self.devices.len();
        self.devices.retain(|d| d.fingerprint != *fingerprint);
        let removed = self.devices.len() != before;
        if removed {
            self.save()?;
        }
        Ok(removed)
    }

    fn save(&self) -> io::Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let text: String = self
            .devices
            .iter()
            .map(|d| {
                format!(
                    "{}\t{}\t{}\n",
                    d.fingerprint.to_hex(),
                    d.capabilities,
                    clean_name(&d.name)
                )
            })
            .collect();
        write_private(&self.path, text.as_bytes())
    }
}

/// A name never carries the characters that structure the file.
fn clean_name(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .chars()
        .take(64)
        .collect()
}

fn parse_line(line: &str) -> Option<TrustedDevice> {
    let mut parts = line.splitn(3, '\t');
    let fingerprint = Fingerprint::from_hex(parts.next()?)?;
    let capabilities = parts.next()?.parse().ok()?;
    let name = parts.next()?.to_string();
    Some(TrustedDevice {
        fingerprint,
        capabilities,
        name,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(name: &str) -> TrustStore {
        let path = std::env::temp_dir().join(format!("nib-trust-{name}-{}", std::process::id()));
        let _ = fs::remove_file(&path);
        TrustStore::load(path).unwrap()
    }

    fn device(byte: u8) -> TrustedDevice {
        TrustedDevice {
            fingerprint: Fingerprint([byte; 32]),
            capabilities: CAP_POINTER,
            name: format!("tablet {byte}"),
        }
    }

    #[test]
    fn devices_survive_a_reload() {
        let mut s = store("reload");
        s.add(device(1)).unwrap();
        s.add(device(2)).unwrap();
        let again = TrustStore::load(s.path.clone()).unwrap();
        assert_eq!(again.devices(), s.devices());
        fs::remove_file(&s.path).unwrap();
    }

    #[test]
    fn a_forgotten_device_is_gone_for_good() {
        let mut s = store("forget");
        s.add(device(1)).unwrap();
        assert!(s.remove(&Fingerprint([1; 32])).unwrap());
        assert!(!s.remove(&Fingerprint([1; 32])).unwrap());
        let again = TrustStore::load(s.path.clone()).unwrap();
        assert!(again.get(&Fingerprint([1; 32])).is_none());
        fs::remove_file(&s.path).unwrap();
    }

    #[test]
    fn pairing_again_replaces_instead_of_duplicating() {
        let mut s = store("again");
        s.add(device(1)).unwrap();
        let mut renamed = device(1);
        renamed.name = "renamed".to_string();
        s.add(renamed).unwrap();
        assert_eq!(s.devices().len(), 1);
        assert_eq!(s.devices()[0].name, "renamed");
        fs::remove_file(&s.path).unwrap();
    }

    #[test]
    fn a_name_cannot_forge_another_entry() {
        let mut s = store("name");
        let mut d = device(1);
        d.name = format!("x\n{}\t3\tevil", Fingerprint([9; 32]).to_hex());
        s.add(d).unwrap();
        let again = TrustStore::load(s.path.clone()).unwrap();
        assert_eq!(again.devices().len(), 1);
        assert!(again.get(&Fingerprint([9; 32])).is_none());
        fs::remove_file(&s.path).unwrap();
    }

    #[test]
    fn damaged_lines_are_never_trusted() {
        let path = std::env::temp_dir().join(format!("nib-trust-bad-{}", std::process::id()));
        fs::write(
            &path,
            format!("garbage\n{}\tnotanumber\tx\n", "a".repeat(64)),
        )
        .unwrap();
        assert!(TrustStore::load(path.clone()).unwrap().devices().is_empty());
        fs::remove_file(&path).unwrap();
    }
}
