//! The camera's picture on this side: what the device sends is decoded, turned upright and fitted
//! to a fixed size, and published as a camera other programs can pick.
//!
//! The work is in two parts, and they live for different lengths of time. The [`Publisher`] makes
//! the camera and lasts as long as the camera is switched on: it hands out a picture at a steady
//! 30 a second, the latest one the device sent, or black when none has come for a moment. The
//! programs using the camera therefore never see it stop or change size, however the device's
//! link behaves. A [`Decoding`] lasts as long as one connection of the device and feeds the
//! publisher; when the connection ends and a new one begins it is simply made again.

use crate::daemon::sync::lock;
use crate::daemon::DaemonError;
use gstreamer::prelude::*;
use gstreamer_app::{AppSink, AppSinkCallbacks, AppSrc};
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(test)]
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// The size of the picture programs get, whatever the device sends. It is fixed so that turning
/// the device does not change it: a picture that does not fill it gets black borders.
pub const WIDTH: u32 = 1280;
pub const HEIGHT: u32 = 720;
/// Pictures a second.
pub const FPS: u32 = 30;

/// How long the latest picture is shown with nothing new, before the camera shows black.
const STALE_AFTER: Duration = Duration::from_millis(700);
/// The most coded video waiting for the decoder before frames are dropped: a decoder that cannot
/// keep up must not make the delay grow.
const MAX_WAITING_BYTES: u64 = 1 << 20;

/// The H.264 decoders to look for, in order. Software first: at this size every computer
/// decodes it without trouble, and a hardware decoder is one more driver that can misbehave.
const DECODERS: [&str; 4] = ["avdec_h264", "openh264dec", "vah264dec", "nvh264dec"];

/// The decoder that will be used, if there is one.
pub fn decoder() -> Option<&'static str> {
    let _ = gstreamer::init();
    DECODERS
        .into_iter()
        .find(|name| gstreamer::ElementFactory::find(name).is_some())
}

/// One picture as it is handed on: shared, so that showing it again costs nothing.
#[derive(Clone)]
struct Picture(Arc<Vec<u8>>);

impl AsRef<[u8]> for Picture {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

impl Picture {
    /// The size of a picture of [`WIDTH`] by [`HEIGHT`] in I420.
    const SIZE: usize = (WIDTH * HEIGHT * 3 / 2) as usize;

