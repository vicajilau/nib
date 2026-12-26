use crate::daemon::DaemonError;
use ashpd::desktop::remote_desktop::{DeviceType, RemoteDesktop, SelectDevicesOptions};
use ashpd::desktop::screencast::{CursorMode, Screencast, SelectSourcesOptions, SourceType};
use ashpd::desktop::{PersistMode, Session};
use futures_util::StreamExt;
use std::os::fd::{AsRawFd, OwnedFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Selects how the streamed display is exposed on the GNOME desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayMode {
    /// Creates a new independent Virtual Display in GNOME (Extended Desktop).
    Extend,
    /// Captures an existing physical monitor (Screen Mirroring).
    Mirror,
}

/// The portal session behind a virtual or mirrored display.
#[derive(Default)]
pub struct VirtualMonitorManager {
    pipewire_fd: Option<OwnedFd>,
    // `Arc`-wrapped so a background task can hold its own handle to await the `Closed` signal
    // for the session's full lifetime without borrowing from `self`.
    session: Option<Arc<Session<RemoteDesktop>>>,
    /// Set by a background watcher when the portal session's `Closed` signal fires - e.g. the
    /// user stops sharing from GNOME Shell's own screen-sharing system indicator rather than
    /// nib's "Stop stream" button.
    session_closed: Arc<AtomicBool>,
}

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

/// What the system remembers is what the user allowed in its dialog, and a session asked for
/// without the clipboard doesn't carry it: a permission remembered from one is no use to the
/// other, so each has its own name.
fn permission_name(mode: DisplayMode, clipboard: bool) -> &'static str {
    match (mode, clipboard) {
        (DisplayMode::Mirror, false) => "display-mirror",
        (DisplayMode::Extend, false) => "display-extend",
        (DisplayMode::Mirror, true) => "display-mirror-clipboard",
        (DisplayMode::Extend, true) => "display-extend-clipboard",
    }
}

/// Asks for the clipboard to be shared through the session; says whether it was granted.
async fn share_clipboard(session: &Session<RemoteDesktop>) -> bool {
    match super::clipboard::request_for(session).await {
        Ok(()) => true,
        Err(e) => {
            tracing::warn!("The portal wouldn't share the clipboard: {e}");
            false
        }
    }
}

/// Sets `closed` when the session is closed from outside. Without this, nib never learns that
/// it was (the system's screen-sharing control, say) and keeps showing the stream as active.
fn watch_for_close(session: Arc<Session<RemoteDesktop>>, closed: Arc<AtomicBool>) {
    tokio::spawn(async move {
        match session.receive_closed().await {
            Ok(mut stream) => {
                if stream.next().await.is_some() {
                    tracing::info!(
                        "Portal session closed externally (e.g. system screen-sharing control)"
                    );
                    closed.store(true, Ordering::SeqCst);
                }
            }
            Err(e) => {
                tracing::warn!(
                    "Failed to subscribe to portal session Closed signal; external stops won't be detected: {e}"
                );
            }
        }
    });
}

