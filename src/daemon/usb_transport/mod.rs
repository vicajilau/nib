//! Connects to an Android device over USB without ADB, using the Android Open Accessory (AOA)
//! protocol.
//!
//! The host asks the device to switch to accessory mode, claims the bulk endpoints it then
//! exposes and carries every TCP connection the companion app makes to its own loopback ports
//! across them. This is what `adb reverse` does, so the rest of the stream (video, input) works
//! the same either way and the device does not need USB debugging.
//!
//! The USB device is driven through usbfs directly, which keeps the transport free of extra
//! dependencies. The app side of the pipe is `LinkBridge.kt`.

use crate::daemon::sync::lock;
use std::fs::{self};
use std::path::Path;
use std::sync::Mutex;

mod usb_bridge;
mod usb_device;
pub use usb_bridge::UsbBridge;
pub use usb_device::UsbDevice;

mod accessory;
mod usbfs;
use accessory::{enter_accessory_mode, wait_for_normal_mode, Accessory};
use usbfs::reset;

/// Prefix of the key of a device reached over the USB cable.
pub const SERIAL_PREFIX: &str = "usb:";

const GOOGLE_VENDOR: u16 = 0x18d1;
/// Product ids a device shows while in accessory mode (with and without ADB alongside).
const ACCESSORY_PRODUCTS: [u16; 4] = [0x2d00, 0x2d01, 0x2d04, 0x2d05];

/// Vendors whose devices are probed for accessory support. A device in the middle of switching
/// to accessory mode shows up under Google's id regardless of its maker.
const ANDROID_VENDORS: [u16; 27] = [
    0x18d1, 0x04e8, 0x2717, 0x22b8, 0x12d1, 0x0bb4, 0x1004, 0x0fce, 0x2a70, 0x22d9, 0x2d95, 0x05c6,
    0x19d2, 0x0502, 0x0b05, 0x17ef, 0x1bbb, 0x1949, 0x054c, 0x0489, 0x413c, 0x1782, 0x2ae5, 0x2916,
    0x0e8d, 0x1ebf, 0x0471,
];

/// Largest transfer handed to usbfs in one go.
const CHUNK: usize = 16 * 1024;

fn read_sysfs(path: &Path) -> Option<String> {
    Some(fs::read_to_string(path).ok()?.trim().to_string())
}

/// Android devices currently on the bus.
pub fn list_devices() -> Vec<UsbDevice> {
    let Ok(entries) = fs::read_dir("/sys/bus/usb/devices") else {
        return Vec::new();
    };
    let mut devices = Vec::new();
    for entry in entries.flatten() {
        let dir = entry.path();
        let id = |file: &str| u16::from_str_radix(&read_sysfs(&dir.join(file))?, 16).ok();
        let (Some(vendor), Some(product)) = (id("idVendor"), id("idProduct")) else {
            continue;
        };
        if !ANDROID_VENDORS.contains(&vendor) {
            continue;
        }
        let name = ["product", "manufacturer"]
            .iter()
            .find_map(|f| read_sysfs(&dir.join(f)).filter(|s| !s.is_empty()))
            .unwrap_or_default();
        devices.push(UsbDevice {
            port: entry.file_name().to_string_lossy().into_owned(),
            vendor,
            product,
            serial: read_sysfs(&dir.join("serial")).unwrap_or_default(),
            name,
        });
    }
    devices
}

/// Keys of devices that are in the middle of switching to accessory mode. They drop off the bus
/// for a moment while they do, which must not look like unplugging them.
static SWITCHING: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Devices to keep listing although they aren't on the bus right now.
pub fn switching() -> Vec<String> {
    lock(&SWITCHING).clone()
}

/// Marks a device as switching for as long as it lives.
struct SwitchGuard(String);

impl SwitchGuard {
    fn new(key: String) -> Self {
        lock(&SWITCHING).push(key.clone());
        Self(key)
    }
}

impl Drop for SwitchGuard {
    fn drop(&mut self) {
        lock(&SWITCHING).retain(|k| *k != self.0);
    }
}

/// Looks a device up by the key `UsbDevice::key` gave it.
pub fn find_device(key: &str) -> Option<UsbDevice> {
    list_devices().into_iter().find(|d| d.key() == key)
}
