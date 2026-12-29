//! The video pipeline's description: the capture, the conversion and the H.264 encoder, which is
//! the best the machine has.

use super::ScreencastPipeline;
use crate::daemon::bitrate;
use gstreamer::prelude::*;
use std::sync::Mutex;

/// The encoder the last pipeline description chose, for the window to say if it is a software one.
static LAST_PICK: Mutex<Option<&'static str>> = Mutex::new(None);

impl ScreencastPipeline {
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

    /// The name of the H.264 encoder that will be used, the one `detect_encoder_pipeline_string`
    /// picks, for reports.
    pub fn preferred_encoder() -> &'static str {
        let _ = gstreamer::init();
        Self::pick().0
    }

    /// Whether the last stream is encoded by the processor, because no hardware encoder was there
    /// or none could open. False until a stream has been started.
    pub fn uses_software_encoder() -> bool {
        let last = LAST_PICK.lock().map(|last| *last).unwrap_or(None);
        last.is_some_and(Self::is_software)
    }

    fn is_software(element: &str) -> bool {
        matches!(element, "x264enc" | "openh264enc")
    }

    /// Whether `encoder` (an element with its properties) can encode a picture on this machine.
    ///
    /// A hardware encoder can be there and still fail to open: the NVIDIA kernel module and its
    /// libraries of different versions after an update, or more sessions open than the card
    /// allows. It is only found out when it starts, and the capture would then be dead while the
    /// device waits for a picture that never comes.
    pub(super) fn can_encode(encoder: &str) -> bool {
        let description = format!(
            "videotestsrc num-buffers=3 ! video/x-raw,width=640,height=360 ! videoconvert ! \
             {encoder} ! fakesink"
        );
        let Ok(pipeline) = gstreamer::parse::launch(&description) else {
            return false;
        };
        let worked = pipeline.set_state(gstreamer::State::Playing).is_ok()
            && pipeline.bus().is_some_and(|bus| {
                bus.timed_pop_filtered(
                    gstreamer::ClockTime::from_seconds(3),
                    &[gstreamer::MessageType::Eos, gstreamer::MessageType::Error],
                )
                .is_some_and(|message| matches!(message.view(), gstreamer::MessageView::Eos(_)))
            });
        let _ = pipeline.set_state(gstreamer::State::Null);
        worked
    }

    /// Auto-detects and returns configured H.264 encoder string with zero-latency parameters.
    ///
    /// A hardware encoder is preferred when GStreamer has one; x264 is the software fallback.
    pub(super) fn detect_encoder_pipeline_string() -> String {
        Self::pick().1
    }

    /// The encoder to use: its element and the pipeline text for it. A hardware one is used only if
    /// it can encode; if it cannot, the next is tried and the software one comes last.
    fn pick() -> (&'static str, String) {
        let _ = gstreamer::init();
        let max = bitrate::MAX_KBPS.to_string();
        let max_bps = (bitrate::MAX_KBPS * 1000).to_string();
        // In order of preference: the element, what to say about picking it, and the properties
        // that make it encode with the least delay at the most the app asks for.
        let candidates = [
            (
                "nvh264enc",
                "NVIDIA NVENC Hardware Encoder (nvh264enc) [Zero Latency]",
                vec![
                    ("zerolatency", "true"),
                    ("tune", "ultra-low-latency"),
                    ("rc-mode", "cbr"),
                    ("bitrate", max.as_str()),
                    ("gop-size", "30"),
                    ("bframes", "0"),
                ],
            ),
            (
                "vah264enc",
                "VA-API Hardware Encoder (vah264enc)",
                vec![
                    ("rate-control", "cbr"),
                    ("bitrate", max.as_str()),
                    ("gop-size", "30"),
                    ("bframes", "0"),
                ],
            ),
            (
                "vaapih264enc",
                "VA-API Hardware Encoder (vaapih264enc)",
                vec![
                    ("rate-control", "cbr"),
                    ("bitrate", max.as_str()),
                    ("keyframe-period", "30"),
                ],
            ),
            (
                "x264enc",
                "x264 Software Encoder (x264enc) [Zero Latency]",
                vec![
                    ("tune", "zerolatency"),
                    ("speed-preset", "ultrafast"),
                    ("bitrate", max.as_str()),
                    ("key-int-max", "30"),
                    ("bframes", "0"),
                    ("threads", "4"),
                    ("sync-lookahead", "0"),
                    ("rc-lookahead", "0"),
                ],
            ),
        ];
        for (element, description, properties) in candidates {
            if gstreamer::ElementFactory::find(element).is_none() {
                continue;
            }
            let props = Self::supported_properties(element, &properties);
            // The software encoder always opens; the ones on the card may not.
            if element != "x264enc" && !Self::can_encode(&format!("{element} {props}")) {
                tracing::warn!("{description} is there but cannot encode, trying the next one");
                continue;
            }
            tracing::info!("Selected {description}");
            Self::remember(element);
            return (element, format!("{element} name=enc {props}"));
        }
        tracing::info!("Selected OpenH264 Software Encoder (openh264enc)");
        Self::remember("openh264enc");
        let props = Self::supported_properties(
            "openh264enc",
            &[("gop-size", "30"), ("bitrate", max_bps.as_str())],
        );
        ("openh264enc", format!("openh264enc name=enc {props}"))
    }

    fn remember(element: &'static str) {
        if let Ok(mut last) = LAST_PICK.lock() {
            *last = Some(element);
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
        let mut src = format!(
            "pipewiresrc provide-clock=false do-timestamp=true always-copy=true keepalive-time={keepalive}"
        );
        if let Some(fd) = fd {
            src.push_str(&format!(" fd={fd}"));
        }
        if let Some(id) = node_id {
            src.push_str(&format!(" path={id}"));
        }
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
    fn only_the_encoders_that_run_on_the_processor_count_as_software() {
        assert!(ScreencastPipeline::is_software("x264enc"));
        assert!(ScreencastPipeline::is_software("openh264enc"));
        assert!(!ScreencastPipeline::is_software("nvh264enc"));
        assert!(!ScreencastPipeline::is_software("vah264enc"));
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
}