impl VirtualMonitorManager {
    /// Opens a portal session capturing a new virtual monitor (`Extend`) or an existing one
    /// (`Mirror`), with touch and pointer injection.
    pub async fn create_display(
        &mut self,
        mode: DisplayMode,
        clipboard: bool,
    ) -> Result<Display, DaemonError> {
        let remote_desktop = RemoteDesktop::new().await?;
        let session = remote_desktop.create_session(Default::default()).await?;

        let purpose = permission_name(mode, clipboard);
        let remembered = super::permission::load(purpose);
        tracing::debug!(
            "Remembered permission for {purpose}: {}",
            remembered.is_some()
        );
        remote_desktop
            .select_devices(
                &session,
                SelectDevicesOptions::default()
                    .set_devices(DeviceType::POINTER | DeviceType::TOUCHSCREEN)
                    .set_persist_mode(PersistMode::ExplicitlyRevoked)
                    .set_restore_token(remembered.as_deref()),
            )
            .await?;

        // Restricted to the type matching nib's own Mirror/Extend selection, so the dialog
        // can't silently override the app's setting.
        let requested = match mode {
            DisplayMode::Mirror => SourceType::MONITOR,
            DisplayMode::Extend => SourceType::VIRTUAL,
        };
        let screencast = Screencast::new().await?;
        screencast
            .select_sources(
                &session,
                SelectSourcesOptions::default()
                    .set_cursor_mode(CursorMode::EMBEDDED)
                    .set_sources(requested)
                    .set_multiple(false),
            )
            .await?;

        // The clipboard has to be asked for before the session starts, so the dialog the user
        // answers names it. Without it the stream goes on, only without a shared clipboard.
        let granted_clipboard = clipboard && share_clipboard(&session).await;

        let response = remote_desktop
            .start(&session, None, Default::default())
            .await?
            .response()?;
        tracing::debug!(
            "Portal restore token for {purpose}: {}",
            response.restore_token().is_some()
        );
        // A session that was asked for the clipboard and didn't get it must not leave a
        // permission behind under the name of one that has it.
        if clipboard == granted_clipboard {
            super::permission::save(purpose, response.restore_token());
        }
        let stream = response
            .streams()
            .first()
            .ok_or_else(|| DaemonError::other("The portal granted no stream"))?;

        let fd = screencast
            .open_pipe_wire_remote(&session, Default::default())
            .await?;
        let pipewire_fd = fd.as_raw_fd();
        self.pipewire_fd = Some(fd);

        let eis = remote_desktop
            .connect_to_eis(&session, Default::default())
            .await?;

        let session = Arc::new(session);
        let granted = Display {
            node_id: stream.pipe_wire_node_id(),
            pipewire_fd,
            mode: match stream.source_type() {
                Some(SourceType::MONITOR) => DisplayMode::Mirror,
                Some(SourceType::VIRTUAL) => DisplayMode::Extend,
                _ => mode,
            },
            eis,
            mapping_id: stream.mapping_id().map(str::to_owned),
            session: session.clone(),
            clipboard: granted_clipboard,
        };
        tracing::info!(
            "Portal granted node {} ({:?})",
            granted.node_id,
            granted.mode
        );

        self.session_closed.store(false, Ordering::SeqCst);
        watch_for_close(session.clone(), self.session_closed.clone());

        self.session = Some(session);
        Ok(granted)
    }

    /// Reports whether the portal session was closed externally (see `session_closed`).
    pub fn is_session_closed(&self) -> bool {
        self.session_closed.load(Ordering::SeqCst)
    }

    /// Tears down the portal session.
    pub async fn destroy_display(&mut self) {
        tracing::info!("Destroying Display Session");
        if let Some(session) = self.session.take() {
            let _ = session.close().await;
        }
        self.pipewire_fd = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_of_session_remembers_its_own_permission() {
        let names: std::collections::HashSet<_> = [
            (DisplayMode::Mirror, false),
            (DisplayMode::Extend, false),
            (DisplayMode::Mirror, true),
            (DisplayMode::Extend, true),
        ]
        .into_iter()
        .map(|(mode, clipboard)| permission_name(mode, clipboard))
        .collect();
        assert_eq!(names.len(), 4);
        assert_eq!(
            permission_name(DisplayMode::Extend, true),
            "display-extend-clipboard"
        );
    }

    #[test]
    fn daemon_error_is_cancelled_only_for_a_cancelled_portal_response() {
        let cancelled = DaemonError::from(ashpd::Error::Response(
            ashpd::desktop::ResponseError::Cancelled,
        ));
        assert!(cancelled.is_cancelled());

        let other_portal_error =
            DaemonError::from(ashpd::Error::Response(ashpd::desktop::ResponseError::Other));
        assert!(!other_portal_error.is_cancelled());

        let generic_error = DaemonError::other("something else went wrong");
        assert!(!generic_error.is_cancelled());
    }
}