    /// Black as I420 takes it: the luma of black is 16, the chroma planes are neutral.
    fn black() -> Self {
        let mut data = vec![128u8; Self::SIZE];
        data[..(WIDTH * HEIGHT) as usize].fill(16);
        Picture(Arc::new(data))
    }
}

/// Where the camera's pictures go.
pub enum Output {
    /// A camera in PipeWire with this name, which programs can choose.
    PipeWire {
        node_name: String,
        description: String,
    },
    /// Handed to whoever is listening, for the tests.
    #[cfg(test)]
    Tap(Sender<Vec<u8>>),
}

type Latest = Arc<Mutex<Option<(Instant, Picture)>>>;

/// The camera: hands out a picture 30 times a second for as long as it lasts.
pub struct Publisher {
    pipeline: gstreamer::Pipeline,
    latest: Latest,
    stop: Arc<AtomicBool>,
    ticker: Option<JoinHandle<()>>,
}

impl Publisher {
    /// Makes the camera. It exists, and shows black, from now until it is dropped.
    pub fn start(output: Output) -> Result<Arc<Self>, DaemonError> {
        let failed = |what: &str, e: &dyn std::fmt::Display| {
            DaemonError::other(format!("The camera could not be made ({what}): {e}"))
        };
        gstreamer::init().map_err(|e| failed("GStreamer", &e))?;
        let tail: &str = match &output {
            // What the camera offers is as fixed as a real webcam's modes: one size at one rate,
            // in the format webcams give most. Left open, it would offer every size. It is YUY2
            // and not I420 because Chrome's camera service crashes on the I420 buffers of a
            // PipeWire camera, while YUY2 is what it expects from a webcam.
            Output::PipeWire { .. } => &format!(
                "videoconvert ! video/x-raw,format=YUY2,width={WIDTH},\
                 height={HEIGHT},framerate={FPS}/1 ! pipewiresink name=sink"
            ),
            #[cfg(test)]
            Output::Tap(_) => "appsink name=tap sync=false",
        };
        let pipeline = gstreamer::parse::launch(&format!("appsrc name=out ! {tail}"))
            .map_err(|e| failed("the pipeline; is gstreamer1.0-pipewire installed?", &e))?
            .downcast::<gstreamer::Pipeline>()
            .map_err(|_| failed("the pipeline", &"not a pipeline"))?;

        let appsrc = pipeline
            .by_name("out")
            .and_then(|e| e.downcast::<AppSrc>().ok())
            .ok_or_else(|| failed("the source", &"missing"))?;
        appsrc.set_caps(Some(
            &gstreamer::Caps::builder("video/x-raw")
                .field("format", "I420")
                .field("width", WIDTH as i32)
                .field("height", HEIGHT as i32)
                .field("framerate", gstreamer::Fraction::new(FPS as i32, 1))
                .build(),
        ));
        appsrc.set_format(gstreamer::Format::Time);
        appsrc.set_is_live(true);
        appsrc.set_do_timestamp(true);
        // A picture is pushed 30 times a second whether anything takes it or not, and an app
        // source holds without limit what is not taken unless it is told otherwise. With nobody
        // using the camera, the pictures piled up at about 40 MB a second until the computer
        // had no memory left. A camera that is not being read drops what it cannot hand on.
        appsrc.set_property_from_str("leaky-type", "downstream");
        appsrc.set_property_from_str("max-buffers", "3");

        match &output {
            Output::PipeWire {
                node_name,
                description,
            } => {
                let sink = pipeline
                    .by_name("sink")
                    .ok_or_else(|| failed("the sink", &"missing"))?;
                sink.set_property_from_str("mode", "provide");
                sink.set_property(
                    "stream-properties",
                    gstreamer::Structure::builder("props")
                        .field("media.class", "Video/Source")
                        .field("media.role", "Camera")
                        .field("node.name", node_name.as_str())
                        .field("node.description", description.as_str())
                        .build(),
                );
            }
            #[cfg(test)]
            Output::Tap(tx) => {
                let tx = tx.clone();
                let tap = pipeline
                    .by_name("tap")
                    .and_then(|e| e.downcast::<AppSink>().ok())
                    .ok_or_else(|| failed("the tap", &"missing"))?;
                tap.set_callbacks(
                    AppSinkCallbacks::builder()
                        .new_sample(move |sink| {
                            let sample = sink
                                .pull_sample()
                                .map_err(|_| gstreamer::FlowError::Error)?;
                            let buffer = sample.buffer().ok_or(gstreamer::FlowError::Error)?;
                            let map = buffer
                                .map_readable()
                                .map_err(|_| gstreamer::FlowError::Error)?;
                            let _ = tx.send(map.as_slice().to_vec());
                            Ok(gstreamer::FlowSuccess::Ok)
                        })
                        .build(),
                );
            }
        }

        pipeline
            .set_state(gstreamer::State::Playing)
            .map_err(|e| failed("starting it", &e))?;

        let latest: Latest = Arc::default();
        let stop = Arc::new(AtomicBool::new(false));
        let ticker = {
            let (latest, stop) = (latest.clone(), stop.clone());
            thread::spawn(move || tick(appsrc, latest, stop))
        };
        Ok(Arc::new(Self {
            pipeline,
            latest,
            stop,
            ticker: Some(ticker),
        }))
    }

    /// Hands on a decoded picture: it is what the camera shows until the next one.
    fn show(&self, data: Vec<u8>) {
        *lock(&self.latest) = Some((Instant::now(), Picture(Arc::new(data))));
    }
}

impl Drop for Publisher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(ticker) = self.ticker.take() {
            let _ = ticker.join();
        }
        let _ = self.pipeline.set_state(gstreamer::State::Null);
    }
}

/// Pushes a picture every 1/30 s: the latest, or black if there has been none for a moment.
fn tick(appsrc: AppSrc, latest: Latest, stop: Arc<AtomicBool>) {
    let black = Picture::black();
    let period = Duration::from_micros(1_000_000 / u64::from(FPS));
    let mut next = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        let now = Instant::now();
        if next > now {
            thread::sleep(next - now);
        }
        next += period;
        // After a long stall, carry on from now instead of pushing a burst to catch up.
        if next + period < Instant::now() {
            next = Instant::now() + period;
        }
        let picture = match &*lock(&latest) {
            Some((at, picture)) if at.elapsed() < STALE_AFTER => picture.clone(),
            _ => black.clone(),
        };
        if appsrc
            .push_buffer(gstreamer::Buffer::from_slice(picture))
            .is_err()
        {
            break;
        }
    }
}

