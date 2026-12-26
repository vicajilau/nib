//! What carries a stream to a device: the USB accessory pipe, or the secure connection to a
//! paired one over Wi-Fi or through its cable, and what it takes to open it again.

use super::auth::Token;
use super::usb_transport::{self, UsbBridge};
use super::wifi::bridge::WifiBridge;
use super::wifi::{self, service as wifi_service};
use super::{mux, DaemonError};
use std::collections::HashMap;

/// What carries the stream to a device that isn't reached through ADB.
pub(super) enum Link {
    /// The USB accessory pipe to a device on a cable.
    Usb(UsbBridge),
    /// The secure connection to a paired device, over Wi-Fi or through its cable.
    Wifi(WifiBridge),
}

impl Link {
    pub(super) fn is_alive(&self) -> bool {
        match self {
            Link::Usb(bridge) => bridge.is_alive(),
            Link::Wifi(bridge) => bridge.is_alive(),
        }
    }

    pub(super) fn congestion(&self) -> mux::Congestion {
        match self {
            Link::Usb(bridge) => bridge.congestion(),
            Link::Wifi(bridge) => bridge.congestion(),
        }
    }

    pub(super) fn stop(&mut self) {
        match self {
            Link::Usb(bridge) => bridge.stop(),
            Link::Wifi(bridge) => bridge.stop(),
        }
    }
}

/// What it takes to reach the device again the way the stream was started.
#[derive(Clone)]
pub struct LinkTarget {
    pub(super) serial_key: String,
    pub(super) ports: HashMap<u16, u16>,
    pub(super) token: Token,
    /// The size the stream was made for, as the device reported it.
    pub(super) size: (u32, u32),
}

/// A link that was opened, with what the device said about itself when it did.
pub struct OpenedLink {
    pub(super) link: Link,
    pub(super) hello: mux::DeviceHello,
}

/// Opens the link to the device named by `serial_key`: the USB accessory pipe, or the secure
/// connection to a paired device over Wi-Fi or through its cable. `ports` says which local port
/// serves each of the device's.
pub async fn open_link(
    serial_key: String,
    ports: HashMap<u16, u16>,
    token: Token,
) -> Result<OpenedLink, DaemonError> {
    let over_usb = serial_key.starts_with(usb_transport::SERIAL_PREFIX);
    let over_wifi = wifi_service::is_paired_key(&serial_key);
    let over_cable = wifi::cable::is_key(&serial_key);
    if over_usb {
        let key = serial_key.clone();
        let (bridge, hello) =
            tokio::task::spawn_blocking(move || UsbBridge::connect(&key, ports, token))
                .await
                .map_err(|e| DaemonError::other(e.to_string()))??;
        if let (Some(serial), Some(id)) = (
            serial_key.strip_prefix(usb_transport::SERIAL_PREFIX),
            hello.id.as_deref(),
        ) {
            crate::settings::save_device_id(serial, id);
        }
        Ok(OpenedLink {
            link: Link::Usb(bridge),
            hello,
        })
    } else if over_wifi || over_cable {
        let (bridge, hello) = tokio::task::spawn_blocking(move || {
            if over_cable {
                wifi_service::connect_cable(&serial_key, ports, token)
            } else {
                wifi_service::connect(&serial_key, ports, token)
            }
        })
        .await
        .map_err(|e| DaemonError::other(e.to_string()))??;
        Ok(OpenedLink {
            link: Link::Wifi(bridge),
            hello,
        })
    } else {
        Err(DaemonError::other("Unknown device"))
    }
}

impl LinkTarget {
    /// Opens the link again, to the same device with the same ports and token, so that what
    /// still serves them on this computer takes it as the one it had.
    pub async fn open(self) -> Result<OpenedLink, DaemonError> {
        open_link(self.serial_key, self.ports, self.token).await
    }
}
