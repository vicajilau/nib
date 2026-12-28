pub mod audio;
pub mod away;
pub mod bitrate;
pub mod camera;
mod channels;
pub mod clipboard;
pub mod devices;
pub mod eis;
pub mod error;
pub mod frame_gate;
pub mod grouping;
mod hold;
pub mod input_injector;
pub mod keyboard;
pub mod link;
pub mod mic;
pub mod monitor_layout;
pub mod permission;
pub mod presence;
pub mod reconnect;
pub mod screencast;
pub mod slots;
pub mod usb_transport;
pub mod usbmuxd;
pub mod virtual_monitor;
pub mod wifi;

#[cfg(test)]
use nib_core::test_vectors;
pub use nib_core::{auth, mux, sync};

use channels::Channels;
pub use devices::{
    device_details, forget_device, is_available, is_computer, is_paired_wifi, is_pairing_candidate,
    list_device_groups, list_devices, pair_device, Connection,
};
pub use error::DaemonError;
use input_injector::InputServer;
use link::{open_link, Link, LinkTarget};
use screencast::ScreencastPipeline;
use std::collections::HashMap;
use virtual_monitor::{DisplayMode, VirtualMonitorManager};

/// Android-side ports of the video and the input, which the link carries to the per-device local
/// ports chosen in `StreamConfig`. The other channels are in `channels`.
const DEVICE_VIDEO_PORT: u16 = 6000;
const DEVICE_INPUT_PORT: u16 = 6001;
/// A screen size held in landscape, with even sides as H.264 requires.
fn landscape_even(w: u32, h: u32) -> (u32, u32) {
    (w.max(h) & !1, w.min(h) & !1)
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
    /// Which of the device's cameras it is also to be a camera for the computer with, from the
    /// start, or `None` if it is not to be one.
    pub camera: Option<camera::Facing>,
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
            camera: None,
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
    /// Keeps the extra screen where the user left it, while the stream lasts.
    layout_task: Option<tokio::task::JoinHandle<()>>,
    /// The sound, the microphone and the clipboard, served for as long as the stream lasts.
    channels: Channels,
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
            layout_task: None,
            channels: Channels::default(),
            link: None,
            link_target: None,
            congestion: mux::SharedCongestion::default(),
            held_since: None,
            is_streaming: false,
        }
    }

    /// Starts the full streaming pipeline: the link to the device, the portal display session,
    /// the input server and the GStreamer screencast, in that order.
    pub async fn start_stream(&mut self) -> Result<(), DaemonError> {
        // Programs on this computer can reach loopback too; only connections that start with this
        // token are served. It is new for every stream and never leaves this process.
        let token = auth::Token::generate().map_err(|e| {
            DaemonError::other(format!("Couldn't make a token for the stream: {e}"))
        })?;
        let size = self.connect(&token).await?;
        tracing::info!(
            "Starting Nib Display Stream for device {:?} on ports (Video: {}, Input: {}) Mode: {:?}, Res: {}x{}...",
            self.config.device_serial,
            self.config.video_port,
            self.config.input_port,
            self.config.display_mode,
            size.0,
            size.1
        );
        let display = self.open_display().await?;
        let (presence_tx, presence_rx) = tokio::sync::mpsc::unbounded_channel();
        self.start_input(display.eis, display.mapping_id, size, &presence_tx, &token)
            .await?;
        self.start_video(
            display.node_id,
            display.pipewire_fd,
            display.mode,
            size,
            token,
            presence_tx,
            presence_rx,
        )
        .await?;

        self.is_streaming = true;
        self.channels.start(&channels::Wanted {
            speaker: self.config.speaker,
            microphone: self.config.microphone,
            camera: self.config.camera,
        });
        Ok(())
    }

    /// Opens the ports that serve the device's channels and the link to the device, and returns
    /// the size of the stream. It is always the size of the device's own screen, which the app
    /// reports itself, since a device without USB debugging has no other way to say.
    async fn connect(&mut self, token: &auth::Token) -> Result<(u32, u32), DaemonError> {
        let serial_key = self.config.device_serial.clone().unwrap_or_default();
        let mut ports = HashMap::from([
            (DEVICE_VIDEO_PORT, self.config.video_port),
            (DEVICE_INPUT_PORT, self.config.input_port),
        ]);
        self.channels = Channels::bind(token, &serial_key, self.config.clipboard, &mut ports);

        let opened = open_link(serial_key.clone(), ports.clone(), token.clone()).await?;
        self.channels.set_cameras(opened.hello.cameras.clone());
        let size = landscape_even(opened.hello.width, opened.hello.height);
        self.link_target = Some(LinkTarget {
            serial_key,
            ports,
            token: token.clone(),
            size,
        });
        self.congestion.follow(Some(opened.link.congestion()));
        self.link = Some(opened.link);
        Ok(size)
    }

    /// Opens the portal session that makes or mirrors the display, with the clipboard if it was
    /// asked for.
    async fn open_display(&mut self) -> Result<virtual_monitor::Display, DaemonError> {
        let mut vm_mgr = VirtualMonitorManager::default();
        let display = vm_mgr
            .create_display(self.config.display_mode, self.channels.has_clipboard())
            .await?;
        self.vm_manager = Some(vm_mgr);
        let device = device_details(&self.config.device_serial.clone().unwrap_or_default()).0;
        self.channels
            .start_clipboard(display.session.clone(), display.clipboard, device)
            .await;
        // The user may have picked another kind of source in the system's dialog.
        self.config.display_mode = display.mode;
        if display.mode == DisplayMode::Extend {
            let serial = self.config.device_serial.clone().unwrap_or_default();
            let device =
                grouping::id_of(&serial, crate::settings::load_device_id).unwrap_or(serial);
            self.layout_task = Some(tokio::spawn(monitor_layout::follow(device)));
        }
        Ok(display)
    }

    /// Starts the input server, which feeds the libei connection.
    async fn start_input(
        &mut self,
        eis: std::os::fd::OwnedFd,
        mapping_id: Option<String>,
        size: (u32, u32),
        presence: &tokio::sync::mpsc::UnboundedSender<bool>,
        token: &auth::Token,
    ) -> Result<(), DaemonError> {
        let events = eis::start(eis, mapping_id, size).await?;
        let keys = keyboard::start().await;
        self.input_server = Some(InputServer::start(
            events,
            keys,
            presence.clone(),
            self.config.input_port,
            token.clone(),
        )?);
        Ok(())
    }

    /// Starts the GStreamer pipeline on the captured node, and the watcher that stops the capture
    /// while the device's screen is out of view and starts it again from a key frame when it is
    /// back.
    #[allow(clippy::too_many_arguments)]
    async fn start_video(
        &mut self,
        node_id: u32,
        pipewire_fd: i32,
        mode: DisplayMode,
        (width, height): (u32, u32),
        token: auth::Token,
        presence_tx: tokio::sync::mpsc::UnboundedSender<bool>,
        presence_rx: tokio::sync::mpsc::UnboundedReceiver<bool>,
    ) -> Result<(), DaemonError> {
        if mode == DisplayMode::Extend {
            screencast::warm_up(node_id, pipewire_fd, width, height).await?;
        }
        let mut pipeline = ScreencastPipeline::new(width, height);
        pipeline.start(
            self.config.video_port,
            Some(node_id),
            Some(pipewire_fd),
            token,
            self.congestion.clone(),
            presence_tx,
        )?;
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
        Ok(())
    }

    /// Makes the device a speaker for the computer's sound, or stops it being one.
    pub fn set_speaker(&mut self, on: bool) -> Result<(), DaemonError> {
        self.channels.set_speaker(on)
    }

    /// Makes the device a microphone for the computer, or stops it being one.
    pub fn set_microphone(&mut self, on: bool) -> Result<(), DaemonError> {
        self.channels.set_microphone(on)
    }

    /// Makes the device a camera for the computer, from the camera that faces `facing`, or stops
    /// it being one with `None`.
    pub fn set_camera(&mut self, facing: Option<camera::Facing>) -> Result<(), DaemonError> {
        self.channels.set_camera(facing)
    }

    /// Whether the camera was asked for at the start and could not be made.
    pub fn camera_failed(&self) -> bool {
        self.channels.camera_failed()
    }

    /// Whether the speaker was asked for at the start and could not be made.
    pub fn speaker_failed(&self) -> bool {
        self.channels.speaker_failed()
    }

    /// Whether the microphone was asked for at the start and could not be made.
    pub fn mic_failed(&self) -> bool {
        self.channels.mic_failed()
    }

    /// Whether the clipboard was asked for at the start and could not be shared.
    pub fn clipboard_failed(&self) -> bool {
        self.channels.clipboard_failed()
    }

    /// Stops the input server, screencast pipeline, ADB port forwards, and portal display
    /// session, in that order. This is for a stream the user stopped: the camera goes with it.
    pub async fn stop_stream(&mut self) {
        self.tear_down(false).await;
    }

    /// Stops the stream as [`NibDaemon::stop_stream`] does, but for one that ended on its own
    /// (a cable pulled out, a link that dropped, a session closed from outside) and is likely to
    /// start again: the camera stays a minute, showing black, so a call using it goes on when
    /// the device is back.
    pub async fn stop_stream_expecting_return(&mut self) {
        self.tear_down(true).await;
    }

    async fn tear_down(&mut self, expecting_return: bool) {
        tracing::info!("Stopping Nib Display Stream...");
        if let Some(task) = self.presence_task.take() {
            task.abort();
        }
        if let Some(task) = self.layout_task.take() {
            task.abort();
        }
        // Stopping the pipeline, the helper programs and the link waits on them, which must not
        // hold up the window, so it is done off the GTK thread.
        let mut input_server = self.input_server.take();
        let mut pipeline = self.pipeline.take();
        let mut channels = std::mem::take(&mut self.channels);
        let mut link = self.link.take();
        let teardown = tokio::task::spawn_blocking(move || {
            if let Some(server) = input_server.as_mut() {
                server.stop();
            }
            if let Some(pipeline) = pipeline.as_mut() {
                pipeline.stop();
            }
            channels.stop(expecting_return);
            // The link goes down only once nothing is listening on either socket.
            if let Some(link) = link.as_mut() {
                link.stop();
            }
        });
        let _ = teardown.await;
        if let Some(mut vm_mgr) = self.vm_manager.take() {
            vm_mgr.destroy_display().await;
        }
        self.is_streaming = false;
    }
}

#[cfg(test)]
mod size_tests {
    use super::landscape_even;

    #[test]
    fn a_screen_is_held_in_landscape() {
        assert_eq!(landscape_even(1200, 2000), (2000, 1200));
        assert_eq!(landscape_even(2000, 1200), (2000, 1200));
    }

    #[test]
    fn the_sides_are_made_even_for_h264() {
        assert_eq!(landscape_even(1201, 2001), (2000, 1200));
    }
}
