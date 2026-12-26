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
