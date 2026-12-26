use super::{Cause, Verdict};
use std::time::Duration;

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

impl Situation {
    /// What to do with the stream: wait, start it again, give up on it, or tell the user.
    pub fn judge(&self) -> Verdict {
        let comes_back =
            self.explained_by_away || (self.cause == Cause::Link && self.auto_reconnect);
        if !comes_back {
            return if self.elapsed > super::SETTLE {
                Verdict::Report
            } else {
                Verdict::Wait
            };
        }
        if self.elapsed > super::GIVE_UP {
            return Verdict::GiveUp;
        }
        let let_go = self.explained_by_away || self.elapsed >= super::LET_GO;
        if !self.away_now && self.reachable && let_go {
            Verdict::Start
        } else {
            Verdict::Wait
        }
    }
}
