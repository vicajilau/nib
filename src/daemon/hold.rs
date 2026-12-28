//! Keeping a stream alive while its link is down. When the link drops but the display is still
//! there, as when the app on an iPhone goes to the background, the stream waits for a new link
//! instead of being torn down, so the windows on the display stay where they are.

use super::link::{Link, LinkTarget, OpenedLink};
use super::{landscape_even, DaemonError, NibDaemon};

impl NibDaemon {
    /// Whether the stream's Wi-Fi link dropped, as when the app on the device goes to the
    /// background. A cable or a closed portal session is not this.
    pub fn lost_wifi_link(&self) -> bool {
        matches!(&self.link, Some(Link::Wifi(bridge)) if !bridge.is_alive())
    }

    /// Whether the stream's link, of any kind, is down: a Wi-Fi link that dropped or a cable that
    /// was pulled out. The portal session being closed from outside is not this.
    pub fn lost_link(&self) -> bool {
        self.link.as_ref().is_some_and(|link| !link.is_alive())
    }

    fn portal_alive(&self) -> bool {
        self.vm_manager
            .as_ref()
            .is_none_or(|vm_mgr| !vm_mgr.is_session_closed())
    }

    /// Whether the stream can wait for its link to come back: the link dropped but the display
    /// is still there, so a new link can take its place and the windows stay where they are.
    pub fn can_hold(&self) -> bool {
        can_hold(
            self.is_streaming,
            self.held_since.is_some(),
            self.link_target.is_some(),
            self.lost_wifi_link(),
            self.portal_alive(),
        )
    }

    /// Lets go of the dropped link and waits for another. The capture stops, as there is nobody
    /// to send it to; the display, the sound and the input stay.
    pub fn hold(&mut self) {
        if let Some(mut link) = self.link.take() {
            link.stop();
        }
        self.congestion.follow(None);
        if let Some(capture) = self.pipeline.as_ref().and_then(|p| p.handle()) {
            capture.pause();
        }
        self.held_since = Some(std::time::Instant::now());
        tracing::info!("The link dropped; holding the stream for a new one");
    }

    /// How long the stream has been waiting for a link, if it is.
    pub fn held_for(&self) -> Option<std::time::Duration> {
        self.held_since.map(|since| since.elapsed())
    }

    /// What it takes to open the link again.
    pub fn link_target(&self) -> Option<LinkTarget> {
        self.link_target.clone()
    }

    /// Puts a new link in place of the one that dropped, and starts the video again from a key
    /// frame. A device whose screen changed size in the meantime, as when it was turned around,
    /// needs a stream of its own size, so the link is refused and the stream has to be made
    /// again.
    pub fn install_link(&mut self, opened: OpenedLink) -> Result<(), DaemonError> {
        let mut opened = opened;
        let size = landscape_even(opened.hello.width, opened.hello.height);
        if self.link_target.as_ref().is_none_or(|t| t.size != size) {
            opened.link.stop();
            return Err(DaemonError::other(
                "The device's screen is not the size the stream was made for",
            ));
        }
        self.congestion.follow(Some(opened.link.congestion()));
        self.link = Some(opened.link);
        self.held_since = None;
        if let Some(capture) = self.pipeline.as_ref().and_then(|p| p.handle()) {
            capture.resume();
        }
        tracing::info!("A new link took the place of the one that dropped");
        Ok(())
    }

    /// Reports whether this stream's portal session is still open. `false` means it was closed
    /// by something other than `stop_stream` - most notably GNOME Shell's own screen-sharing
    /// system indicator - so the caller should tear the daemon down.
    pub fn is_session_alive(&self) -> bool {
        let link_up = self.link.as_ref().is_none_or(Link::is_alive);
        link_up && self.portal_alive()
    }
}

/// Whether a stream can wait for its link: it is running and not already waiting, it knows how to
/// open the link again, and the link that dropped was a Wi-Fi one while the display is still there.
fn can_hold(
    streaming: bool,
    already_held: bool,
    can_reopen: bool,
    lost_wifi_link: bool,
    portal_alive: bool,
) -> bool {
    streaming && !already_held && can_reopen && lost_wifi_link && portal_alive
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_running_stream_that_lost_its_wifi_link_waits_for_a_new_one() {
        assert!(can_hold(true, false, true, true, true));
    }

    #[test]
    fn each_missing_condition_keeps_the_stream_from_waiting() {
        assert!(!can_hold(false, false, true, true, true), "not streaming");
        assert!(!can_hold(true, true, true, true, true), "already waiting");
        assert!(!can_hold(true, false, false, true, true), "cannot reopen");
        assert!(
            !can_hold(true, false, true, false, true),
            "link did not drop"
        );
        assert!(!can_hold(true, false, true, true, false), "display is gone");
    }
}
