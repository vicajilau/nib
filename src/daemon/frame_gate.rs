//! Deciding which video frames to send when the link cannot keep up.
//!
//! Video from a live screen is worth nothing late. When the link is behind, queueing frames
//! only adds delay, so whole frames are dropped instead. A frame after a dropped one is only
//! decodable if it does not depend on what was dropped, so nothing is sent again until the
//! encoder has produced a key frame, which is asked for as soon as the first frame is dropped.

use std::time::{Duration, Instant};

/// How long to wait for a key frame before asking for another, in case the request was lost
/// or arrived while the link was still behind.
const ASK_AGAIN_AFTER: Duration = Duration::from_millis(500);

/// What to do with one encoded frame.
#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Send it.
    Send,
    /// Do not send it. `ask_for_key_frame` is set when the encoder should be asked for one now.
    Drop { ask_for_key_frame: bool },
}

#[derive(Default)]
pub struct FrameGate {
    /// Frames were dropped, so only a key frame can start the stream again.
    waiting_for_key: bool,
    asked_at: Option<Instant>,
}

impl FrameGate {
    /// Nothing is to be sent until a key frame, for instance after the capture was paused: the
    /// frames before the pause are no use to the device. The encoder is assumed to have been
    /// asked already, so it is only asked again after a while.
    pub fn wait_for_key(&mut self, now: Instant) {
        self.waiting_for_key = true;
        self.asked_at = Some(now);
    }

    /// Judges the next frame, given whether the link is behind and whether this frame is a key
    /// frame (one that does not depend on earlier frames).
    pub fn judge(&mut self, congested: bool, is_key_frame: bool, now: Instant) -> Verdict {
        if !congested && self.waiting_for_key && is_key_frame {
            self.waiting_for_key = false;
            self.asked_at = None;
            return Verdict::Send;
        }
        if !congested && !self.waiting_for_key {
            return Verdict::Send;
        }
        self.waiting_for_key = true;
        let due = self
            .asked_at
            .is_none_or(|at| now.duration_since(at) >= ASK_AGAIN_AFTER);
        if due {
            self.asked_at = Some(now);
        }
        Verdict::Drop {
            ask_for_key_frame: due,
        }
    }
}

