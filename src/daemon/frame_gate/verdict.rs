/// What to do with one encoded frame.
#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Send it.
    Send,
    /// Do not send it. `ask_for_key_frame` is set when the encoder should be asked for one now.
    Drop { ask_for_key_frame: bool },
}
