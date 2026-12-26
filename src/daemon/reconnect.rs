//! Deciding what to do with a stream that ended without the user stopping it.
//!
//! The computer's lock or sleep explains a closed stream and is always followed by a restart. A
//! Wi-Fi link that dropped is restarted too, when the user asked for it: a phone or tablet whose
//! app went to the background drops it, and announces itself again once it is back. Anything else
//! (the screen-sharing control of the desktop, a cable pulled out) is only reported.

use std::time::Duration;

/// How long a device is waited for before giving up on it.
pub const GIVE_UP: Duration = Duration::from_secs(600);
/// How long to wait for the desktop to announce a lock before calling a closure unexplained.
pub const SETTLE: Duration = Duration::from_secs(8);
/// How long a dropped link is left alone before connecting again, so that the device has
/// withdrawn its old announcement and the new one is what is seen.
pub const LET_GO: Duration = Duration::from_secs(3);

/// What ended the stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    /// The portal session closed, for instance from the desktop's screen-sharing control.
    Portal,
    /// The Wi-Fi link to the device dropped.
    Link,
}

/// What is known about a stream that ended.
pub struct Situation {
    pub cause: Cause,
    /// Time since it ended.
    pub elapsed: Duration,
    /// Whether the computer's lock or sleep explains it.
    pub explained_by_away: bool,
    /// Whether the computer is locked or asleep right now.
    pub away_now: bool,
    /// Whether the device is on the network and can be streamed to.
    pub reachable: bool,
    /// The user's choice to reconnect after a Wi-Fi link drops.
    pub auto_reconnect: bool,
}

/// What to do about a stream whose Wi-Fi link dropped.
#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Look again at the next poll.
    Wait,
    /// Start the stream again.
    Start,
    /// Stop waiting for the device, without a word.
    GiveUp,
    /// Tell the user it stopped.
    Report,
}

pub fn judge(s: &Situation) -> Verdict {
    let comes_back = s.explained_by_away || (s.cause == Cause::Link && s.auto_reconnect);
    if !comes_back {
        return if s.elapsed > SETTLE {
            Verdict::Report
        } else {
            Verdict::Wait
        };
    }
    if s.elapsed > GIVE_UP {
        return Verdict::GiveUp;
    }
    let let_go = s.explained_by_away || s.elapsed >= LET_GO;
    if !s.away_now && s.reachable && let_go {
        Verdict::Start
    } else {
        Verdict::Wait
    }
}

/// How long a stream waits for its link to come back with the display kept, before it is
/// stopped and made again from scratch.
pub const HOLD: Duration = Duration::from_secs(60);

/// What to do with a stream that is waiting for its link.
#[derive(Debug, PartialEq, Eq)]
pub enum HoldVerdict {
    /// Look again at the next poll.
    Wait,
    /// Open a new link and put it in place of the old one.
    Attach,
    /// Stop waiting: stop the stream, and start it again from scratch once the device is back.
    GiveUp,
}

/// `elapsed` is the time since the link dropped; `reachable`, whether the device can be reached.
pub fn judge_hold(elapsed: Duration, reachable: bool, away_now: bool) -> HoldVerdict {
    if elapsed >= HOLD {
        HoldVerdict::GiveUp
    } else if reachable && !away_now && elapsed >= LET_GO {
        HoldVerdict::Attach
    } else {
        HoldVerdict::Wait
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link_dropped(seconds: u64) -> Situation {
        Situation {
            cause: Cause::Link,
            elapsed: Duration::from_secs(seconds),
            explained_by_away: false,
            away_now: false,
            reachable: true,
            auto_reconnect: true,
        }
    }

    #[test]
    fn a_dropped_link_is_restarted_once_the_device_is_back() {
        assert_eq!(judge(&link_dropped(5)), Verdict::Start);
    }

    #[test]
    fn a_dropped_link_is_left_alone_for_a_moment() {
        assert_eq!(judge(&link_dropped(1)), Verdict::Wait);
    }

    #[test]
    fn a_device_that_is_not_back_is_waited_for() {
        let s = Situation {
            reachable: false,
            ..link_dropped(120)
        };
        assert_eq!(judge(&s), Verdict::Wait);
    }

    #[test]
    fn a_device_that_never_returns_is_given_up_on() {
        let s = Situation {
            reachable: false,
            ..link_dropped(601)
        };
        assert_eq!(judge(&s), Verdict::GiveUp);
    }

    #[test]
    fn without_the_choice_a_dropped_link_is_only_reported() {
        let s = Situation {
            auto_reconnect: false,
            ..link_dropped(9)
        };
        assert_eq!(judge(&s), Verdict::Report);
        let s = Situation {
            auto_reconnect: false,
            ..link_dropped(2)
        };
        assert_eq!(judge(&s), Verdict::Wait);
    }

    #[test]
    fn a_closed_portal_session_is_never_restarted_by_the_choice() {
        let s = Situation {
            cause: Cause::Portal,
            ..link_dropped(20)
        };
        assert_eq!(judge(&s), Verdict::Report);
    }

    #[test]
    fn the_lock_still_restarts_whatever_the_choice() {
        for cause in [Cause::Portal, Cause::Link] {
            let s = Situation {
                cause,
                explained_by_away: true,
                auto_reconnect: false,
                ..link_dropped(1)
            };
            assert_eq!(judge(&s), Verdict::Start);
        }
    }

    #[test]
    fn nothing_restarts_while_the_computer_is_still_away() {
        let s = Situation {
            explained_by_away: true,
            away_now: true,
            ..link_dropped(30)
        };
        assert_eq!(judge(&s), Verdict::Wait);
        let s = Situation {
            away_now: true,
            ..link_dropped(30)
        };
        assert_eq!(judge(&s), Verdict::Wait);
    }

    #[test]
    fn a_held_stream_takes_a_new_link_once_the_device_is_back() {
        let secs = Duration::from_secs;
        assert_eq!(judge_hold(secs(1), true, false), HoldVerdict::Wait);
        assert_eq!(judge_hold(secs(5), true, false), HoldVerdict::Attach);
        assert_eq!(judge_hold(secs(5), false, false), HoldVerdict::Wait);
        assert_eq!(judge_hold(secs(5), true, true), HoldVerdict::Wait);
    }

    #[test]
    fn a_held_stream_is_given_up_after_a_while_whatever_the_device_does() {
        let late = HOLD + Duration::from_secs(1);
        assert_eq!(judge_hold(late, true, false), HoldVerdict::GiveUp);
        assert_eq!(judge_hold(late, false, false), HoldVerdict::GiveUp);
    }
}
