//! Telling that the link is behind from the frames themselves.
//!
//! The video the computer sends is held back by its own queue, which it can see. The camera's
//! video comes the other way and what is waiting for the link is on the device, where nothing
//! measures it. What the computer can see is when each frame arrives against when it was taken:
//! while the link keeps up the gap stays the same, and when it falls behind the gap grows.
//!
//! The two clocks are not the same clock, so only how much the gap has grown means anything, and
//! the smallest gap seen is what is measured from. That smallest gap is let creep up slowly, so
//! two clocks that drift apart over a long call are not taken for a link that is falling behind.

use std::time::{Duration, Instant};

/// How much later than at its best a frame may arrive before the link counts as behind. A frame
/// takes 33 ms to come at 30 fps, so this is a few frames of queue, well before it is noticed.
const BEHIND_AT: Duration = Duration::from_millis(250);
/// How fast the smallest gap is let rise, per second that goes by: more than any clock drifts
/// (a bad one is 500 parts per million), and less than a queue builds up.
const CREEP_MICROS_PER_SEC: i64 = 600;

pub struct LagMeter {
    /// When the first frame arrived here, and when it was taken on the device's clock.
    start: Option<(Instant, u64)>,
    /// The smallest gap seen, in microseconds, and when it was last moved.
    best: Option<(i64, Instant)>,
    /// How far behind the last frame was.
    behind: Duration,
}

impl LagMeter {
    pub fn new() -> Self {
        Self {
            start: None,
            best: None,
            behind: Duration::ZERO,
        }
    }

    /// Notes a frame taken at `micros` on the device's clock that arrived at `now`.
    pub fn frame(&mut self, micros: u64, now: Instant) {
        let (arrived, taken) = *self.start.get_or_insert((now, micros));
        let here = now.duration_since(arrived).as_micros() as i64;
        let there = micros as i64 - taken as i64;
        let gap = here - there;
        let best = match self.best {
            None => gap,
            Some((best, at)) => {
                let crept = now.duration_since(at).as_secs_f64() * CREEP_MICROS_PER_SEC as f64;
                (best + crept as i64).min(gap)
            }
        };
        self.best = Some((best, now));
        self.behind = Duration::from_micros((gap - best).max(0) as u64);
    }

    /// Whether the link is behind: the frames are arriving a good deal later than they could.
    pub fn is_behind(&self) -> bool {
        self.behind >= BEHIND_AT
    }

    #[cfg(test)]
    fn behind(&self) -> Duration {
        self.behind
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Feeds 30 frames a second for `seconds`, each arriving `delay_ms` after it was taken plus
    /// `growth_ms` more for every second that has gone by.
    fn feed(
        meter: &mut LagMeter,
        t0: Instant,
        from: u64,
        seconds: u64,
        delay_ms: u64,
        growth_ms: u64,
    ) {
        for i in 0..seconds * 30 {
            let ms = from * 1000 + i * 1000 / 30;
            let late = delay_ms + growth_ms * (ms - from * 1000) / 1000;
            // The device's clock starts at an arbitrary place.
            meter.frame(5_000_000 + ms * 1000, t0 + Duration::from_millis(ms + late));
        }
    }

    #[test]
    fn a_link_that_keeps_up_is_not_behind_whatever_the_delay_is() {
        let t0 = Instant::now();
        let mut meter = LagMeter::new();
        feed(&mut meter, t0, 0, 10, 80, 0);
        assert!(!meter.is_behind());
        assert!(meter.behind() < Duration::from_millis(5));
    }

    #[test]
    fn frames_arriving_later_and_later_are_a_link_that_falls_behind() {
        let t0 = Instant::now();
        let mut meter = LagMeter::new();
        feed(&mut meter, t0, 0, 3, 40, 0);
        assert!(!meter.is_behind());
        // The queue grows by 200 ms for every second.
        feed(&mut meter, t0, 3, 3, 40, 200);
        assert!(meter.is_behind(), "{:?}", meter.behind());
    }

    #[test]
    fn it_is_not_behind_any_more_once_the_queue_has_drained() {
        let t0 = Instant::now();
        let mut meter = LagMeter::new();
        feed(&mut meter, t0, 0, 2, 40, 0);
        feed(&mut meter, t0, 2, 3, 40, 300);
        assert!(meter.is_behind());
        feed(&mut meter, t0, 5, 2, 40, 0);
        assert!(!meter.is_behind(), "{:?}", meter.behind());
    }

    #[test]
    fn two_clocks_that_drift_apart_are_not_a_link_that_falls_behind() {
        let t0 = Instant::now();
        let mut meter = LagMeter::new();
        // The device's clock runs 400 parts per million slow: 24 ms more of gap each minute.
        for i in 0..30 * 600 {
            let ms = i * 1000 / 30;
            let taken = (ms as f64 * 0.9996) as u64;
            meter.frame(
                1_000_000 + taken * 1000,
                t0 + Duration::from_millis(ms + 60),
            );
        }
        assert!(!meter.is_behind(), "{:?}", meter.behind());
    }
}
