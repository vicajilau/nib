//! The devices that can be streamed to: which there are, what they are called, how each is
//! reached and which entries are the same physical device.

use super::wifi::service as wifi_service;
use super::{grouping, usb_transport, wifi};

/// Every device that can be streamed to: Android devices on the USB bus, those being switched
/// to accessory mode, and the Wi-Fi ones, paired or waiting to be.
pub fn list_devices() -> Vec<String> {
    let mut devices: Vec<String> = usb_transport::list_devices()
        .iter()
        .map(|device| device.key())
        .collect();
    for key in usb_transport::switching() {
        if !devices.contains(&key) {
            devices.push(key);
        }
    }
    devices.extend(wifi_service::keys());
    devices.extend(wifi_service::cable_keys());
    devices
}

/// `list_devices`, with the entries of one physical device put together: the cable and Nib's
/// Wi-Fi for the same tablet are one group, the way to reach it by default first.
pub fn list_device_groups() -> Vec<grouping::Group> {
    grouping::group(&list_devices(), |key| {
        grouping::id_of(key, crate::settings::load_device_id)
    })
}

/// How a device from `list_devices` is reached, for showing the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    /// Android Open Accessory over the USB cable; needs no USB debugging.
    Usb,
    /// Nib's own encrypted connection over the network.
    Wifi,
}

impl Connection {
    pub fn of(serial: &str) -> Self {
        if serial.starts_with(usb_transport::SERIAL_PREFIX) || wifi::cable::is_key(serial) {
            Connection::Usb
        } else {
            Connection::Wifi
        }
    }

    /// i18n key of the short label.
    pub fn label_key(self) -> &'static str {
        match self {
            Connection::Usb => "conn_usb",
            Connection::Wifi => "conn_wifi",
        }
    }

    /// i18n key of the tooltip explaining the label.
    pub fn tip_key(self) -> &'static str {
        match self {
            Connection::Usb => "conn_usb_tip",
            Connection::Wifi => "conn_wifi_tip",
        }
    }

    pub fn icon_name(self) -> &'static str {
        match self {
            Connection::Usb => "media-removable-symbolic",
            Connection::Wifi => "network-wireless-symbolic",
        }
    }
}

/// Whether a Wi-Fi device can be reached right now, which changes as it joins and leaves the
/// network. Devices reached any other way are always available while listed.
pub fn is_available(serial: &str) -> bool {
    !wifi_service::is_paired_key(serial) || wifi_service::details(serial).1
}

/// Whether the entry is a computer that is used as a display, not a phone or a tablet.
pub fn is_computer(serial: &str) -> bool {
    wifi_service::is_computer(serial)
}

/// Whether a listed entry is waiting to be paired rather than ready to stream to: a new device,
/// or a paired one that opened its pairing window again.
pub fn is_pairing_candidate(serial: &str) -> bool {
    wifi_service::is_pairing(serial)
}

/// Whether the entry is a Wi-Fi device this computer is paired with.
pub fn is_paired_wifi(serial: &str) -> bool {
    wifi_service::is_paired_key(serial)
}

/// Pairs with a device that is waiting to be, asking `confirm` whether the six digits it gets
/// match the ones shown on the device. Blocks until the user answered.
pub fn pair_device(
    key: &str,
    confirm: impl FnOnce(&str) -> bool,
) -> Result<(), wifi::bridge::PairingFailure> {
    wifi_service::pair_with(key, confirm).map(|_| ())
}

/// Forgets a paired Wi-Fi device.
pub fn forget_device(key: &str) {
    wifi_service::forget(key);
}

/// Display name and whether it is a tablet, for a device from `list_devices`.
pub fn device_details(serial: &str) -> (String, bool) {
    if wifi_service::is_paired_key(serial)
        || wifi_service::is_pair_key(serial)
        || wifi::cable::is_key(serial)
    {
        return (wifi_service::details(serial).0, true);
    }
    if serial.starts_with(usb_transport::SERIAL_PREFIX) {
        let name = usb_transport::find_device(serial)
            .map(|d| d.name)
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "Android device".to_string());
        let lower = name.to_lowercase();
        return (name, !lower.contains("phone") && !lower.contains("pixel"));
    }
    ("Android device".to_string(), true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serial_prefix_picks_the_connection() {
        assert_eq!(Connection::of("usb:c10dd0800e5c"), Connection::Usb);
        assert_eq!(
            Connection::of(&format!("wifi:{}", "a".repeat(64))),
            Connection::Wifi
        );
        assert_eq!(
            Connection::of("wifipair:Nib._nib._tcp.local."),
            Connection::Wifi
        );
        assert_eq!(
            Connection::of(&format!("iosusb:{}", "a".repeat(64))),
            Connection::Usb
        );
    }
}
