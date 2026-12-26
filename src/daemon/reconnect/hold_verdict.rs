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
