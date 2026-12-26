use super::Link;
use crate::daemon::mux;

/// A link that was opened, with what the device said about itself when it did.
pub struct OpenedLink {
    pub(in crate::daemon) link: Link,
    pub(crate) hello: mux::DeviceHello,
}
