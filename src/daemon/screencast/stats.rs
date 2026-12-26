//! What the video does, counted, so that a stream that is not smooth can be told apart from
//! one that is: how many frames get through, how many are dropped, how much they weigh, and
//! the longest wait between two of them (what is seen as a stutter).

use std::time::{Duration, Instant};

/// How often the counts are reported, and started over.
const EVERY: Duration = Duration::from_secs(5);

/// What happened to the frames during one period.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Report {
    pub seconds: f64,
    pub sent: u32,
    pub dropped: u32,
    pub kbps: u32,
    /// The longest time between two frames that were sent, in milliseconds.
    pub longest_gap_ms: u32,
}

impl Report {
    pub fn fps(&self) -> f64 {
        f64::from(self.sent) / self.seconds
    }
}

pub(super) struct Stats {
    since: Instant,
    last_sent: Option<Instant>,
    sent: u32,
    dropped: u32,
    bytes: usize,
    longest_gap: Duration,
}

impl Stats {
    pub fn new(now: Instant) -> Self {
        Self {
            since: now,
            last_sent: None,
            sent: 0,
            dropped: 0,
            bytes: 0,
            longest_gap: Duration::ZERO,
        }
    }

    pub fn sent(&mut self, bytes: usize, now: Instant) {
        if let Some(last) = self.last_sent {
            self.longest_gap = self.longest_gap.max(now.saturating_duration_since(last));
        }
        self.last_sent = Some(now);
        self.sent += 1;
        self.bytes += bytes;
    }

    pub fn dropped(&mut self) {
        self.dropped += 1;
    }

    /// The report of the period that is over, if it is, and a fresh start. The gap across the
    /// edge of a period counts for the next one, as it is still going on.
    pub fn report(&mut self, now: Instant) -> Option<Report> {
        let elapsed = now.saturating_duration_since(self.since);
        if elapsed < EVERY {
            return None;
        }
        let seconds = elapsed.as_secs_f64();
        let waiting = self
            .last_sent
            .map_or(Duration::ZERO, |last| now.saturating_duration_since(last));
        let report = Report {
            seconds,
            sent: self.sent,
            dropped: self.dropped,
            kbps: (self.bytes as f64 * 8.0 / 1000.0 / seconds) as u32,
            // Nothing sent for the whole period is the longest gap there is.
            longest_gap_ms: self.longest_gap.max(waiting).as_millis() as u32,
        };
        *self = Self {
            last_sent: self.last_sent,
            ..Self::new(now)
        };
        Some(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn nothing_is_reported_before_the_period_is_over() {
        let t = Instant::now();
        let mut stats = Stats::new(t);
        stats.sent(1000, at(t, 10));
        assert_eq!(stats.report(at(t, 4_999)), None);
    }

    #[test]
    fn the_frames_the_bytes_and_the_longest_wait_are_counted() {
        let t = Instant::now();
        let mut stats = Stats::new(t);
        // 60 frames a second, with a stutter of 200 ms after the second.
        let (mut ms, mut frames) = (0, 0);
        while ms < 4_980 {
            ms += if ms == 1_984 { 200 } else { 16 };
            stats.sent(10_000, at(t, ms));
            frames += 1;
        }
        stats.dropped();
        stats.dropped();
        let report = stats.report(at(t, 5_000)).unwrap();
        assert_eq!(report.sent, frames);
        assert_eq!(report.dropped, 2);
        assert_eq!(report.longest_gap_ms, 216 - 16);
        assert!((report.fps() - f64::from(frames) / 5.0).abs() < 0.001);
        assert_eq!(report.kbps, frames * 10_000 * 8 / 1000 / 5);
    }

    #[test]
    fn a_period_starts_over_after_it_is_reported() {
        let t = Instant::now();
        let mut stats = Stats::new(t);
        stats.sent(1000, at(t, 100));
        stats.report(at(t, 5_000)).unwrap();
        stats.sent(1000, at(t, 5_100));
        assert_eq!(stats.report(at(t, 9_000)), None);
        let report = stats.report(at(t, 10_000)).unwrap();
        assert_eq!(report.sent, 1);
        assert_eq!(report.dropped, 0);
    }

    #[test]
    fn a_stream_that_sends_nothing_reports_a_gap_as_long_as_the_period() {
        let t = Instant::now();
        let mut stats = Stats::new(t);
        stats.sent(1000, at(t, 100));
        let report = stats.report(at(t, 5_000)).unwrap();
        assert_eq!(report.sent, 1);
        assert_eq!(report.longest_gap_ms, 4_900);
    }
}
