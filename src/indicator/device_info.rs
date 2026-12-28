/// Metadata representing a connected mobile device and its active video streaming state.
#[derive(Clone, Debug, PartialEq)]
pub struct DeviceInfo {
    pub serial: String,
    pub name: String,
    pub is_tablet: bool,
    /// Whether it is a computer that is a display: no camera or microphone to offer it.
    pub is_computer: bool,
    pub is_streaming: bool,
    /// Whether it can be streamed to right now (a paired Wi-Fi device may be off the network).
    pub available: bool,
    /// Whether it is waiting to be paired rather than to be streamed to.
    pub pairing: bool,
}
