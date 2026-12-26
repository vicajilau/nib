//! Stopping the capture while the device's screen is not in view.
//!
//! The app says when its screen goes out of view (turned off, or another app in front) and when
//! it is back. Encoding video nobody can see only costs the computer power and the link
//! bandwidth, so the capture is paused once the screen has been out of view for a while, and
//! started again at once when it returns. Sound, microphone and input are not touched: a
//! device with its screen off can still be a speaker.

use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedReceiver;

/// How long the screen must stay out of view before the capture is paused, so a quick look at
/// another app does not stop and restart it.
pub const GRACE: Duration = Duration::from_secs(5);

/// What to do with the capture when the device's screen goes in or out of view.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    /// The screen has been out of view for longer than the grace period: stop capturing.
    Pause,
    /// The screen is back in view: capture again.
    Resume,
}

/// Follows what the app says and decides when to pause and resume.
pub struct Presence {
    grace: Duration,
    hidden_since: Option<Instant>,
    paused: bool,
}

impl Presence {
    pub fn new(grace: Duration) -> Self {
        Self {
            grace,
            hidden_since: None,
            paused: false,
        }
    }

    /// The app says whether its screen is in view.
    pub fn seen(&mut self, visible: bool, now: Instant) -> Option<Action> {
        if visible {
            self.hidden_since = None;
            if self.paused {
                self.paused = false;
                return Some(Action::Resume);
            }
        } else if !self.paused {
            // Saying it twice does not restart the wait.
            self.hidden_since.get_or_insert(now);
        }
        None
    }

    /// When the capture is to be paused if nothing changes before then.
    pub fn pause_at(&self) -> Option<Instant> {
        self.hidden_since.map(|since| since + self.grace)
    }

    /// Pauses if the screen has been out of view for the whole wait.
    pub fn tick(&mut self, now: Instant) -> Option<Action> {
        if self.pause_at().is_some_and(|at| now >= at) {
            self.hidden_since = None;
            self.paused = true;
            return Some(Action::Pause);
        }
        None
    }
}

/// Follows what the app says until the channel closes, calling `pause` and `resume` as the
/// screen has been out of view for `grace` and when it is back.
pub async fn run(
    mut said: UnboundedReceiver<bool>,
    grace: Duration,
    pause: impl Fn() + Send + 'static,
    resume: impl Fn() + Send + 'static,
) {
    let mut presence = Presence::new(grace);
    loop {
        let message = match presence.pause_at() {
            Some(at) => {
                match tokio::time::timeout_at(tokio::time::Instant::from_std(at), said.recv()).await
                {
                    Ok(message) => message,
                    Err(_) => {
                        if presence.tick(Instant::now()) == Some(Action::Pause) {
                            tracing::info!("The device's screen is out of view; pausing capture");
                            pause();
                        }
                        continue;
                    }
                }
            }
            None => said.recv().await,
        };
        let Some(visible) = message else {
            return;
        };
        if presence.seen(visible, Instant::now()) == Some(Action::Resume) {
            tracing::info!("The device's screen is back in view; resuming capture");
            resume();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    fn at(base: Instant, ms: u64) -> Instant {
        base + Duration::from_millis(ms)
    }

    #[test]
    fn nothing_happens_while_the_screen_is_in_view() {
        let mut presence = Presence::new(GRACE);
        let t = Instant::now();
        assert_eq!(presence.seen(true, t), None);
        assert_eq!(presence.pause_at(), None);
        assert_eq!(presence.tick(at(t, 60_000)), None);
    }

    #[test]
    fn it_pauses_only_after_the_whole_wait() {
        let mut presence = Presence::new(GRACE);
        let t = Instant::now();
        presence.seen(false, t);
        assert_eq!(presence.pause_at(), Some(t + GRACE));
        assert_eq!(presence.tick(at(t, 4_900)), None);
        assert_eq!(presence.tick(at(t, 5_000)), Some(Action::Pause));
        // Once paused there is nothing left to wait for.
        assert_eq!(presence.pause_at(), None);
        assert_eq!(presence.tick(at(t, 9_000)), None);
    }

    #[test]
    fn a_quick_look_away_does_not_pause() {
        let mut presence = Presence::new(GRACE);
        let t = Instant::now();
        presence.seen(false, t);
        assert_eq!(presence.seen(true, at(t, 2_000)), None);
        assert_eq!(presence.tick(at(t, 6_000)), None);
    }

    #[test]
    fn coming_back_resumes_a_paused_capture_at_once() {
        let mut presence = Presence::new(GRACE);
        let t = Instant::now();
        presence.seen(false, t);
        presence.tick(at(t, 5_000));
        assert_eq!(presence.seen(true, at(t, 30_000)), Some(Action::Resume));
        // Saying it again changes nothing.
        assert_eq!(presence.seen(true, at(t, 31_000)), None);
    }

    #[test]
    fn saying_it_is_hidden_again_does_not_restart_the_wait() {
        let mut presence = Presence::new(GRACE);
        let t = Instant::now();
        presence.seen(false, t);
        presence.seen(false, at(t, 4_000));
        assert_eq!(presence.tick(at(t, 5_000)), Some(Action::Pause));
    }

    #[test]
    fn it_can_pause_and_resume_again_and_again() {
        let mut presence = Presence::new(GRACE);
        let t = Instant::now();
        for round in 0..3u64 {
            let start = at(t, round * 100_000);
            presence.seen(false, start);
            assert_eq!(presence.tick(at(start, 5_000)), Some(Action::Pause));
            assert_eq!(presence.seen(true, at(start, 10_000)), Some(Action::Resume));
        }
    }

    #[tokio::test]
    async fn the_task_pauses_after_the_wait_and_resumes_on_return() {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let paused = Arc::new(AtomicUsize::new(0));
        let resumed = Arc::new(AtomicUsize::new(0));
        let (p, r) = (paused.clone(), resumed.clone());
        let task = tokio::spawn(run(
            rx,
            Duration::from_millis(100),
            move || {
                p.fetch_add(1, Ordering::SeqCst);
            },
            move || {
                r.fetch_add(1, Ordering::SeqCst);
            },
        ));

        tx.send(false).unwrap();
        tokio::time::sleep(Duration::from_millis(40)).await;
        assert_eq!(paused.load(Ordering::SeqCst), 0, "paused before the wait");
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(paused.load(Ordering::SeqCst), 1);
        assert_eq!(resumed.load(Ordering::SeqCst), 0);

        tx.send(true).unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(resumed.load(Ordering::SeqCst), 1);
        drop(tx);
        task.await.unwrap();
    }

    #[tokio::test]
    async fn the_task_does_not_pause_for_a_quick_look_away() {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let paused = Arc::new(AtomicUsize::new(0));
        let p = paused.clone();
        let task = tokio::spawn(run(
            rx,
            Duration::from_millis(150),
            move || {
                p.fetch_add(1, Ordering::SeqCst);
            },
            || {},
        ));
        tx.send(false).unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        tx.send(true).unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(paused.load(Ordering::SeqCst), 0);
        drop(tx);
        task.await.unwrap();
    }
}
