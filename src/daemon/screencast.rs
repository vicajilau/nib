use crate::daemon::auth::{verify_then, Token};
use crate::daemon::bitrate::{self, Bitrate};
use crate::daemon::frame_gate::{ask_for_key_frame, FrameGate, Verdict};
use crate::daemon::mux::SharedCongestion;
use crate::daemon::sync::lock;
use crate::daemon::DaemonError;
use gstreamer::prelude::*;
use gstreamer_app::{AppSink, AppSinkCallbacks};
use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

/// Captures `node_id` for a moment and lets go of it again.
///
/// The first capture of a portal session's virtual monitor is delivered at about half the
/// frame rate (18-33 fps instead of 60, measured on GNOME 51), and every later one at full
/// rate. The cause is unknown, so the slow one is spent here, before the real pipeline.
pub async fn warm_up(node_id: u32, fd: i32, width: u32, height: u32) -> Result<(), DaemonError> {
    let failed = |e: &dyn std::fmt::Display| DaemonError::other(format!("Warm-up capture: {e}"));
    gstreamer::init().map_err(|e| failed(&e))?;
    let pipeline = gstreamer::parse::launch(&format!(
        "pipewiresrc fd={fd} path={node_id} ! video/x-raw,width={width},height={height} ! fakesink sync=false"
    ))
    .map_err(|e| failed(&e))?;
    pipeline
        .set_state(gstreamer::State::Playing)
        .map_err(|e| failed(&e))?;
    gtk4::glib::timeout_future(std::time::Duration::from_secs(1)).await;
    let _ = pipeline.set_state(gstreamer::State::Null);
    // Give the compositor time to remove the monitor before asking for it again.
    gtk4::glib::timeout_future(std::time::Duration::from_secs(1)).await;
    Ok(())
}

/// Manages low-latency H.264 hardware-accelerated video streaming pipelines using GStreamer.
pub struct ScreencastPipeline {
    /// Size of the encoded frames: the device's own screen.
    width: u32,
    height: u32,
    pipeline: Option<gstreamer::Pipeline>,
    stop_signal: Option<Arc<AtomicBool>>,
    /// The end of the pipeline, to ask the encoder for a key frame.
    sink: Option<gstreamer::Element>,
    /// Set when the capture starts again after a pause, so the video waits for a key frame.
    resumed: Arc<AtomicBool>,
}

/// Makes `stream` the client the video goes to. A device that asks for the video wants it, so
/// the capture is woken if it was paused for a screen out of view: the device may have lost the
/// connection while it was, and then would wait for frames that are not coming.
fn take_client(
    active: &Mutex<Option<std::net::TcpStream>>,
    stream: std::net::TcpStream,
    wake: &tokio::sync::mpsc::UnboundedSender<bool>,
) {
    let _ = stream.set_nodelay(true);
    *lock(active) = Some(stream);
    let _ = wake.send(true);
}

/// Parses the pipeline and makes what goes wrong in it visible: a capture that dies (a failed
/// renegotiation, say) otherwise leaves no trace, frames just stop, and the client keeps
/// reconnecting to a stream that sends nothing.
fn launch(description: &str) -> Result<gstreamer::Pipeline, DaemonError> {
    gstreamer::init()
        .map_err(|e| DaemonError::other(format!("Failed to init GStreamer: {}", e)))?;
    tracing::info!("Launching GStreamer Screencast Pipeline: {}", description);
    let pipeline = gstreamer::parse::launch(description)
        .map_err(|e| DaemonError::other(format!("Failed to parse pipeline: {}", e)))?
        .dynamic_cast::<gstreamer::Pipeline>()
        .map_err(|_| DaemonError::other("Element is not a Pipeline"))?;
    if let Some(bus) = pipeline.bus() {
        bus.set_sync_handler(|_, message| {
            match message.view() {
                gstreamer::MessageView::Error(e) => {
                    tracing::error!("Capture pipeline failed: {} ({:?})", e.error(), e.debug())
                }
                gstreamer::MessageView::Warning(w) => {
                    tracing::warn!("Capture pipeline: {} ({:?})", w.error(), w.debug())
                }
                _ => {}
            }
            gstreamer::BusSyncReply::Drop
        });
    }
    Ok(pipeline)
}