/// The name `videoflip` gives to turning a picture this many degrees clockwise.
fn flip_direction(degrees: u16) -> &'static str {
    match degrees % 360 {
        90 => "90r",
        180 => "180",
        270 => "90l",
        _ => "identity",
    }
}

/// One connection's worth of decoding: what the device sends comes in, upright pictures go to
/// the camera.
pub struct Decoding {
    pipeline: gstreamer::Pipeline,
    src: AppSrc,
    flip: gstreamer::Element,
    /// Set when frames were dropped: what follows is no good until a key frame.
    needs_key: bool,
}

impl Decoding {
    pub fn start(publisher: Arc<Publisher>) -> Result<Self, DaemonError> {
        let failed = |e: &dyn std::fmt::Display| {
            DaemonError::other(format!("The camera's video could not be decoded: {e}"))
        };
        let decoder = decoder().ok_or_else(|| {
            failed(&"there is no H.264 decoder (install gstreamer1.0-libav or OpenH264)")
        })?;
        let pipeline = gstreamer::parse::launch(&format!(
            "appsrc name=in ! h264parse ! {decoder} name=dec ! videoflip name=flip ! \
             videoconvert ! videoscale add-borders=true ! \
             video/x-raw,format=I420,width={WIDTH},height={HEIGHT},pixel-aspect-ratio=1/1 ! \
             appsink name=out sync=false max-buffers=2 drop=true"
        ))
        .map_err(|e| failed(&e))?
        .downcast::<gstreamer::Pipeline>()
        .map_err(|_| failed(&"not a pipeline"))?;

        let src = pipeline
            .by_name("in")
            .and_then(|e| e.downcast::<AppSrc>().ok())
            .ok_or_else(|| failed(&"no source"))?;
        src.set_caps(Some(
            &gstreamer::Caps::builder("video/x-h264")
                .field("stream-format", "byte-stream")
                .field("alignment", "au")
                .build(),
        ));
        src.set_format(gstreamer::Format::Time);
        src.set_is_live(true);
        src.set_do_timestamp(true);

        // Frame threading holds the picture back by as many frames as there are threads.
        if let Some(dec) = pipeline.by_name("dec") {
            if dec.has_property("max-threads") {
                dec.set_property_from_str("max-threads", "1");
            }
        }
        let flip = pipeline.by_name("flip").ok_or_else(|| failed(&"no flip"))?;

        let sink = pipeline
            .by_name("out")
            .and_then(|e| e.downcast::<AppSink>().ok())
            .ok_or_else(|| failed(&"no sink"))?;
        sink.set_callbacks(
            AppSinkCallbacks::builder()
                .new_sample(move |sink| {
                    let sample = sink
                        .pull_sample()
                        .map_err(|_| gstreamer::FlowError::Error)?;
                    let buffer = sample.buffer().ok_or(gstreamer::FlowError::Error)?;
                    let map = buffer
                        .map_readable()
                        .map_err(|_| gstreamer::FlowError::Error)?;
                    if map.len() == Picture::SIZE {
                        publisher.show(map.as_slice().to_vec());
                    }
                    Ok(gstreamer::FlowSuccess::Ok)
                })
                .build(),
        );
        pipeline
            .set_state(gstreamer::State::Playing)
            .map_err(|e| failed(&e))?;
        Ok(Self {
            pipeline,
            src,
            flip,
            needs_key: false,
        })
    }

    /// Hands a coded frame to the decoder. Never waits: a decoder that is behind loses frames,
    /// and what follows them is skipped until the next key frame, which the device sends often.
    /// Returns whether a key frame is wanted from the device.
    pub fn push(&mut self, key: bool, data: &[u8]) -> bool {
        if self.src.current_level_bytes() > MAX_WAITING_BYTES {
            self.needs_key = true;
        }
        if key {
            self.needs_key = false;
        } else if self.needs_key {
            return true;
        }
        let mut buffer = gstreamer::Buffer::from_slice(data.to_vec());
        if !key {
            if let Some(buffer) = buffer.get_mut() {
                buffer.set_flags(gstreamer::BufferFlags::DELTA_UNIT);
            }
        }
        let _ = self.src.push_buffer(buffer);
        false
    }

    /// Turns the picture so that it is upright: `degrees` clockwise, as the device says.
    pub fn set_rotation(&self, degrees: u16) {
        self.flip
            .set_property_from_str("video-direction", flip_direction(degrees));
    }

