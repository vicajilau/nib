pub mod audio;
pub mod auth;
pub mod away;
pub mod bitrate;
pub mod clipboard;
pub mod eis;
pub mod error;
pub mod frame_gate;
pub mod grouping;
pub mod input_injector;
pub mod keyboard;
pub mod mic;
pub mod mux;
pub mod permission;
pub mod presence;
pub mod reconnect;
pub mod screencast;
pub mod slots;
pub mod sync;
pub mod usb_transport;
pub mod usbmuxd;
pub mod virtual_monitor;
pub mod wifi;

use audio::AudioServer;
pub use error::DaemonError;
use input_injector::InputServer;
use mic::MicServer;
use screencast::ScreencastPipeline;
use std::collections::HashMap;
use usb_transport::UsbBridge;
use virtual_monitor::{DisplayMode, VirtualMonitorManager};
use wifi::bridge::WifiBridge;
use wifi::service as wifi_service;

/// Android-side ports that `nib`'s companion app uses; the link carries them to the per-device
/// local ports chosen in `StreamConfig`.
const DEVICE_VIDEO_PORT: u16 = 6000;
const DEVICE_INPUT_PORT: u16 = 6001;
/// The port the app plays the computer's sound from. Unlike the other two it has no counterpart
/// that is chosen ahead: the computer's side is a free port the system picks for each stream.
const DEVICE_AUDIO_PORT: u16 = 6002;

/// The port the app sends what its microphone records to, chosen on the computer's side the same way.
const DEVICE_MIC_PORT: u16 = 6003;

/// The port the app shares its clipboard on, chosen on the computer's side the same way.
const DEVICE_CLIPBOARD_PORT: u16 = 6004;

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

