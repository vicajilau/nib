use crate::daemon::camera::Facing;
use crate::daemon::virtual_monitor::DisplayMode;

/// How the computer works with one device: what its stream shows and what else it carries.
/// Each device has its own, chosen the first time it is started and changed from its row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceOptions {
    /// Whether the device extends the desktop or mirrors the main screen.
    pub mode: DisplayMode,
    /// Whether the device is also a speaker for the computer's sound. On unless turned off: it
    /// only adds an output to the sound settings and changes nothing until it is chosen there.
    pub speaker: bool,
    /// Whether the device is also a microphone for the computer. Off unless turned on: it
    /// listens to the room, so it only does so when asked.
    pub microphone: bool,
    /// Whether the device is also a webcam for the computer. Off unless turned on: it films
    /// whatever is in front of it, so it only does so when asked.
    pub camera: bool,
    /// Which of the device's cameras it is, when it is one. It is kept even while the camera is
    /// off, so that turning it on again finds the same one. The front one is what a video call
    /// is made with.
    pub camera_facing: Facing,
    /// Whether the clipboard is shared with the device. Off unless turned on: what is copied is
    /// often private.
    pub clipboard: bool,
    /// Whether a Wi-Fi stream is started again by itself when its link drops and the device comes
    /// back. On unless turned off: the app on an iPhone or iPad stops serving whenever it leaves
    /// the screen, and what the user wants then is to find the stream again.
    pub reconnect: bool,
}

impl Default for DeviceOptions {
    fn default() -> Self {
        Self {
            mode: DisplayMode::Extend,
            speaker: true,
            microphone: false,
            camera: false,
            camera_facing: Facing::Front,
            clipboard: false,
            reconnect: true,
        }
    }
}
