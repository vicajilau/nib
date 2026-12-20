pub mod adb_transport;
pub mod eis;
pub mod error;
pub mod input_injector;
pub mod screencast;
pub mod virtual_monitor;

use adb_transport::AdbTransportManager;
pub use error::DaemonError;
use input_injector::InputServer;
use screencast::ScreencastPipeline;
use virtual_monitor::{DisplayMode, VirtualMonitorManager};

/// Android-side ports that `nib`'s companion app listens on; `adb reverse` maps these to the
/// per-device local ports chosen in `StreamConfig`.
const DEVICE_VIDEO_PORT: u16 = 6000;
const DEVICE_INPUT_PORT: u16 = 6001;

/// User-configurable parameters describing how a single device stream should be captured,
/// encoded, and transported.
#[derive(Debug, Clone)]
pub struct StreamConfig {
    /// Target virtual/mirrored display width in pixels.
    pub width: u32,
    /// Target virtual/mirrored display height in pixels.
    pub height: u32,
    /// Target encoder framerate.
    pub fps: u32,
    /// Preferred GStreamer H.264 encoder identifier hint (e.g. `"vaapi"`).
    pub encoder: String,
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
            width: 2560,
            height: 1600,
            fps: 60,
            encoder: "vaapi".to_string(),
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
            is_streaming: false,
        }
    }

    /// Starts the full streaming pipeline: ADB port forwarding, portal display session
    /// creation, input server, and GStreamer screencast, in that order.
    pub async fn start_stream(&mut self) -> Result<(), DaemonError> {
        let video_port = self.config.video_port;
        let input_port = self.config.input_port;

        tracing::info!(
            "Starting Nib Display Stream for device {:?} on ports (Video: {}, Input: {}) Mode: {:?}, Res: {}x{}@{}fps...",
            self.config.device_serial,
            video_port,
            input_port,
            self.config.display_mode,
            self.config.width,
            self.config.height,
            self.config.fps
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
        AdbTransportManager::setup_port_forwarding(serial, video_port, DEVICE_VIDEO_PORT)?;
        if let Err(e) =
            AdbTransportManager::setup_port_forwarding(serial, input_port, DEVICE_INPUT_PORT)
        {
            AdbTransportManager::remove_port_forwarding(serial, DEVICE_VIDEO_PORT);
            return Err(e);
        }

        // 2. Portal display session
        let mut vm_mgr = VirtualMonitorManager::default();
        let display = vm_mgr.create_display(self.config.display_mode).await?;
        self.vm_manager = Some(vm_mgr);
        self.config.display_mode = display.mode;

        // 3. Input server, feeding the libei connection
        let events = eis::start(display.eis, display.mapping_id).await?;
        self.input_server = Some(InputServer::start(events, input_port)?);

        // 4. GStreamer pipeline on the captured node
        if display.mode == DisplayMode::Extend {
            screencast::warm_up(
                display.node_id,
                display.pipewire_fd,
                self.config.width,
                self.config.height,
            )
            .await?;
        }
        let mut pipeline = ScreencastPipeline::new(self.config.clone());
        pipeline.start(video_port, Some(display.node_id), Some(display.pipewire_fd))?;
        self.pipeline = Some(pipeline);

        self.is_streaming = true;
        Ok(())
    }

    /// Reports whether this stream's portal session is still open. `false` means it was closed
    /// by something other than `stop_stream` - most notably GNOME Shell's own screen-sharing
    /// system indicator - so the caller should tear the daemon down.
    pub fn is_session_alive(&self) -> bool {
        self.vm_manager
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
        let serial = self.config.device_serial.as_deref();
        AdbTransportManager::remove_port_forwarding(serial, DEVICE_VIDEO_PORT);
        AdbTransportManager::remove_port_forwarding(serial, DEVICE_INPUT_PORT);
        if let Some(mut vm_mgr) = self.vm_manager.take() {
            vm_mgr.destroy_display().await;
        }
        self.is_streaming = false;
    }
}