/// Accepts the clients of the video on a thread of its own, until `stop` is set. A client that
/// starts with the token becomes the one the video goes to.
fn serve_clients(
    listener: TcpListener,
    token: Token,
    client: Arc<Mutex<Option<TcpStream>>>,
    wake: tokio::sync::mpsc::UnboundedSender<bool>,
    stop: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        while !stop.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((stream, addr)) => {
                    let active = client.clone();
                    let wake = wake.clone();
                    verify_then(&token, stream, move |stream| {
                        tracing::info!("Video stream client connected from {}", addr);
                        take_client(&active, stream, &wake);
                    });
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(std::time::Duration::from_millis(20));
                }
                Err(e) => {
                    tracing::warn!("TCP listener error: {}", e);
                    thread::sleep(std::time::Duration::from_millis(100));
                }
            }
        }
    });
}

/// Sets the pipeline playing, and says what went wrong in it if it can't.
fn play(pipeline: &gstreamer::Pipeline) -> Result<(), DaemonError> {
    let Err(e) = pipeline.set_state(gstreamer::State::Playing) else {
        return Ok(());
    };
    let failure = pipeline
        .bus()
        .and_then(|bus| bus.pop_filtered(&[gstreamer::MessageType::Error]))
        .and_then(|msg| match msg.view() {
            gstreamer::MessageView::Error(err) => Some(format!(
                "GStreamer Error from {}: {} ({:?})",
                err.src().map(|s| s.name().to_string()).unwrap_or_default(),
                err.error(),
                err.debug()
            )),
            _ => None,
        });
    let _ = pipeline.set_state(gstreamer::State::Null);
    match failure {
        Some(message) => {
            tracing::error!("{}", message);
            Err(DaemonError::other(message))
        }
        None => Err(DaemonError::other(format!(
            "Failed to set pipeline to Playing: {}",
            e
        ))),
    }
}

/// Takes the encoded frames as the pipeline makes them and sends them to the client, as the link
/// allows: it drops frames it can't carry, and tunes the encoder's bitrate to the link.
struct FrameSender {
    gate: FrameGate,
    bitrate: Bitrate,
    encoder: Option<gstreamer::Element>,
    /// What the encoder's bitrate property counts, per kbit/s.
    units: u32,
    congestion: SharedCongestion,
    /// Set when the capture starts again after a pause, so the video waits for a key frame.
    resumed: Arc<AtomicBool>,
    client: Arc<Mutex<Option<TcpStream>>>,
}

impl FrameSender {
    /// The video is encoded at what the link can carry, up to the most the app asks for.
    fn new(
        pipeline: &gstreamer::Pipeline,
        congestion: SharedCongestion,
        resumed: Arc<AtomicBool>,
        client: Arc<Mutex<Option<TcpStream>>>,
    ) -> Self {
        let encoder = pipeline.by_name("enc");
        let units = encoder
            .as_ref()
            .and_then(|e| e.factory())
            .map_or(1, |f| bitrate::units_per_kbps(f.name().as_str()));
        Self {
            gate: FrameGate::default(),
            bitrate: Bitrate::new(),
            encoder,
            units,
            congestion,
            resumed,
            client,
        }
    }