/// A screen size held in landscape, with even sides as H.264 requires.
fn landscape_even(w: u32, h: u32) -> (u32, u32) {
    (w.max(h) & !1, w.min(h) & !1)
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

/// User-configurable parameters describing how a single device stream should be captured,
/// encoded, and transported.
#[derive(Debug, Clone)]
pub struct StreamConfig {
    /// Whether to extend the desktop with a new virtual monitor or mirror an existing one.
    pub display_mode: DisplayMode,
    /// Key of the target device, as `list_devices` gives it.
    pub device_serial: Option<String>,
    /// Local TCP port used for the outgoing H.264 video stream.
    pub video_port: u16,
    /// Local TCP port used for the incoming input event stream.
    pub input_port: u16,
    /// Whether the device is also a speaker for the computer's sound, from the start.
    pub speaker: bool,
    /// Whether the device is also a microphone for the computer, from the start.
    pub microphone: bool,
    /// Whether the clipboard's text is shared with the device, from the start. It can't be
    /// turned on later: the portal is asked for it before the screen-sharing dialog.
    pub clipboard: bool,
}

impl Default for StreamConfig {
    fn default() -> Self {
        Self {
            display_mode: DisplayMode::Extend,
            device_serial: None,
            video_port: DEVICE_VIDEO_PORT,
            input_port: DEVICE_INPUT_PORT,
            speaker: false,
            microphone: false,
            clipboard: false,
        }
    }
}

/// Orchestrates a single device's end-to-end streaming session: the link to the device, the
/// virtual/mirrored display session, the input event server, and the GStreamer screencast pipeline.
pub struct NibDaemon {
    config: StreamConfig,
    vm_manager: Option<VirtualMonitorManager>,
    pipeline: Option<ScreencastPipeline>,
    input_server: Option<InputServer>,
    /// Pauses and resumes the capture as the device's screen goes out of view and back.
    presence_task: Option<tokio::task::JoinHandle<()>>,
    /// The device as a speaker, served for as long as the stream lasts.
    audio: Option<AudioServer>,
    /// What the device's sound output is called: its key and the name it shows.
    audio_names: Option<(String, String)>,
    /// The device as a microphone, served for as long as the stream lasts.
    mic: Option<MicServer>,
    /// The clipboard, served for as long as the stream lasts when the user asked for it.
    clipboard_server: Option<clipboard::ClipboardServer>,
    clipboard_received: Option<std::sync::mpsc::Receiver<clipboard::Clip>>,
    clipboard_bridge: Option<clipboard::Bridge>,
    /// What the device's sound input is called: its name and the name it shows.
    mic_names: Option<(String, String)>,
    /// Link to the device: the USB accessory pipe or Wi-Fi.
    link: Option<Link>,
    /// What it takes to open the link again, and the size of the device's screen the stream was
    /// made for. Set once the stream is up.
    link_target: Option<LinkTarget>,
    /// What the video asks about the link; follows it when it is replaced.
    congestion: mux::SharedCongestion,
    /// Since when the stream is waiting for a link that dropped. The display, the sound and the
    /// input keep running meanwhile, so that the windows stay where they are.
    held_since: Option<std::time::Instant>,
    /// Whether a stream is currently active for this daemon instance.
    pub is_streaming: bool,
    speaker_failed: bool,
    mic_failed: bool,
    clipboard_failed: bool,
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

    fn congestion(&self) -> mux::Congestion {
        match self {
            Link::Usb(bridge) => bridge.congestion(),
            Link::Wifi(bridge) => bridge.congestion(),
        }
    }

    fn stop(&mut self) {
        match self {
            Link::Usb(bridge) => bridge.stop(),
            Link::Wifi(bridge) => bridge.stop(),
        }
    }
}

/// What it takes to reach the device again the way the stream was started.
#[derive(Clone)]
pub struct LinkTarget {
    serial_key: String,
    ports: HashMap<u16, u16>,
    token: auth::Token,
    /// The size the stream was made for, as the device reported it.
    size: (u32, u32),
}

/// A link that was opened, with what the device said about itself when it did.
pub struct OpenedLink {
    link: Link,
    hello: mux::DeviceHello,
}

/// Opens the link to the device named by `serial_key`: the USB accessory pipe, or the secure
/// connection to a paired device over Wi-Fi or through its cable. `ports` says which local port
/// serves each of the device's.
pub async fn open_link(
    serial_key: String,
    ports: HashMap<u16, u16>,
    token: auth::Token,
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

impl NibDaemon {
    /// Creates a new, inactive `NibDaemon` with the given stream configuration.
    pub fn new(config: StreamConfig) -> Self {
        Self {
            config,
            vm_manager: None,
            pipeline: None,
            input_server: None,
            presence_task: None,
            audio: None,
            audio_names: None,
            mic: None,
            clipboard_server: None,
            clipboard_received: None,
            clipboard_bridge: None,
            mic_names: None,
            link: None,
            link_target: None,
            congestion: mux::SharedCongestion::default(),
            held_since: None,
            is_streaming: false,
            speaker_failed: false,
            mic_failed: false,
            clipboard_failed: false,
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
        // Programs on this computer can reach loopback too; only connections that start with this
        // token are served. It is new for every stream and never leaves this process.
        let token = auth::Token::generate().map_err(|e| {
            DaemonError::other(format!("Couldn't make a token for the stream: {e}"))
        })?;
        let mut ports = HashMap::from([
            (DEVICE_VIDEO_PORT, video_port),
            (DEVICE_INPUT_PORT, input_port),
        ]);
        // Without a port for the sound the stream goes on, only without a speaker.
        match AudioServer::bind(token.clone()) {
            Ok(audio) => {
                ports.insert(DEVICE_AUDIO_PORT, audio.port());
                self.audio_names = Some((
                    audio::node_name(&serial_key),
                    audio::description(&device_details(&serial_key).0, &serial_key),
                ));
                self.audio = Some(audio);
            }
            Err(e) => tracing::warn!("No port for the device's speaker: {e}"),
        }
        match MicServer::bind(token.clone()) {
            Ok(mic) => {
                ports.insert(DEVICE_MIC_PORT, mic.port());
                self.mic_names = Some((
                    mic::node_name(&serial_key),
                    audio::description(&device_details(&serial_key).0, &serial_key),
                ));
                self.mic = Some(mic);
            }
            Err(e) => tracing::warn!("No port for the device's microphone: {e}"),
        }

        if self.config.clipboard {
            match clipboard::ClipboardServer::bind(token.clone()) {
                Ok((server, received)) => {
                    ports.insert(DEVICE_CLIPBOARD_PORT, server.port());
                    self.clipboard_server = Some(server);
                    self.clipboard_received = Some(received);
                }
                Err(e) => tracing::warn!("No port for the clipboard: {e}"),
            }
        }

        // The stream is always the size of the device's own screen.
        let opened = open_link(serial_key.clone(), ports.clone(), token.clone()).await?;
        let (width, height) = landscape_even(opened.hello.width, opened.hello.height);
        self.link_target = Some(LinkTarget {
            serial_key,
            ports,
            token: token.clone(),
            size: (width, height),
        });
        self.congestion.follow(Some(opened.link.congestion()));
        self.link = Some(opened.link);

        tracing::info!(
            "Starting Nib Display Stream for device {:?} on ports (Video: {}, Input: {}) Mode: {:?}, Res: {}x{}...",
            self.config.device_serial,
            video_port,
            input_port,
            self.config.display_mode,
            width,
            height
        );

        // 1. Portal display session
        let mut vm_mgr = VirtualMonitorManager::default();
        let display = vm_mgr
            .create_display(self.config.display_mode, self.clipboard_server.is_some())
            .await?;
        self.vm_manager = Some(vm_mgr);
        self.start_clipboard(display.session.clone(), display.clipboard)
            .await;
        self.config.display_mode = display.mode;

        // 2. Input server, feeding the libei connection
        let events = eis::start(display.eis, display.mapping_id, (width, height)).await?;
        let keys = keyboard::start().await;
        let (presence_tx, presence_rx) = tokio::sync::mpsc::unbounded_channel();
        self.input_server = Some(InputServer::start(
            events,
            keys,
            presence_tx.clone(),
            input_port,
            token.clone(),
        )?);

        // 3. GStreamer pipeline on the captured node
        if display.mode == DisplayMode::Extend {
            screencast::warm_up(display.node_id, display.pipewire_fd, width, height).await?;
        }
        let mut pipeline = ScreencastPipeline::new(width, height);
        pipeline.start(
            video_port,
            Some(display.node_id),
            Some(display.pipewire_fd),
            token,
            self.congestion.clone(),
            presence_tx.clone(),
        )?;
        // The capture stops while the device's screen is out of view, and starts again from a
        // key frame when it is back.
        if let Some(capture) = pipeline.handle() {
            let (pausing, resuming) = (capture.clone(), capture);
            self.presence_task = Some(tokio::spawn(presence::run(
                presence_rx,
                presence::GRACE,
                move || pausing.pause(),
                move || resuming.resume(),
            )));
        }
        self.pipeline = Some(pipeline);

        self.is_streaming = true;
        if self.config.speaker {
            if let Err(e) = self.set_speaker(true) {
                tracing::warn!("The device can't be a speaker: {e}");
                self.speaker_failed = true;
            }
        }
        if self.config.microphone {
            if let Err(e) = self.set_microphone(true) {
                tracing::warn!("The device can't be a microphone: {e}");
                self.mic_failed = true;
            }
        }
        Ok(())
    }

    /// Makes the device a speaker for the computer's sound, or stops it being one. The device
    /// shows up among the sound outputs while it is.
    pub fn set_speaker(&mut self, on: bool) -> Result<(), DaemonError> {
        let (Some(audio), Some((node, description))) = (&mut self.audio, &self.audio_names) else {
            return if on {
                Err(DaemonError::other("No port for the sound"))
            } else {
                Ok(())
            };
        };
        if on {
            audio.enable(node, description)
        } else {
            audio.disable();
            Ok(())
        }
    }

    /// Makes the device a microphone for the computer, or stops it being one. The device shows
    /// up among the sound inputs while it is, and only records while it is.
    pub fn set_microphone(&mut self, on: bool) -> Result<(), DaemonError> {
        let (Some(mic), Some((node, description))) = (&mut self.mic, &self.mic_names) else {
            return if on {
                Err(DaemonError::other("No port for the microphone"))
            } else {
                Ok(())
            };
        };
        if on {
            mic.enable(node, description)
        } else {
            mic.disable();
            Ok(())
        }
    }

    /// Whether the microphone was asked for at the start and could not be made.
    pub fn mic_failed(&self) -> bool {
        self.mic_failed
    }

    /// Whether the speaker was asked for at the start and could not be made.
    pub fn speaker_failed(&self) -> bool {
        self.speaker_failed
    }

    /// Starts sharing the clipboard if it was asked for and the portal granted it; otherwise the
    /// port is given back and the stream goes on without.
    async fn start_clipboard(
        &mut self,
        session: std::sync::Arc<
            ashpd::desktop::Session<ashpd::desktop::remote_desktop::RemoteDesktop>,
        >,
        granted: bool,
    ) {
        let (Some(server), Some(received)) = (
            self.clipboard_server.as_ref(),
            self.clipboard_received.take(),
        ) else {
            return;
        };
        if granted {
            let device = device_details(&self.config.device_serial.clone().unwrap_or_default()).0;
            let notice = paste_notice(device);
            match clipboard::Bridge::start(session, server.outgoing(), received, notice).await {
                Ok(bridge) => {
                    self.clipboard_bridge = Some(bridge);
                    return;
                }
                Err(e) => tracing::warn!("The clipboard can't be shared: {e}"),
            }
        }
        self.clipboard_server = None;
        self.clipboard_failed = true;
    }

    /// Whether the clipboard was asked for at the start and could not be shared.
    pub fn clipboard_failed(&self) -> bool {
        self.clipboard_failed
    }

    /// Whether the stream's Wi-Fi link dropped, as when the app on the device goes to the
    /// background. A cable or a closed portal session is not this.
    pub fn lost_wifi_link(&self) -> bool {
        matches!(&self.link, Some(Link::Wifi(bridge)) if !bridge.is_alive())
    }

    fn portal_alive(&self) -> bool {
        self.vm_manager
            .as_ref()
            .is_none_or(|vm_mgr| !vm_mgr.is_session_closed())
    }

    /// Whether the stream can wait for its link to come back: the link dropped but the display
    /// is still there, so a new link can take its place and the windows stay where they are.
    pub fn can_hold(&self) -> bool {
        self.is_streaming
            && self.held_since.is_none()
            && self.link_target.is_some()
            && self.lost_wifi_link()
            && self.portal_alive()
    }

    /// Lets go of the dropped link and waits for another. The capture stops, as there is nobody
    /// to send it to; the display, the sound and the input stay.
    pub fn hold(&mut self) {
        if let Some(mut link) = self.link.take() {
            link.stop();
        }
        self.congestion.follow(None);
        if let Some(capture) = self.pipeline.as_ref().and_then(|p| p.handle()) {
            capture.pause();
        }
        self.held_since = Some(std::time::Instant::now());
        tracing::info!("The link dropped; holding the stream for a new one");
    }

    /// How long the stream has been waiting for a link, if it is.
    pub fn held_for(&self) -> Option<std::time::Duration> {
        self.held_since.map(|since| since.elapsed())
    }

    /// What it takes to open the link again.
    pub fn link_target(&self) -> Option<LinkTarget> {
        self.link_target.clone()
    }

    /// Puts a new link in place of the one that dropped, and starts the video again from a key
    /// frame. A device whose screen changed size in the meantime, as when it was turned around,
    /// needs a stream of its own size, so the link is refused and the stream has to be made
    /// again.
    pub fn install_link(&mut self, opened: OpenedLink) -> Result<(), DaemonError> {
        let mut opened = opened;
        let size = landscape_even(opened.hello.width, opened.hello.height);
        if self.link_target.as_ref().is_none_or(|t| t.size != size) {
            opened.link.stop();
            return Err(DaemonError::other(
                "The device's screen is not the size the stream was made for",
            ));
        }
        self.congestion.follow(Some(opened.link.congestion()));
        self.link = Some(opened.link);
        self.held_since = None;
        if let Some(capture) = self.pipeline.as_ref().and_then(|p| p.handle()) {
            capture.resume();
        }
        tracing::info!("A new link took the place of the one that dropped");
        Ok(())
    }

    /// Reports whether this stream's portal session is still open. `false` means it was closed
    /// by something other than `stop_stream` - most notably GNOME Shell's own screen-sharing
    /// system indicator - so the caller should tear the daemon down.
    pub fn is_session_alive(&self) -> bool {
        let link_up = self.link.as_ref().is_none_or(Link::is_alive);
        link_up && self.portal_alive()
    }

    /// Stops the input server, screencast pipeline, ADB port forwards, and portal display
    /// session, in that order.
    pub async fn stop_stream(&mut self) {
        tracing::info!("Stopping Nib Display Stream...");
        if let Some(task) = self.presence_task.take() {
            task.abort();
        }
        if let Some(mut server) = self.input_server.take() {
            server.stop();
        }
        if let Some(mut pipeline) = self.pipeline.take() {
            pipeline.stop();
        }
        if let Some(mut audio) = self.audio.take() {
            audio.shutdown();
        }
        if let Some(mut bridge) = self.clipboard_bridge.take() {
            bridge.stop();
        }
        if let Some(mut server) = self.clipboard_server.take() {
            server.shutdown();
        }
        if let Some(mut mic) = self.mic.take() {
            mic.shutdown();
        }
        // The link goes down only once nothing is listening on either socket.
        if let Some(mut link) = self.link.take() {
            link.stop();
        }
        if let Some(mut vm_mgr) = self.vm_manager.take() {
            vm_mgr.destroy_display().await;
        }
        self.is_streaming = false;
    }
}

/// What is shown when something the device copied is pasted on the computer: a notification
/// naming the device, so what is pasted never looks like it came from nowhere.
fn paste_notice(device: String) -> clipboard::PasteNotice {
    std::sync::Arc::new(move || {
        let message = format!("{}: {}", crate::i18n::tr("clipboard_pasting"), device);
        glib::MainContext::default().invoke(move || {
            if let Some(app) = gio::Application::default() {
                use gio::prelude::ApplicationExt;
                let notification = gio::Notification::new("Nib");
                notification.set_body(Some(&message));
                notification.set_icon(&gio::ThemedIcon::new("edit-paste-symbolic"));
                app.send_notification(Some("clipboard-paste"), &notification);
            }
        });
    })
}

#[cfg(test)]
mod connection_tests {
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
