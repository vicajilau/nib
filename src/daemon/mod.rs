pub mod adb_transport;
pub mod eis;
pub mod error;
pub mod grouping;
pub mod input_injector;
pub mod mux;
pub mod screencast;
pub mod usb_transport;
pub mod virtual_monitor;
pub mod wifi;

use adb_transport::AdbTransportManager;
pub use error::DaemonError;
use input_injector::InputServer;
use screencast::ScreencastPipeline;
use std::collections::HashMap;
use usb_transport::UsbBridge;
use virtual_monitor::{DisplayMode, VirtualMonitorManager};
use wifi::bridge::WifiBridge;
use wifi::service as wifi_service;

/// Android-side ports that `nib`'s companion app listens on; `adb reverse` maps these to the
/// per-device local ports chosen in `StreamConfig`.
const DEVICE_VIDEO_PORT: u16 = 6000;
const DEVICE_INPUT_PORT: u16 = 6001;

/// Every device that can be streamed to: those ADB lists, plus Android devices on the USB bus that
/// ADB doesn't see. Setting `NIB_TRANSPORT=usb` leaves ADB out, to exercise the USB link alone.
pub fn list_devices() -> Vec<String> {
    let adb_only_off = std::env::var("NIB_TRANSPORT").is_ok_and(|v| v == "usb");
    let mut devices = if adb_only_off {
        Vec::new()
    } else {
        AdbTransportManager::list_devices()
    };
    for device in usb_transport::list_devices() {
        let key = device.key();
        let seen_by_adb = devices.contains(&device.serial);
        if !seen_by_adb && !devices.contains(&key) {
            devices.push(key);
        }
    }
    for key in usb_transport::switching() {
        if !devices.contains(&key) {
            devices.push(key);
        }
    }
    devices.extend(wifi_service::keys());
    devices
}

/// `list_devices`, with the entries of one physical device put together: the cable, Nib's Wi-Fi
/// and ADB for the same tablet are one group, the way to reach it by default first.
#[allow(
    dead_code,
    reason = "the device list switches to groups in the next step"
)]
pub fn list_device_groups() -> Vec<grouping::Group> {
    grouping::group(&list_devices(), |key| {
        grouping::id_of(key, crate::settings::load_device_id)
    })
}

/// How a device from `list_devices` is reached, for showing the user: the medium first, then the
/// method when more than one runs over it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    /// Android Open Accessory over the USB cable; needs no USB debugging.
    Usb,
    /// ADB over the USB cable, which needs USB debugging on the device.
    AdbUsb,
    /// ADB over the network (`ip:port` serial).
    AdbWifi,
    /// Nib's own encrypted connection over the network.
    Wifi,
}

impl Connection {
    pub fn of(serial: &str) -> Self {
        if serial.starts_with(usb_transport::SERIAL_PREFIX) {
            Connection::Usb
        } else if wifi_service::is_paired_key(serial) || wifi_service::is_pair_key(serial) {
            Connection::Wifi
        } else if serial.contains(':') {
            Connection::AdbWifi
        } else {
            Connection::AdbUsb
        }
    }

    /// i18n key of the short label.
    pub fn label_key(self) -> &'static str {
        match self {
            Connection::Usb => "conn_usb",
            Connection::AdbUsb => "conn_adb_usb",
            Connection::AdbWifi => "conn_adb_wifi",
            Connection::Wifi => "conn_wifi",
        }
    }

    /// i18n key of the tooltip explaining the label.
    pub fn tip_key(self) -> &'static str {
        match self {
            Connection::Usb => "conn_usb_tip",
            Connection::AdbUsb => "conn_adb_usb_tip",
            Connection::AdbWifi => "conn_adb_wifi_tip",
            Connection::Wifi => "conn_wifi_tip",
        }
    }

    pub fn icon_name(self) -> &'static str {
        match self {
            Connection::Usb | Connection::AdbUsb => "media-removable-symbolic",
            Connection::AdbWifi | Connection::Wifi => "network-wireless-symbolic",
        }
    }
}