    fn send_next(
        &mut self,
        appsink: &AppSink,
    ) -> Result<gstreamer::FlowSuccess, gstreamer::FlowError> {
        let sample = appsink
            .pull_sample()
            .map_err(|_| gstreamer::FlowError::Error)?;
        let buffer = sample.buffer().ok_or(gstreamer::FlowError::Error)?;
        // A link that cannot keep up gets fewer frames, not later ones.
        let is_key = !buffer.flags().contains(gstreamer::BufferFlags::DELTA_UNIT);
        let congested = self.congestion.is_congested();
        let now = std::time::Instant::now();
        if self.resumed.swap(false, Ordering::SeqCst) {
            self.gate.wait_for_key(now);
        }
        if let (Some(kbps), Some(encoder)) = (self.bitrate.update(congested, now), &self.encoder) {
            tracing::debug!("Video bitrate now {kbps} kbit/s");
            encoder.set_property_from_str("bitrate", &(kbps * self.units).to_string());
        }
        match self.gate.judge(congested, is_key, now) {
            Verdict::Send => {}
            Verdict::Drop {
                ask_for_key_frame: ask,
            } => {
                if ask {
                    ask_for_key_frame(appsink.upcast_ref());
                }
                return Ok(gstreamer::FlowSuccess::Ok);
            }
        }
        let map = buffer
            .map_readable()
            .map_err(|_| gstreamer::FlowError::Error)?;
        self.write(map.as_slice());
        Ok(gstreamer::FlowSuccess::Ok)
    }

    /// Writes one frame, with its length in front, to the client, if there is one and it is not
    /// busy being replaced. A client that can't be written to is let go.
    fn write(&self, frame: &[u8]) {
        let Ok(mut guard) = self.client.try_lock() else {
            return;
        };
        if let Some(stream) = guard.as_mut() {
            let len_bytes = (frame.len() as u32).to_be_bytes();
            if stream.write_all(&len_bytes).is_err()
                || stream.write_all(frame).is_err()
                || stream.flush().is_err()
            {
                tracing::warn!("Failed to write frame to video TCP stream; client disconnected");
                *guard = None;
            }
        }
    }
}

/// A hold on the running capture, to pause it and start it again from another task.
///
/// Pausing closes a valve right after the capture instead of changing the pipeline's state: the
/// frames are dropped before they are converted and encoded, which is where the cost is, and
/// nothing has to be stopped and started again. Pausing the pipeline itself could not be undone
/// with a live PipeWire source and a hardware encoder: it failed to change its state back.
#[derive(Clone)]
pub struct CaptureHandle {
    valve: gstreamer::Element,
    sink: gstreamer::Element,
    resumed: Arc<AtomicBool>,
}

impl CaptureHandle {
    /// Stops encoding. Nothing is sent until [`CaptureHandle::resume`].
    pub fn pause(&self) {
        self.valve.set_property("drop", true);
    }

    /// Encodes again. The video restarts from a key frame, as the frames before the pause are
    /// no use to the device.
    pub fn resume(&self) {
        self.resumed.store(true, Ordering::SeqCst);
        self.valve.set_property("drop", false);
        ask_for_key_frame(&self.sink);
    }
}

