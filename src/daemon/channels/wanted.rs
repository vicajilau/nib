use crate::daemon::camera::Facing;

/// What the user asked of the channels when the stream started.
pub(crate) struct Wanted {
    pub speaker: bool,
    pub microphone: bool,
    /// Which of the device's cameras it is to be, or `None` if it is not to be one.
    pub camera: Option<Facing>,
}
