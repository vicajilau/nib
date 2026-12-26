/// What ended the stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    /// The portal session closed, for instance from the desktop's screen-sharing control.
    Portal,
    /// The Wi-Fi link to the device dropped.
    Link,
}
