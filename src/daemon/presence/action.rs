/// What to do with the capture when the device's screen goes in or out of view.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    /// The screen has been out of view for longer than the grace period: stop capturing.
    Pause,
    /// The screen is back in view: capture again.
    Resume,
}