/// Whether a Wi-Fi device can be reached right now, which changes as it joins and leaves the
/// network. Devices reached any other way are always available while listed.
pub fn is_available(serial: &str) -> bool {
    !wifi_service::is_paired_key(serial) || wifi_service::details(serial).1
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
    if wifi_service::is_paired_key(serial) || wifi_service::is_pair_key(serial) {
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
    AdbTransportManager::get_device_details(Some(serial))
}

#[cfg(test)]
mod connection_tests {
    use super::*;

    #[test]
    fn serial_prefix_picks_the_connection() {
        assert_eq!(Connection::of("usb:c10dd0800e5c"), Connection::Usb);
        assert_eq!(Connection::of("c10dd0800e5c"), Connection::AdbUsb);
        assert_eq!(Connection::of("192.168.1.5:5555"), Connection::AdbWifi);
        assert_eq!(
            Connection::of(&format!("wifi:{}", "a".repeat(64))),
            Connection::Wifi
        );
        assert_eq!(
            Connection::of("wifipair:Nib._nib._tcp.local."),
            Connection::Wifi
        );
    }
}

/// User-configurable parameters describing how a single device stream should be captured,
/// encoded, and transported.
#[derive(Debug, Clone)]
pub struct StreamConfig {
    /// Whether to extend the desktop with a new virtual monitor or mirror an existing one.
    pub display_mode: DisplayMode,
    /// ADB serial number of the target device, or `None` to use the default/only device.
    pub device_serial: Option<String>,
    /// Local TCP port used for the outgoing H.264 video stream.
    pub video_port: u16,
    /// Local TCP port used for the incoming input event stream.
    pub input_port: u16,
}

impl Default for StreamConfig {
    fn default() -> Self {
        Self {
            display_mode: DisplayMode::Extend,
            device_serial: None,
            video_port: DEVICE_VIDEO_PORT,
            input_port: DEVICE_INPUT_PORT,
        }
    }
}

/// Orchestrates a single device's end-to-end streaming session: ADB port forwarding, the
/// virtual/mirrored display session, the input event server, and the GStreamer screencast pipeline.
pub struct NibDaemon {
    config: StreamConfig,
    vm_manager: Option<VirtualMonitorManager>,
    pipeline: Option<ScreencastPipeline>,
    input_server: Option<InputServer>,
    /// Link to a device reached without ADB: over the USB accessory pipe or over Wi-Fi.
    link: Option<Link>,
    /// Whether a stream is currently active for this daemon instance.
    pub is_streaming: bool,
}

/// What carries the stream to a device that isn't reached through ADB.
enum Link {
    Usb(UsbBridge),
    Wifi(WifiBridge),
}

impl Link {
    fn is_alive(&self) -> bool {
        match self {
            Link::Usb(bridge) => bridge.is_alive(),
            Link::Wifi(bridge) => bridge.is_alive(),
        }
    }

    fn stop(&mut self) {
        match self {
            Link::Usb(bridge) => bridge.stop(),
            Link::Wifi(bridge) => bridge.stop(),
        }
    }
}

impl NibDaemon {
    /// Creates a new, inactive `NibDaemon` with the given stream configuration.
    pub fn new(config: StreamConfig) -> Self {
        Self {
            config,
            vm_manager: None,
            pipeline: None,
            input_server: None,
            link: None,
            is_streaming: false,
        }
    }

    /// Starts the full streaming pipeline: ADB port forwarding, portal display session
    /// creation, input server, and GStreamer screencast, in that order.
    pub async fn start_stream(&mut self) -> Result<(), DaemonError> {
        let video_port = self.config.video_port;
        let input_port = self.config.input_port;

        // A device without USB debugging is reached over the accessory link, and a paired one
        // over Wi-Fi, instead of through ADB. The app then reports the size of its screen itself.
        let serial_key = self.config.device_serial.clone().unwrap_or_default();
        let over_usb = serial_key.starts_with(usb_transport::SERIAL_PREFIX);
        let serial_key_for_learning = serial_key.clone();
        let over_wifi = wifi_service::is_paired_key(&serial_key);
        let without_adb = over_usb || over_wifi;
        let ports = HashMap::from([
            (DEVICE_VIDEO_PORT, video_port),
            (DEVICE_INPUT_PORT, input_port),
        ]);

        // The stream is always the size of the device's own screen.
        let (width, height) = if over_usb {
            let (bridge, hello) =
                tokio::task::spawn_blocking(move || UsbBridge::connect(&serial_key, ports))
                    .await
                    .map_err(|e| DaemonError::other(e.to_string()))??;
            self.link = Some(Link::Usb(bridge));
            if let (Some(serial), Some(id)) = (
                serial_key_for_learning.strip_prefix(usb_transport::SERIAL_PREFIX),
                hello.id.as_deref(),
            ) {
                crate::settings::save_device_id(serial, id);
            }
            adb_transport::landscape_even(hello.width, hello.height)
        } else if over_wifi {
            let (bridge, hello) =
                tokio::task::spawn_blocking(move || wifi_service::connect(&serial_key, ports))
                    .await
                    .map_err(|e| DaemonError::other(e.to_string()))??;
            self.link = Some(Link::Wifi(bridge));
            adb_transport::landscape_even(hello.width, hello.height)
        } else {
            AdbTransportManager::screen_size(self.config.device_serial.as_deref())?
        };

        tracing::info!(
            "Starting Nib Display Stream for device {:?} on ports (Video: {}, Input: {}) Mode: {:?}, Res: {}x{}...",
            self.config.device_serial,
            video_port,
            input_port,
            self.config.display_mode,
            width,
            height
        );

        // 1. ADB Port Forwarding: map the device's fixed video/input ports to this stream's
        // unique local PC ports.
        //
        // Failing here is fatal to the stream: without the forwards the client can never reach
        // either socket, so swallowing the error would leave the UI reporting an active stream
        // that silently carries nothing (which is what an unauthorized device used to look
        // like). If only the video forward went up, take it back down before returning, so a
        // failed start doesn't leave half a mapping behind on the device.
        let serial = self.config.device_serial.as_deref();
        if !without_adb {
            AdbTransportManager::setup_port_forwarding(serial, video_port, DEVICE_VIDEO_PORT)?;
            if let Err(e) =
                AdbTransportManager::setup_port_forwarding(serial, input_port, DEVICE_INPUT_PORT)
            {
                AdbTransportManager::remove_port_forwarding(serial, DEVICE_VIDEO_PORT);
                return Err(e);
            }
        }

        // 2. Portal display session
        let mut vm_mgr = VirtualMonitorManager::default();
        let display = vm_mgr.create_display(self.config.display_mode).await?;
        self.vm_manager = Some(vm_mgr);
        self.config.display_mode = display.mode;

        // 3. Input server, feeding the libei connection
        let events = eis::start(display.eis, display.mapping_id, (width, height)).await?;
        self.input_server = Some(InputServer::start(events, input_port)?);

        // 4. GStreamer pipeline on the captured node
        if display.mode == DisplayMode::Extend {
            screencast::warm_up(display.node_id, display.pipewire_fd, width, height).await?;
        }
        let mut pipeline = ScreencastPipeline::new(width, height);
        pipeline.start(video_port, Some(display.node_id), Some(display.pipewire_fd))?;
        self.pipeline = Some(pipeline);

        self.is_streaming = true;
        Ok(())
    }

    /// Reports whether this stream's portal session is still open. `false` means it was closed
    /// by something other than `stop_stream` - most notably GNOME Shell's own screen-sharing
    /// system indicator - so the caller should tear the daemon down.
    pub fn is_session_alive(&self) -> bool {
        let link_up = self.link.as_ref().is_none_or(Link::is_alive);
        link_up
            && self
                .vm_manager
                .as_ref()
                .is_none_or(|vm_mgr| !vm_mgr.is_session_closed())
    }

    /// Stops the input server, screencast pipeline, ADB port forwards, and portal display
    /// session, in that order.
    pub async fn stop_stream(&mut self) {
        tracing::info!("Stopping Nib Display Stream...");
        if let Some(mut server) = self.input_server.take() {
            server.stop();
        }
        if let Some(mut pipeline) = self.pipeline.take() {
            pipeline.stop();
        }
        // Retire the forwards only once nothing is listening on either socket. `adb reverse`
        // mappings live on the device and survive the host process, so skipping this leaves a
        // stale forward behind after every session.
        if let Some(mut link) = self.link.take() {
            link.stop();
        } else {
            let serial = self.config.device_serial.as_deref();
            AdbTransportManager::remove_port_forwarding(serial, DEVICE_VIDEO_PORT);
            AdbTransportManager::remove_port_forwarding(serial, DEVICE_INPUT_PORT);
        }
        if let Some(mut vm_mgr) = self.vm_manager.take() {
            vm_mgr.destroy_display().await;
        }
        self.is_streaming = false;
    }
}