/// Asks the encoder, through the element at the end of the pipeline, for a key frame (with its
/// stream headers) as the next frame it produces.
pub fn ask_for_key_frame(sink: &gstreamer::Element) {
    use gstreamer::prelude::*;
    let event = gstreamer::event::CustomUpstream::new(
        gstreamer::Structure::builder("GstForceKeyUnit")
            .field("all-headers", true)
            .build(),
    );
    if !sink.send_event(event) {
        tracing::debug!("The encoder did not take the request for a key frame");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn later(base: Instant, ms: u64) -> Instant {
        base + Duration::from_millis(ms)
    }

    #[test]
    fn everything_goes_out_while_the_link_keeps_up() {
        let mut gate = FrameGate::default();
        let now = Instant::now();
        assert_eq!(gate.judge(false, true, now), Verdict::Send);
        assert_eq!(gate.judge(false, false, now), Verdict::Send);
    }

    #[test]
    fn a_frame_is_dropped_and_a_key_frame_asked_for_when_the_link_is_behind() {
        let mut gate = FrameGate::default();
        assert_eq!(
            gate.judge(true, false, Instant::now()),
            Verdict::Drop {
                ask_for_key_frame: true
            }
        );
    }

    #[test]
    fn nothing_but_a_key_frame_restarts_the_stream() {
        let mut gate = FrameGate::default();
        let t = Instant::now();
        gate.judge(true, false, t);
        // The link has caught up, but the frames that follow depend on one that was dropped.
        assert!(matches!(
            gate.judge(false, false, later(t, 10)),
            Verdict::Drop { .. }
        ));
        assert_eq!(gate.judge(false, true, later(t, 20)), Verdict::Send);
        assert_eq!(gate.judge(false, false, later(t, 30)), Verdict::Send);
    }

    #[test]
    fn a_key_frame_while_still_behind_is_dropped_too() {
        let mut gate = FrameGate::default();
        let t = Instant::now();
        gate.judge(true, false, t);
        assert!(matches!(
            gate.judge(true, true, later(t, 10)),
            Verdict::Drop { .. }
        ));
        assert_eq!(gate.judge(false, true, later(t, 20)), Verdict::Send);
    }

    #[test]
    fn the_key_frame_is_asked_for_once_and_again_only_after_a_while() {
        let mut gate = FrameGate::default();
        let t = Instant::now();
        let asked = |v: Verdict| {
            matches!(
                v,
                Verdict::Drop {
                    ask_for_key_frame: true
                }
            )
        };
        assert!(asked(gate.judge(true, false, t)));
        assert!(!asked(gate.judge(true, false, later(t, 100))));
        assert!(!asked(gate.judge(true, false, later(t, 400))));
        assert!(asked(gate.judge(true, false, later(t, 600))));
    }

    #[test]
    fn after_a_pause_only_a_key_frame_goes_out() {
        let mut gate = FrameGate::default();
        let t = Instant::now();
        gate.wait_for_key(t);
        // The link is fine, but the frames still to come depend on ones the device never saw.
        assert_eq!(
            gate.judge(false, false, later(t, 10)),
            Verdict::Drop {
                ask_for_key_frame: false
            }
        );
        assert_eq!(gate.judge(false, true, later(t, 20)), Verdict::Send);
        assert_eq!(gate.judge(false, false, later(t, 30)), Verdict::Send);
    }

    #[test]
    fn after_a_pause_the_key_frame_is_asked_for_again_if_it_does_not_come() {
        let mut gate = FrameGate::default();
        let t = Instant::now();
        gate.wait_for_key(t);
        assert_eq!(
            gate.judge(false, false, later(t, 700)),
            Verdict::Drop {
                ask_for_key_frame: true
            }
        );
    }

    #[test]
    fn asking_again_is_forgotten_once_the_stream_restarts() {
        let mut gate = FrameGate::default();
        let t = Instant::now();
        gate.judge(true, false, t);
        assert_eq!(gate.judge(false, true, later(t, 10)), Verdict::Send);
        // A new episode asks at once instead of waiting out the old interval.
        assert_eq!(
            gate.judge(true, false, later(t, 20)),
            Verdict::Drop {
                ask_for_key_frame: true
            }
        );
    }

    /// The encoder really does answer the request with a key frame. Skipped where x264 is
    /// missing.
    #[test]
    fn the_encoder_answers_with_a_key_frame() {
        use gstreamer::prelude::*;
        if gstreamer::init().is_err()
            || gstreamer::ElementFactory::find("x264enc").is_none()
            || gstreamer::ElementFactory::find("videotestsrc").is_none()
        {
            eprintln!("skipped: x264 or the test source is missing");
            return;
        }
        // Far more frames between key frames than the test lasts, so only the request can
        // produce one after the first.
        let pipeline = gstreamer::parse::launch(
            "videotestsrc is-live=true ! video/x-raw,width=320,height=240,framerate=30/1 ! \
             x264enc tune=zerolatency key-int-max=10000 bframes=0 ! \
             video/x-h264,stream-format=byte-stream ! appsink name=sink sync=false",
        )
        .unwrap();
        let pipeline = pipeline.downcast::<gstreamer::Pipeline>().unwrap();
        let sink = pipeline.by_name("sink").unwrap();
        let appsink = sink
            .clone()
            .dynamic_cast::<gstreamer_app::AppSink>()
            .unwrap();
        pipeline.set_state(gstreamer::State::Playing).unwrap();

        let key = |appsink: &gstreamer_app::AppSink| {
            let sample = appsink
                .try_pull_sample(gstreamer::ClockTime::from_seconds(5))
                .expect("a frame");
            !sample
                .buffer()
                .unwrap()
                .flags()
                .contains(gstreamer::BufferFlags::DELTA_UNIT)
        };
        assert!(key(&appsink), "the first frame is a key frame");
        for _ in 0..10 {
            assert!(!key(&appsink), "a frame between key frames");
        }
        ask_for_key_frame(&sink);
        let mut got_key = false;
        for _ in 0..30 {
            if key(&appsink) {
                got_key = true;
                break;
            }
        }
        pipeline.set_state(gstreamer::State::Null).unwrap();
        assert!(got_key, "no key frame followed the request");
    }
}
