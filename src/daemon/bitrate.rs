//! Choosing the video bitrate to suit the link.
//!
//! The encoder starts at the most the app asks for. When the link falls behind the bitrate is
//! cut at once, and when the link has been keeping up for a while it is raised again, a step at
//! a time, so a link that can carry less than the maximum settles near what it can carry
//! instead of dropping frames over and over.

use std::time::{Duration, Instant};

/// The most the video is encoded at, in kbit/s, and where it starts.
pub const MAX_KBPS: u32 = 12_000;
/// The least it is cut to: below this a screen is hard to read, and a link that cannot carry
/// even this has a problem of its own.
pub const MIN_KBPS: u32 = 1_500;
/// How soon the bitrate may be cut again after a cut, so one stretch of congestion is not cut
/// several times before the first cut has had any effect.
const CUT_EVERY: Duration = Duration::from_millis(1000);
/// How long the link must keep up, with no congestion, before the bitrate is raised.
const CALM_BEFORE_RAISING: Duration = Duration::from_secs(4);
/// How soon the bitrate may be raised again after a raise or a cut.
const RAISE_EVERY: Duration = Duration::from_secs(1);

pub struct Bitrate {
    current: u32,
    max: u32,
    min: u32,
    last_change: Option<Instant>,
    calm_since: Option<Instant>,
}

impl Bitrate {
    pub fn new() -> Self {
        Self::between(MIN_KBPS, MAX_KBPS)
    }

    /// A bitrate that starts at `max` and stays within `min` and `max`: the camera's video
    /// moves within other limits than the screen's.
    pub(crate) fn between(min: u32, max: u32) -> Self {
        Self {
            current: max,
            max,
            min,
            last_change: None,
            calm_since: None,
        }
    }

    /// The bitrate now in use, in kbit/s.
    pub fn current(&self) -> u32 {
        self.current
    }

    /// Looks at whether the link is behind and returns the new bitrate if it should change.
    pub fn update(&mut self, congested: bool, now: Instant) -> Option<u32> {
        let since_change = self.last_change.map(|at| now.duration_since(at));
        if congested {
            self.calm_since = None;
            let due = since_change.is_none_or(|d| d >= CUT_EVERY);
            if due && self.current > self.min {
                self.current = (self.current / 10 * 7).max(self.min);
                self.last_change = Some(now);
                return Some(self.current);
            }
            return None;
        }
        let calm_since = *self.calm_since.get_or_insert(now);
        let calm = now.duration_since(calm_since) >= CALM_BEFORE_RAISING;
        let due = since_change.is_none_or(|d| d >= RAISE_EVERY);
        if calm && due && self.current < self.max {
            self.current = (self.current + self.current / 10).clamp(self.current + 1, self.max);
            self.last_change = Some(now);
            return Some(self.current);
        }
        None
    }
}

