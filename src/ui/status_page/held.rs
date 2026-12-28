//! Streams waiting for a new link. When a Wi-Fi link drops but the display is still there, the
//! stream is held for a minute instead of torn down, so the windows on it stay where they are.

use super::*;

impl ConnectionStatusPage {
    /// Streams whose Wi-Fi link dropped while their display is still there, as when the app on
    /// the device goes to the background, wait for a new link instead of being torn down, so
    /// that the windows on the display stay where they are. Only when the user asked for
    /// reconnection and the computer isn't locked or asleep, which have their own way.
    pub(super) fn hold_dropped_links(&self) {
        let imp = self.imp();
        if crate::daemon::away::is_away() {
            return;
        }
        let mut held = Vec::new();
        for (serial, daemon) in imp.daemons.borrow_mut().iter_mut() {
            if daemon.can_hold() && self.options_for(serial).reconnect {
                daemon.hold();
                held.push(serial.clone());
            }
        }
        for serial in held {
            self.notify_status(
                i18n::tr("waiting_for_device"),
                &format!("waiting-{}", serial),
            );
        }
    }

    /// For each held stream: puts a new link in place once the device can be reached, or gives
    /// up when it takes too long or the screen changed size, and makes the stream again from
    /// scratch, as for any other dropped link.
    pub(super) fn settle_held_streams(&self, devices: &[String]) {
        use crate::daemon::reconnect::HoldVerdict;
        let imp = self.imp();
        let away_now = crate::daemon::away::is_away();
        let mut attach = Vec::new();
        let mut give_up = Vec::new();
        for (serial, daemon) in imp.daemons.borrow().iter() {
            let Some(elapsed) = daemon.held_for() else {
                continue;
            };
            if imp.reattaching.borrow().contains(serial) {
                continue;
            }
            let reachable = devices.contains(serial) && crate::daemon::is_available(serial);
            match HoldVerdict::judge(elapsed, reachable, away_now) {
                HoldVerdict::Wait => {}
                HoldVerdict::Attach => attach.push(serial.clone()),
                HoldVerdict::GiveUp => give_up.push(serial.clone()),
            }
        }
        for serial in give_up {
            self.abandon_held_stream(serial);
        }
        for serial in attach {
            let Some(target) = imp
                .daemons
                .borrow()
                .get(&serial)
                .and_then(|d| d.link_target())
            else {
                continue;
            };
            imp.reattaching.borrow_mut().insert(serial.clone());
            let page = self.downgrade();
            glib::MainContext::default().spawn_local(async move {
                let _guard = TOKIO_RT.enter();
                let opened = target.open().await;
                let Some(page) = page.upgrade() else {
                    return;
                };
                page.imp().reattaching.borrow_mut().remove(&serial);
                let installed = {
                    let mut daemons = page.imp().daemons.borrow_mut();
                    match (daemons.get_mut(&serial), opened) {
                        (Some(daemon), Ok(opened)) if daemon.held_for().is_some() => {
                            daemon.install_link(opened).map_err(|e| e.to_string())
                        }
                        (Some(_), Ok(opened)) => {
                            drop(opened);
                            Ok(())
                        }
                        (Some(_), Err(e)) => Err(e.to_string()),
                        (None, _) => Ok(()),
                    }
                };
                if let Err(reason) = installed {
                    tracing::info!(
                        "The held stream of {} could not be resumed: {}",
                        serial,
                        reason
                    );
                    // The next poll tries again until `HOLD` runs out, except when the screen
                    // changed size, which no new link fixes.
                    if reason.contains("not the size") {
                        page.abandon_held_stream(serial);
                    }
                }
            });
        }
    }

    /// Tears a held stream down and lets the usual restart path make it again.
    fn abandon_held_stream(&self, serial: String) {
        let daemons = self.imp().daemons.clone();
        let to_restart = self.imp().to_restart.clone();
        glib::MainContext::default().spawn_local(async move {
            let _guard = TOKIO_RT.enter();
            let daemon = daemons.borrow_mut().remove(&serial);
            if let Some(mut daemon) = daemon {
                daemon.stop_stream_expecting_return().await;
                to_restart.borrow_mut().insert(
                    serial,
                    Closed {
                        at: std::time::Instant::now(),
                        cause: Cause::Link,
                    },
                );
            }
        });
    }
}
