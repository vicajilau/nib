//! Decoding the video a computer sends: H.264 in, pictures out.

use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app::{AppSink, AppSrc};
use std::time::Duration;

/// The H.264 decoders to look for, in order. Software first: a hardware decoder is one more driver
/// that can misbehave, and it hands over pictures in memory the converter cannot always read.
const DECODERS: [&str; 2] = ["avdec_h264", "openh264dec"];

/// The most that is wanted from one coded picture: a picture is rejected, not decoded, past this.
pub const MAX_ACCESS_UNIT: usize = 10 * 1024 * 1024;

/// One decoded picture, as 32-bit pixels in the order blue, green, red, alpha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// The decoder that will be used, if there is one.
pub fn decoder_name() -> Option<&'static str> {
    gst::init().ok()?;
    DECODERS
        .into_iter()
        .find(|name| gst::ElementFactory::find(name).is_some())
}

/// A pipeline that turns the computer's access units into pictures.
pub struct Decoder {
    pipeline: gst::Pipeline,
    source: AppSrc,
    sink: AppSink,
}

impl Decoder {
    pub fn new() -> Result<Self, String> {
        let decoder = decoder_name().ok_or("There is no H.264 decoder to show the video with")?;
        let description = format!(
            "appsrc name=source is-live=true format=time do-timestamp=true \
             caps=video/x-h264,stream-format=byte-stream,alignment=au \
             ! h264parse ! {decoder} ! videoconvert \
             ! video/x-raw,format=BGRA \
             ! appsink name=sink sync=false max-buffers=2 drop=true"
        );
        let pipeline = gst::parse::launch(&description)
            .map_err(|e| e.to_string())?
            .downcast::<gst::Pipeline>()
            .map_err(|_| "The decoder is not a pipeline".to_string())?;
        let element = |name: &str| {
            pipeline
                .by_name(name)
                .ok_or_else(|| format!("The decoder has no {name}"))
        };
        let source = element("source")?
            .downcast::<AppSrc>()
            .map_err(|_| "source is not an appsrc".to_string())?;
        let sink = element("sink")?
            .downcast::<AppSink>()
            .map_err(|_| "sink is not an appsink".to_string())?;
        pipeline
            .set_state(gst::State::Playing)
            .map_err(|e| e.to_string())?;
        Ok(Self {
            pipeline,
            source,
            sink,
        })
    }

    /// Hands the decoder one access unit.
    pub fn push(&self, access_unit: &[u8]) -> Result<(), String> {
        if access_unit.is_empty() || access_unit.len() > MAX_ACCESS_UNIT {
            return Err("The picture has an impossible size".into());
        }
        self.source
            .push_buffer(gst::Buffer::from_slice(access_unit.to_vec()))
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// The next decoded picture, waiting up to `timeout` for it.
    pub fn pull(&self, timeout: Duration) -> Option<Picture> {
        let sample = self
            .sink
            .try_pull_sample(gst::ClockTime::from_nseconds(timeout.as_nanos() as u64))?;
        let structure = sample.caps()?.structure(0)?;
        let width = u32::try_from(structure.get::<i32>("width").ok()?).ok()?;
        let height = u32::try_from(structure.get::<i32>("height").ok()?).ok()?;
        let map = sample.buffer()?.map_readable().ok()?;
        // Rows are 4 bytes a pixel with nothing between them; anything else is not a picture this
        // can read.
        if map.len() != (width as usize) * (height as usize) * 4 {
            return None;
        }
        Some(Picture {
            width,
            height,
            bgra: map.to_vec(),
        })
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use gstreamer_app::AppSink as Sink;

    /// A few seconds of moving test video, as the computer would send it: one access unit each.
    /// `None` where this computer cannot encode.
    pub fn encoded(width: u32, height: u32, frames: u32) -> Option<Vec<Vec<u8>>> {
        gst::init().ok()?;
        let encoder = ["x264enc", "openh264enc"]
            .into_iter()
            .find(|name| gst::ElementFactory::find(name).is_some())?;
        let options = if encoder == "x264enc" {
            "tune=zerolatency speed-preset=ultrafast key-int-max=5"
        } else {
            ""
        };
        let pipeline = gst::parse::launch(&format!(
            "videotestsrc num-buffers={frames} pattern=ball ! video/x-raw,width={width},height={height},framerate=30/1 \
             ! videoconvert ! {encoder} {options} ! h264parse \
             ! video/x-h264,stream-format=byte-stream,alignment=au ! appsink name=out sync=false"
        ))
        .ok()?;
        let sink = pipeline
            .downcast_ref::<gst::Pipeline>()?
            .by_name("out")?
            .downcast::<Sink>()
            .ok()?;
        pipeline.set_state(gst::State::Playing).ok()?;
        let mut units = Vec::new();
        while let Some(sample) = sink.try_pull_sample(gst::ClockTime::from_seconds(5)) {
            units.push(sample.buffer()?.map_readable().ok()?.to_vec());
        }
        let _ = pipeline.set_state(gst::State::Null);
        (!units.is_empty()).then_some(units)
    }

    #[test]
    fn what_a_computer_sends_comes_out_as_pictures_of_the_same_size() {
        if decoder_name().is_none() {
            eprintln!("skipped: there is no H.264 decoder here");
            return;
        }
        let Some(units) = encoded(320, 240, 20) else {
            eprintln!("skipped: there is no H.264 encoder here");
            return;
        };
        let decoder = Decoder::new().unwrap();
        for unit in &units {
            decoder.push(unit).unwrap();
        }
        let picture = decoder
            .pull(Duration::from_secs(5))
            .expect("a picture came out");
        assert_eq!((picture.width, picture.height), (320, 240));
        assert_eq!(picture.bgra.len(), 320 * 240 * 4);
        assert!(
            picture.bgra.iter().any(|&b| b != picture.bgra[0]),
            "the picture is not one flat colour"
        );
    }

    #[test]
    fn a_picture_of_no_size_or_an_impossible_one_is_refused() {
        if decoder_name().is_none() {
            return;
        }
        let decoder = Decoder::new().unwrap();
        assert!(decoder.push(&[]).is_err());
        assert!(decoder.push(&vec![0u8; MAX_ACCESS_UNIT + 1]).is_err());
    }
}