    /// Whether the decoder has stopped for good, as it does when what it is given is not video.
    pub fn has_failed(&self) -> bool {
        self.pipeline
            .bus()
            .is_some_and(|bus| bus.pop_filtered(&[gstreamer::MessageType::Error]).is_some())
    }
}

impl Drop for Decoding {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gstreamer::State::Null);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn a_picture_is_turned_by_the_degrees_the_device_gives() {
        assert_eq!(flip_direction(0), "identity");
        assert_eq!(flip_direction(90), "90r");
        assert_eq!(flip_direction(180), "180");
        assert_eq!(flip_direction(270), "90l");
        assert_eq!(flip_direction(360), "identity");
    }

    #[test]
    fn black_is_black_in_i420() {
        let black = Picture::black();
        assert_eq!(black.0.len(), Picture::SIZE);
        assert!(black.0[..(WIDTH * HEIGHT) as usize]
            .iter()
            .all(|&y| y == 16));
        assert!(black.0[(WIDTH * HEIGHT) as usize..]
            .iter()
            .all(|&c| c == 128));
    }

    /// Whether this machine has what the tests below need. They are skipped where it has not.
    fn can_decode() -> bool {
        if gstreamer::init().is_err() || decoder().is_none() {
            eprintln!("skipped: there is no H.264 decoder");
            return false;
        }
        [
            "h264parse",
            "videoflip",
            "videoscale",
            "videoconvert",
            "appsink",
        ]
        .iter()
        .all(|name| gstreamer::ElementFactory::find(name).is_some())
    }

    #[test]
    fn the_camera_shows_black_until_something_comes() {
        if !can_decode() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let publisher = Publisher::start(Output::Tap(tx)).expect("the camera");
        let picture = rx.recv_timeout(Duration::from_secs(3)).expect("a picture");
        assert_eq!(picture.len(), Picture::SIZE);
        assert_eq!(picture[0], 16);
        // And at a steady rate: about 30 a second.
        let start = Instant::now();
        let mut count = 0;
        while start.elapsed() < Duration::from_secs(1) {
            if rx.recv_timeout(Duration::from_millis(200)).is_ok() {
                count += 1;
            }
        }
        assert!((20..=40).contains(&count), "{count} pictures in a second");
        drop(publisher);
    }

    #[test]
    fn the_latest_picture_is_shown_and_black_comes_back_when_it_goes_stale() {
        if !can_decode() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let publisher = Publisher::start(Output::Tap(tx)).expect("the camera");
        publisher.show(vec![77; Picture::SIZE]);
        let saw = |want: u8, within: Duration| {
            let end = Instant::now() + within;
            while Instant::now() < end {
                if let Ok(p) = rx.recv_timeout(Duration::from_millis(100)) {
                    if p[0] == want {
                        return true;
                    }
                }
            }
            false
        };
        assert!(saw(77, Duration::from_secs(1)), "the picture is shown");
        assert!(
            saw(16, Duration::from_secs(3)),
            "black comes back when nothing new arrives"
        );
    }

    /// The memory the program holds right now, in kilobytes.
    fn resident_kb() -> u64 {
        std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|status| {
                status
                    .lines()
                    .find_map(|line| line.strip_prefix("VmRSS:"))
                    .and_then(|rest| rest.split_whitespace().next()?.parse().ok())
            })
            .unwrap_or(0)
    }

    #[test]
    fn a_camera_that_nobody_uses_does_not_keep_the_pictures_it_makes() {
        let running = std::env::var_os("XDG_RUNTIME_DIR")
            .map(|dir| std::path::Path::new(&dir).join("pipewire-0").exists())
            .unwrap_or(false);
        if gstreamer::init().is_err()
            || !running
            || gstreamer::ElementFactory::find("pipewiresink").is_none()
        {
            eprintln!("skipped: there is no PipeWire to publish a camera in");
            return;
        }
        let publisher = Publisher::start(Output::PipeWire {
            node_name: "nib-unused-test".into(),
            description: format!("Nib unused camera {}", std::process::id()),
        })
        .expect("the camera");
        let before = resident_kb();
        // A new picture every 33 ms, as a device that films sends them: 1.4 MB each, so the
        // 150 of five seconds are 200 MB if they are all kept.
        for n in 0..150u32 {
            publisher.show(vec![(n % 200) as u8; Picture::SIZE]);
            thread::sleep(Duration::from_millis(33));
        }
        let grown = resident_kb().saturating_sub(before);
        assert!(
            grown < 60 * 1024,
            "the program grew by {} MB with nobody using the camera",
            grown / 1024
        );
    }
}
