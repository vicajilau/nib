use super::DisplayMode;
use ashpd::desktop::remote_desktop::RemoteDesktop;
use ashpd::desktop::Session;
use std::os::fd::OwnedFd;
use std::sync::Arc;

/// What the compositor granted for a new display session.
pub struct Display {
    /// PipeWire node carrying the captured video.
    pub node_id: u32,
    /// PipeWire remote to open that node on, owned by the `VirtualMonitorManager`.
    pub pipewire_fd: i32,
    /// May differ from the requested mode if the user picked another source in the dialog.
    pub mode: DisplayMode,
    /// libei connection for injecting input.
    pub eis: OwnedFd,
    /// Identifies the captured output among the libei regions.
    pub mapping_id: Option<String>,
    /// The portal session, which the clipboard is shared through.
    pub session: Arc<Session<RemoteDesktop>>,
    /// Whether the session was granted the clipboard.
    pub clipboard: bool,
}
