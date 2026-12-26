use std::time::Duration;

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

impl HoldVerdict {
    /// `elapsed` is the time since the link dropped; `reachable`, whether the device can be reached.
    pub fn judge(elapsed: Duration, reachable: bool, away_now: bool) -> Self {
        if elapsed >= super::HOLD {
            Self::GiveUp
        } else if reachable && !away_now && elapsed >= super::LET_GO {
            Self::Attach
        } else {
            Self::Wait
        }
    }
}
