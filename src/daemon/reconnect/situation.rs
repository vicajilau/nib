use super::Cause;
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
