use super::open_link;
use super::OpenedLink;
use crate::daemon::auth::Token;
use crate::daemon::DaemonError;
use std::collections::HashMap;

/// What it takes to reach the device again the way the stream was started.
#[derive(Clone)]
pub struct LinkTarget {
    pub(crate) serial_key: String,
    pub(crate) ports: HashMap<u16, u16>,
    pub(crate) token: Token,
    /// The size the stream was made for, as the device reported it.
    pub(crate) size: (u32, u32),
}

impl LinkTarget {
    /// Opens the link again, to the same device with the same ports and token, so that what
    /// still serves them on this computer takes it as the one it had.
    pub async fn open(self) -> Result<OpenedLink, DaemonError> {
        open_link(self.serial_key, self.ports, self.token).await
    }
}