/// How many of the encoder's own units make one kbit/s: the software H.264 encoder from
/// OpenH264 takes its bitrate in bit/s, the others in kbit/s.
pub fn units_per_kbps(encoder: &str) -> u32 {
    if encoder == "openh264enc" {
        1000
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(base: Instant, ms: u64) -> Instant {
        base + Duration::from_millis(ms)
    }

    #[test]
    fn it_starts_at_the_most_and_stays_there_while_the_link_keeps_up() {
        let mut bitrate = Bitrate::new();
        let t = Instant::now();
        assert_eq!(bitrate.current(), MAX_KBPS);
        for s in 0..20 {
            assert_eq!(bitrate.update(false, at(t, s * 500)), None);
        }
        assert_eq!(bitrate.current(), MAX_KBPS);
    }

    #[test]
    fn congestion_cuts_it_at_once() {
        let mut bitrate = Bitrate::new();
        assert_eq!(bitrate.update(true, Instant::now()), Some(8_400));
    }

    #[test]
    fn it_is_not_cut_again_before_the_first_cut_has_had_time_to_work() {
        let mut bitrate = Bitrate::new();
        let t = Instant::now();
        assert!(bitrate.update(true, t).is_some());
        assert_eq!(bitrate.update(true, at(t, 300)), None);
        assert_eq!(bitrate.update(true, at(t, 900)), None);
        assert!(bitrate.update(true, at(t, 1_100)).is_some());
    }

    #[test]
    fn it_never_goes_below_the_least() {
        let mut bitrate = Bitrate::new();
        let t = Instant::now();
        for i in 0..40 {
            bitrate.update(true, at(t, i * 1_100));
        }
        assert_eq!(bitrate.current(), MIN_KBPS);
        assert_eq!(bitrate.update(true, at(t, 100_000)), None);
    }

    #[test]
    fn it_is_raised_only_after_the_link_has_kept_up_for_a_while() {
        let mut bitrate = Bitrate::new();
        let t = Instant::now();
        bitrate.update(true, t);
        let cut = bitrate.current();
        assert_eq!(bitrate.update(false, at(t, 1_000)), None);
        assert_eq!(bitrate.update(false, at(t, 3_000)), None);
        let raised = bitrate.update(false, at(t, 5_100)).expect("raised");
        assert!(raised > cut);
    }

    #[test]
    fn it_is_raised_a_step_at_a_time_and_never_above_the_most() {
        let mut bitrate = Bitrate::new();
        let t = Instant::now();
        bitrate.update(true, t);
        let mut last = bitrate.current();
        let mut raises = 0;
        for i in 1..200 {
            if let Some(now) = bitrate.update(false, at(t, 1_000 + i * 1_100)) {
                assert!(now > last && now <= MAX_KBPS);
                assert!(
                    now - last <= last / 10 + 1,
                    "a step too big: {last} to {now}"
                );
                last = now;
                raises += 1;
            }
        }
        assert!(raises > 1, "it was raised in several steps");
        assert_eq!(bitrate.current(), MAX_KBPS);
    }

    #[test]
    fn congestion_during_the_calm_starts_the_wait_again() {
        let mut bitrate = Bitrate::new();
        let t = Instant::now();
        bitrate.update(true, t);
        bitrate.update(false, at(t, 1_100));
        // Congested again just before it would have been raised.
        bitrate.update(true, at(t, 4_000));
        // The calm began again at 6 s, so 3 s later it has not lasted long enough, though it
        // would have if the congestion had not interrupted it.
        assert_eq!(bitrate.update(false, at(t, 6_000)), None);
        assert_eq!(bitrate.update(false, at(t, 9_000)), None);
        assert!(bitrate.update(false, at(t, 10_100)).is_some());
    }

    #[test]
    fn openh264_takes_bits_and_the_others_kilobits() {
        assert_eq!(units_per_kbps("openh264enc"), 1000);
        assert_eq!(units_per_kbps("x264enc"), 1);
        assert_eq!(units_per_kbps("nvh264enc"), 1);
    }

    /// The encoder takes a new bitrate while it is running. Skipped where x264 is missing.
    #[test]
    fn x264_takes_a_new_bitrate_while_running() {
        use gstreamer::prelude::*;
        if gstreamer::init().is_err() || gstreamer::ElementFactory::find("x264enc").is_none() {
            eprintln!("skipped: x264 is missing");
            return;
        }
        let pipeline = gstreamer::parse::launch(
            "videotestsrc is-live=true ! video/x-raw,width=320,height=240,framerate=30/1 ! \
             x264enc name=enc tune=zerolatency bitrate=12000 ! fakesink",
        )
        .unwrap();
        let pipeline = pipeline.downcast::<gstreamer::Pipeline>().unwrap();
        let encoder = pipeline.by_name("enc").unwrap();
        pipeline.set_state(gstreamer::State::Playing).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        encoder.set_property_from_str("bitrate", "3000");
        assert_eq!(encoder.property::<u32>("bitrate"), 3000);
        pipeline.set_state(gstreamer::State::Null).unwrap();
    }
}
