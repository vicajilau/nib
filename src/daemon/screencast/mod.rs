//! The video pipeline: the screen is captured, encoded as H.264 and sent to the device.
//!
//! [`encoder`] describes the pipeline, [`clients`] accepts the device's connection and
//! [`sender`] sends it the frames.

mod clients;
mod encoder;
mod sender;
mod stats;

use crate::daemon::auth::Token;
use crate::daemon::frame_gate::ask_for_key_frame;
use crate::daemon::mux::SharedCongestion;
use crate::daemon::DaemonError;
use clients::serve_clients;
use gstreamer::prelude::*;
use gstreamer_app::{AppSink, AppSinkCallbacks};
use sender::FrameSender;
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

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
}