impl ScreencastPipeline {
    /// Creates a pipeline that will encode frames of `width` x `height`.
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pipeline: None,
            stop_signal: None,
            sink: None,
            resumed: Arc::default(),
        }
    }

    /// A hold on the running capture, once it has started.
    pub fn handle(&self) -> Option<CaptureHandle> {
        Some(CaptureHandle {
            valve: self.pipeline.as_ref()?.by_name("gate")?,
            sink: self.sink.clone()?,
            resumed: self.resumed.clone(),
        })
    }

    /// Builds `key=value` property assignments for only the properties `element_name` actually
    /// exposes, so a hardcoded property list doesn't break against older/newer plugin builds
    /// that don't support every property.
    fn supported_properties(element_name: &str, desired: &[(&str, &str)]) -> String {
        let Ok(element) = gstreamer::ElementFactory::make(element_name).build() else {
            return String::new();
        };
        desired
            .iter()
            .filter(|(key, _)| element.has_property(key))
            .map(|(key, value)| format!("{}={}", key, value))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The name of the H.264 encoder that will be used, the same one `detect_encoder_pipeline_string`
    /// picks, for reports.
    pub fn preferred_encoder() -> &'static str {
        let _ = gstreamer::init();
        ["nvh264enc", "vah264enc", "vaapih264enc", "x264enc"]
            .into_iter()
            .find(|name| gstreamer::ElementFactory::find(name).is_some())
            .unwrap_or("openh264enc")
    }

    /// Auto-detects and returns configured H.264 encoder string with zero-latency parameters.
    ///
    /// A hardware encoder is preferred when GStreamer has one; x264 is the software fallback.
    fn detect_encoder_pipeline_string() -> String {
        let max = bitrate::MAX_KBPS.to_string();
        let max_bps = (bitrate::MAX_KBPS * 1000).to_string();
        if gstreamer::ElementFactory::find("nvh264enc").is_some() {
            tracing::info!("Selected NVIDIA NVENC Hardware Encoder (nvh264enc) [Zero Latency]");
            let props = Self::supported_properties(
                "nvh264enc",
                &[
                    ("zerolatency", "true"),
                    ("tune", "ultra-low-latency"),
                    ("rc-mode", "cbr"),
                    ("bitrate", max.as_str()),
                    ("gop-size", "30"),
                    ("bframes", "0"),
                ],
            );
            format!("nvh264enc name=enc {}", props)
        } else if gstreamer::ElementFactory::find("vah264enc").is_some() {
            tracing::info!("Selected VA-API Hardware Encoder (vah264enc)");
            let props = Self::supported_properties(
                "vah264enc",
                &[
                    ("rate-control", "cbr"),
                    ("bitrate", max.as_str()),
                    ("gop-size", "30"),
                    ("bframes", "0"),
                ],
            );
            format!("vah264enc name=enc {}", props)
        } else if gstreamer::ElementFactory::find("vaapih264enc").is_some() {
            tracing::info!("Selected VA-API Hardware Encoder (vaapih264enc)");
            let props = Self::supported_properties(
                "vaapih264enc",
                &[
                    ("rate-control", "cbr"),
                    ("bitrate", max.as_str()),
                    ("keyframe-period", "30"),
                ],
            );
            format!("vaapih264enc name=enc {}", props)
        } else if gstreamer::ElementFactory::find("x264enc").is_some() {
            tracing::info!("Selected x264 Software Encoder (x264enc) [Zero Latency]");
            let props = Self::supported_properties(
                "x264enc",
                &[
                    ("tune", "zerolatency"),
                    ("speed-preset", "ultrafast"),
                    ("bitrate", max.as_str()),
                    ("key-int-max", "30"),
                    ("bframes", "0"),
                    ("threads", "4"),
                    ("sync-lookahead", "0"),
                    ("rc-lookahead", "0"),
                ],
            );
            format!("x264enc name=enc {}", props)
        } else {
            tracing::info!("Selected OpenH264 Software Encoder (openh264enc)");
            let props = Self::supported_properties(
                "openh264enc",
                &[("gop-size", "30"), ("bitrate", max_bps.as_str())],
            );
            format!("openh264enc name=enc {}", props)
        }
    }

    /// Constructs GStreamer pipeline string for PipeWire src -> H.264 enc -> AppSink.
    pub fn build_pipeline_desc(&self, node_id: Option<u32>, fd: Option<i32>) -> String {
        let encoder_str = Self::detect_encoder_pipeline_string();
        // keepalive-time resends the last buffer periodically so a static (damage-driven,
        // "on demand") screencast source doesn't stall the pipeline.
        let keepalive = 16;
        // provide-clock=false keeps the pipeline on the system clock. The clock pipewiresrc offers
        // stops and then lags behind when the stream renegotiates (a scale change of the virtual
        // monitor, for one). The source then holds every buffer back, the compositor runs out of
        // them and no more frames arrive.
        let src = match (fd, node_id) {
            (Some(fd_val), Some(id)) => format!(
                "pipewiresrc provide-clock=false do-timestamp=true always-copy=true keepalive-time={} fd={} path={}",
                keepalive, fd_val, id
            ),
            (Some(fd_val), None) => format!(
                "pipewiresrc provide-clock=false do-timestamp=true always-copy=true keepalive-time={} fd={}",
                keepalive, fd_val
            ),
            (None, Some(id)) => format!(
                "pipewiresrc provide-clock=false do-timestamp=true always-copy=true keepalive-time={} path={}",
                keepalive, id
            ),
            (None, None) => {
                format!(
                    "pipewiresrc provide-clock=false do-timestamp=true always-copy=true keepalive-time={}",
                    keepalive
                )
            }
        };
        // Square pixels make videoscale pad a source of another shape (mirroring a 16:9
        // screen onto a 16:10 tablet) with black bars instead of stretching it.
        let caps = format!(
            "video/x-raw,width={},height={},pixel-aspect-ratio=1/1",
            self.width, self.height
        );
        // No framerate constraint anywhere in this pipeline: the portal's screencast node is
        // damage-driven (its actual framerate is 0/1, "on demand"). pipewiresrc negotiates by
        // querying the *entire* downstream chain's caps transitively, so a fixed framerate
        // constraint anywhere - even several elements downstream, after videoconvert/videoscale
        // - still fails negotiation outright ("stream error: no more input formats"), because
        // PipeWire can't resolve a fixed clocked rate against a node that only ever offers
        // 0/1. Confirmed by two separate real failed runs. do-timestamp=true stamps real
        // wall-clock PTS on each buffer regardless of the nominal declared rate.
        //
        // The plain (no memory-feature) "video/x-raw" caps right after pipewiresrc rule out
        // DMA-BUF for this negotiation, forcing system-memory buffers. DMA-BUF modifier
        // negotiation between the compositor and this process can silently produce black frames
        // instead of an error when their graphics stacks differ. System memory has no such
        // dependency, at the cost of an extra copy that videoconvert would need to do anyway.
        // Different H.264 encoder elements default to different NAL framings: nvh264enc/
        // vah264enc emit Annex-B (start-code-delimited), but x264enc (the software fallback
        // used when there is no hardware encoder) defaults to AVC
        // (length-prefixed) instead. The Android client's MediaCodec decoder is fed this
        // stream directly and only understands Annex-B, so without forcing the format here,
        // switching encoders silently swaps the wire format and the client can't decode a
        // single frame - it just never renders anything, with no error on either side.
        //
        // Likewise, x264enc auto-negotiates its H.264 *profile* from whatever pixel format
        // videoconvert hands it, which can land on High 4:4:4 Predictive (profile_idc 244) -
        // a profile almost no Android hardware MediaCodec decoder implements. nvh264enc
        // defaults to Baseline (profile_idc 66, universally supported), so this only bites
        // the software-encoder fallback. Forcing baseline here costs negligible
        // quality at this bitrate/resolution and guarantees the client can always decode it.
        format!(
            "{} ! video/x-raw ! valve name=gate ! queue max-size-buffers=1 max-size-bytes=0 max-size-time=0 leaky=downstream ! videoconvert n-threads=4 ! videoscale ! {} ! queue max-size-buffers=1 max-size-bytes=0 max-size-time=0 leaky=downstream ! {} ! video/x-h264,profile=baseline ! h264parse config-interval=1 ! video/x-h264,stream-format=byte-stream,alignment=au ! appsink name=sink sync=false max-buffers=1 drop=true",
            src, caps, encoder_str
        )
    }

    /// Launches the GStreamer pipeline and binds local TCP socket listener for video stream delivery.
    /// Only a connection that starts with `token` receives the video.
    pub fn start(
        &mut self,
        port: u16,
        node_id: Option<u32>,
        fd: Option<i32>,
        token: Token,
        congestion: SharedCongestion,
        wake: tokio::sync::mpsc::UnboundedSender<bool>,
    ) -> Result<(), DaemonError> {
        let pipeline = launch(&self.build_pipeline_desc(node_id, fd))?;
        let appsink = pipeline
            .by_name("sink")
            .ok_or_else(|| DaemonError::other("Failed to find appsink element"))?
            .dynamic_cast::<AppSink>()
            .map_err(|_| DaemonError::other("Element 'sink' is not an AppSink"))?;

        let client: Arc<Mutex<Option<TcpStream>>> = Arc::default();
        let stop_signal = Arc::new(AtomicBool::new(false));
        let listener = TcpListener::bind(format!("127.0.0.1:{}", port))?;
        listener.set_nonblocking(true)?;
        serve_clients(listener, token, client.clone(), wake, stop_signal.clone());

        let sink_element: gstreamer::Element = appsink.clone().upcast();
        let mut sender = FrameSender::new(&pipeline, congestion, self.resumed.clone(), client);
        appsink.set_callbacks(
            AppSinkCallbacks::builder()
                .new_sample(move |appsink| sender.send_next(appsink))
                .build(),
        );

        play(&pipeline)?;
        self.sink = Some(sink_element);
        self.pipeline = Some(pipeline);
        self.stop_signal = Some(stop_signal);
        Ok(())
    }

    /// Stops the GStreamer pipeline and releases all video buffers and TCP socket resources.
    pub fn stop(&mut self) {
        if let Some(signal) = self.stop_signal.take() {
            signal.store(true, Ordering::SeqCst);
        }
        if let Some(pipeline) = self.pipeline.take() {
            tracing::info!("Stopping Screencast Pipeline");
            let _ = pipeline.set_state(gstreamer::State::Null);
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn init_gst() {
        let _ = gstreamer::init();
    }

    #[test]
    fn supported_properties_filters_to_what_the_element_exposes() {
        init_gst();
        // "identity" is a core GStreamer element guaranteed to exist and to expose "silent"
        // (a bool property) but not a made-up property name.
        let props = ScreencastPipeline::supported_properties(
            "identity",
            &[("silent", "true"), ("not-a-real-property", "42")],
        );
        assert!(
            props.contains("silent=true"),
            "expected a supported property to be kept, got: {props}"
        );
        assert!(
            !props.contains("not-a-real-property"),
            "expected an unsupported property to be filtered out, got: {props}"
        );
    }

    #[test]
    fn supported_properties_empty_for_nonexistent_element() {
        init_gst();
        let props = ScreencastPipeline::supported_properties(
            "this-element-does-not-exist",
            &[("foo", "bar")],
        );
        assert_eq!(props, "");
    }

    #[test]
    fn build_pipeline_desc_includes_node_id_and_fd_in_source() {
        init_gst();
        let pipeline = ScreencastPipeline::new(1920, 1080);
        let desc = pipeline.build_pipeline_desc(Some(42), Some(7));
        assert!(desc.contains("fd=7"), "missing fd in: {desc}");
        assert!(desc.contains("path=42"), "missing node_id path in: {desc}");
    }

    #[test]
    fn build_pipeline_desc_omits_fd_and_path_when_absent() {
        init_gst();
        let pipeline = ScreencastPipeline::new(2560, 1600);
        let desc = pipeline.build_pipeline_desc(None, None);
        assert!(!desc.contains("fd="), "unexpected fd in: {desc}");
        assert!(!desc.contains("path="), "unexpected path in: {desc}");
    }

    /// Issue #24: after a renegotiation (a scale change on the virtual monitor) the clock that
    /// `pipewiresrc` provides stalls and the pipeline stops pulling buffers. Whatever mix of fd and
    /// node the source is given, the pipeline must stay on the system clock.
    #[test]
    fn build_pipeline_desc_never_uses_the_pipewire_clock() {
        init_gst();
        let pipeline = ScreencastPipeline::new(2560, 1600);
        for (node, fd) in [
            (Some(42), Some(7)),
            (Some(42), None),
            (None, Some(7)),
            (None, None),
        ] {
            let desc = pipeline.build_pipeline_desc(node, fd);
            let source = desc.split('!').next().unwrap_or_default();
            assert!(
                source.starts_with("pipewiresrc") && source.contains("provide-clock=false"),
                "the source must not provide a clock (node {node:?}, fd {fd:?}): {desc}"
            );
        }
    }

    #[test]
    fn build_pipeline_desc_has_no_fixed_framerate_constraint() {
        init_gst();
        // Regression guard: a fixed framerate anywhere in this pipeline breaks caps negotiation
        // against the portal's damage-driven (0/1) screencast node - see the long comment on
        // `build_pipeline_desc` for the two confirmed failure modes this avoids.
        let pipeline = ScreencastPipeline::new(2560, 1600);
        let desc = pipeline.build_pipeline_desc(None, None);
        assert!(
            !desc.contains("framerate="),
            "pipeline must never pin a framerate: {desc}"
        );
    }

    #[test]
    fn build_pipeline_desc_forces_annex_b_baseline_h264() {
        init_gst();
        // Regression guard: the Android client's MediaCodec decoder only understands Annex-B,
        // baseline-profile H.264 - see the long comment on `build_pipeline_desc` for why this
        // silently breaks decoding (no error either side) if it regresses.
        let pipeline = ScreencastPipeline::new(2560, 1600);
        let desc = pipeline.build_pipeline_desc(None, None);
        assert!(
            desc.contains("profile=baseline"),
            "missing baseline profile: {desc}"
        );
        assert!(
            desc.contains("stream-format=byte-stream"),
            "missing Annex-B stream format: {desc}"
        );
    }

    #[test]
    fn build_pipeline_desc_matches_configured_resolution() {
        init_gst();
        let pipeline = ScreencastPipeline::new(2560, 1600);
        let desc = pipeline.build_pipeline_desc(None, None);
        assert!(desc.contains("width=2560"));
        assert!(desc.contains("height=1600"));
        assert!(desc.contains("pixel-aspect-ratio=1/1"));
    }
    #[test]
    fn the_reported_encoder_is_the_one_the_pipeline_uses() {
        let pipeline = ScreencastPipeline::detect_encoder_pipeline_string();
        assert_eq!(
            pipeline.split_whitespace().next(),
            Some(ScreencastPipeline::preferred_encoder())
        );
    }

    #[test]
    fn the_encoder_is_named_so_its_bitrate_can_follow_the_link() {
        init_gst();
        let desc = ScreencastPipeline::new(1920, 1200).build_pipeline_desc(Some(1), None);
        assert!(
            desc.contains(" name=enc "),
            "the encoder has no name: {desc}"
        );

        // Which properties the encoder gets depends on what the machine can actually make: an
        // encoder that is installed but cannot be created (a missing library) exposes none, and
        // so is given none.
        let encoder = ScreencastPipeline::detect_encoder_pipeline_string();
        let factory = encoder.split_whitespace().next().unwrap().to_string();
        let exposes_bitrate = gstreamer::ElementFactory::make(&factory)
            .build()
            .is_ok_and(|element| element.has_property("bitrate"));
        if exposes_bitrate {
            let max = crate::daemon::bitrate::MAX_KBPS;
            let units = crate::daemon::bitrate::units_per_kbps(&factory);
            assert!(
                desc.contains(&format!("bitrate={}", max * units)),
                "the encoder does not start at the most: {desc}"
            );
        }
    }

    /// Runs the part of the capture pipeline from the valve on, with `encoder` and a test source,
    /// and checks that pausing stops the frames and resuming restarts them from a key frame.
    /// Returns `false` when the machine cannot make that encoder.
    fn pauses_and_resumes_with(encoder: &str) -> bool {
        use gstreamer::prelude::*;
        init_gst();
        let desc = format!(
            "videotestsrc is-live=true ! video/x-raw,width=320,height=240,framerate=30/1 ! \
             valve name=gate ! videoconvert ! {encoder} ! video/x-h264,profile=baseline ! \
             h264parse config-interval=1 ! video/x-h264,stream-format=byte-stream,alignment=au ! \
             appsink name=sink sync=false max-buffers=1 drop=true"
        );
        let Ok(pipeline) = gstreamer::parse::launch(&desc) else {
            return false;
        };
        let pipeline = pipeline.downcast::<gstreamer::Pipeline>().unwrap();
        let sink = pipeline.by_name("sink").unwrap();
        let appsink = sink
            .clone()
            .dynamic_cast::<gstreamer_app::AppSink>()
            .unwrap();
        let handle = CaptureHandle {
            valve: pipeline.by_name("gate").unwrap(),
            sink,
            resumed: Arc::default(),
        };
        if pipeline.set_state(gstreamer::State::Playing).is_err() {
            return false;
        }
        let second = gstreamer::ClockTime::from_seconds(1);
        if appsink.try_pull_sample(second * 5).is_none() {
            let _ = pipeline.set_state(gstreamer::State::Null);
            return false;
        }

        handle.pause();
        // Whatever was already on its way is let through, then nothing more comes.
        while appsink
            .try_pull_sample(gstreamer::ClockTime::from_mseconds(300))
            .is_some()
        {}
        assert!(
            appsink
                .try_pull_sample(gstreamer::ClockTime::from_mseconds(700))
                .is_none(),
            "frames kept coming while paused ({encoder})"
        );
        assert!(!handle.resumed.load(Ordering::SeqCst));

        handle.resume();
        assert!(handle.resumed.load(Ordering::SeqCst));
        let mut key_frame = false;
        let mut frames = 0;
        // The key frame is asked for at the same time, so it is among the first to come.
        while frames < 30 {
            let Some(sample) = appsink.try_pull_sample(second * 5) else {
                break;
            };
            frames += 1;
            if !sample
                .buffer()
                .unwrap()
                .flags()
                .contains(gstreamer::BufferFlags::DELTA_UNIT)
            {
                key_frame = true;
                break;
            }
        }
        // A second round, the way a screen that is looked away from again and again behaves.
        handle.pause();
        handle.resume();
        let after_second = appsink.try_pull_sample(second * 5).is_some();
        pipeline.set_state(gstreamer::State::Null).unwrap();
        assert!(frames > 0, "no frames after resuming ({encoder})");
        assert!(key_frame, "no key frame after resuming ({encoder})");
        assert!(after_second, "no frames after a second pause ({encoder})");
        true
    }

    #[test]
    fn pausing_stops_the_frames_and_resuming_starts_them_from_a_key_frame() {
        init_gst();
        if gstreamer::ElementFactory::find("x264enc").is_none()
            || gstreamer::ElementFactory::find("videotestsrc").is_none()
        {
            eprintln!("skipped: x264 or the test source is missing");
            return;
        }
        assert!(pauses_and_resumes_with(
            "x264enc tune=zerolatency key-int-max=10000 bframes=0"
        ));
    }

    /// The encoder the app itself picks on this machine, hardware ones included: pausing the
    /// pipeline itself failed to resume with NVENC.
    #[test]
    fn pausing_and_resuming_works_with_the_encoder_the_app_picks() {
        init_gst();
        if gstreamer::ElementFactory::find("videotestsrc").is_none() {
            eprintln!("skipped: the test source is missing");
            return;
        }
        let encoder = ScreencastPipeline::detect_encoder_pipeline_string();
        if !pauses_and_resumes_with(&encoder) {
            eprintln!("skipped: this machine cannot make the encoder ({encoder})");
        }
    }

    #[test]
    fn the_capture_has_a_valve_to_pause_it_with() {
        init_gst();
        let desc = ScreencastPipeline::new(1920, 1200).build_pipeline_desc(Some(1), None);
        assert!(desc.contains("valve name=gate"), "no valve in: {desc}");
        // Dropped before anything is converted or encoded.
        let valve = desc.find("valve name=gate").unwrap();
        assert!(valve < desc.find("videoconvert").unwrap());
        assert!(valve < desc.find("name=enc").unwrap());
    }

    #[test]
    fn a_new_video_client_replaces_the_old_one_and_wakes_the_capture() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (wake, mut woken) = tokio::sync::mpsc::unbounded_channel();
        let active = Mutex::new(None);

        let _first_client = std::net::TcpStream::connect(addr).unwrap();
        let (first, _) = listener.accept().unwrap();
        take_client(&active, first, &wake);
        assert!(active.lock().unwrap().is_some());
        assert_eq!(woken.try_recv().ok(), Some(true));

        let _second_client = std::net::TcpStream::connect(addr).unwrap();
        let (second, _) = listener.accept().unwrap();
        let second_peer = second.peer_addr().unwrap();
        take_client(&active, second, &wake);
        assert_eq!(
            active
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .peer_addr()
                .unwrap(),
            second_peer
        );
        assert_eq!(woken.try_recv().ok(), Some(true));
    }
}
