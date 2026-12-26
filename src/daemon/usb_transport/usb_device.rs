use super::read_sysfs;
use super::ACCESSORY_PRODUCTS;
use super::GOOGLE_VENDOR;
use super::SERIAL_PREFIX;
use std::path::{Path, PathBuf};

/// An Android device found on the USB bus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbDevice {
    /// Directory name under `/sys/bus/usb/devices`, e.g. `1-5`. It identifies the port the
    /// device is plugged into and stays the same when the device re-enumerates.
    pub port: String,
    pub vendor: u16,
    pub product: u16,
    pub serial: String,
    pub name: String,
}

impl UsbDevice {
    /// The identifier the rest of the app uses for this device.
    pub fn key(&self) -> String {
        let id = if self.serial.is_empty() {
            &self.port
        } else {
            &self.serial
        };
        format!("{SERIAL_PREFIX}{id}")
    }

    pub(crate) fn is_in_accessory_mode(&self) -> bool {
        self.vendor == GOOGLE_VENDOR && ACCESSORY_PRODUCTS.contains(&self.product)
    }

    pub(crate) fn node(&self) -> Option<PathBuf> {
        let dir = Path::new("/sys/bus/usb/devices").join(&self.port);
        let bus: u32 = read_sysfs(&dir.join("busnum"))?.parse().ok()?;
        let dev: u32 = read_sysfs(&dir.join("devnum"))?.parse().ok()?;
        Some(PathBuf::from(format!("/dev/bus/usb/{bus:03}/{dev:03}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_are_keyed_by_serial_or_else_port() {
        let mut device = UsbDevice {
            port: "1-5".into(),
            vendor: 0x2717,
            product: 0xff08,
            serial: "ABC123".into(),
            name: String::new(),
        };
        assert_eq!(device.key(), "usb:ABC123");
        device.serial.clear();
        assert_eq!(device.key(), "usb:1-5");
    }
}
