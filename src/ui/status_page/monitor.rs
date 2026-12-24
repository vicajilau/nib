//! Watching for devices and remembering which way of reaching each one the user chose.

use super::*;

impl ConnectionStatusPage {
    /// Polls the device list every 3 seconds on the Tokio runtime and applies updates on the
    /// GTK main thread.
    pub(super) fn start_device_monitoring(&self) {
        let self_weak = self.downgrade();
        glib::timeout_add_seconds_local(3, move || {
            let page = match self_weak.upgrade() {
                Some(p) => p,
                None => return glib::ControlFlow::Break,
            };

            let self_weak_async = page.downgrade();
            glib::MainContext::default().spawn_local(async move {
                let devices = TOKIO_RT
                    .spawn_blocking(crate::daemon::list_device_groups)
                    .await
                    .unwrap_or_default();

                if let Some(page) = self_weak_async.upgrade() {
                    page.handle_device_update(devices).await;
                }
            });

            glib::ControlFlow::Continue
        });
    }

    /// Settles the streams that ended without the user stopping them, as `reconnect::judge`
    /// decides: those the computer's lock or sleep explains, and Wi-Fi links that dropped when
    /// the user asked for them to be reconnected, are started again once the device can be
    /// reached; a device that doesn't return soon is given up on; the others are reported.
    fn restart_after_away(&self, devices: &[String]) {
        use crate::daemon::reconnect::{judge, Situation, Verdict};
        let imp = self.imp();
        let auto_reconnect = imp.reconnect_row.is_active();
        let mut to_start = Vec::new();
        let mut reports = Vec::new();
        {
            let mut waiting = imp.to_restart.borrow_mut();
            waiting.retain(|serial, closed| {
                let verdict = judge(&Situation {
                    cause: closed.cause,
                    elapsed: closed.at.elapsed(),
                    explained_by_away: crate::daemon::away::explains_a_closed_stream(closed.at),
                    away_now: crate::daemon::away::is_away(),
                    reachable: devices.contains(serial) && crate::daemon::is_available(serial),
                    auto_reconnect,
                });
                match verdict {
                    Verdict::Wait => true,
                    Verdict::GiveUp => false,
                    Verdict::Start => {
                        to_start.push(serial.clone());
                        false
                    }
                    Verdict::Report => {
                        reports.push((serial.clone(), closed.cause));
                        false
                    }
                }
            });
        }
        for (serial, cause) in reports {
            let message = match cause {
                Cause::Link => i18n::tr("device_disconnected"),
                Cause::Portal => i18n::tr("stream_stopped_externally"),
            };
            self.notify_user(
                &format!("{} ({})", message, serial),
                &format!("external-stop-{}", serial),
            );
        }
        for serial in to_start {
            if imp.daemons.borrow().contains_key(&serial) {
                continue;
            }
            tracing::info!("Starting the stream for {} again", serial);
            self.toggle_stream_for_device(&serial);
        }
    }

    /// Reconciles the latest device list against known state: stops streams for unplugged
    /// devices, resolves display names/form factor for new devices, and rebuilds the device
    /// rows and tray indicator only if the device set actually changed.
    async fn handle_device_update(&self, groups: Vec<crate::daemon::grouping::Group>) {
        let imp = self.imp();
        let mut devices: Vec<String> = groups.iter().flat_map(|g| g.keys.clone()).collect();
        devices.sort();

        // Detect streams whose portal session was closed externally - most notably GNOME
        // Shell's own screen-sharing system indicator ("Turn Off" button) - rather than
        // through nib's "Stop stream" control. Without this, `is_streaming` stays stuck true
        // and the device keeps showing as connected even though the phone/tablet already
        // disconnected on its end.
        let externally_stopped_serials: Vec<(String, Cause)> = {
            let daemons = imp.daemons.borrow();
            daemons
                .iter()
                .filter(|(_, d)| d.is_streaming && !d.is_session_alive())
                .map(|(serial, d)| {
                    let cause = if d.lost_wifi_link() {
                        Cause::Link
                    } else {
                        Cause::Portal
                    };
                    (serial.clone(), cause)
                })
                .collect()
        };

        if !externally_stopped_serials.is_empty() {
            let daemons_ref = imp.daemons.clone();
            let to_restart = imp.to_restart.clone();
            let waiting_notice = (imp.reconnect_row.is_active() && !crate::daemon::away::is_away())
                .then(|| self.downgrade());

            glib::MainContext::default().spawn_local(async move {
                let _guard = TOKIO_RT.enter();
                for (serial, cause) in externally_stopped_serials {
                    let daemon_opt = {
                        let mut map = daemons_ref.borrow_mut();
                        map.remove(&serial)
                    };
                    if let Some(mut daemon) = daemon_opt {
                        tracing::info!(
                            "Stream for device {} was stopped externally (system screen-sharing control), tearing down",
                            serial
                        );
                        daemon.stop_stream().await;
                        // Whether it was the lock or the user is decided a few polls later, as
                        // the lock can be announced after the session has closed.
                        if cause == Cause::Link {
                            if let Some(page) = waiting_notice.as_ref().and_then(|p| p.upgrade()) {
                                page.notify_status(
                                    i18n::tr("waiting_for_device"),
                                    &format!("waiting-{}", serial),
                                );
                            }
                        }
                        to_restart.borrow_mut().insert(
                            serial,
                            Closed {
                                at: std::time::Instant::now(),
                                cause,
                            },
                        );
                    }
                }
            });
        }

        self.restart_after_away(&devices);

        // Detect devices that were unplugged and stop their active stream daemons
        let unplugged_serials: Vec<String> = {
            let daemons = imp.daemons.borrow();
            daemons
                .keys()
                .filter(|s| !devices.contains(s))
                .cloned()
                .collect()
        };

        if !unplugged_serials.is_empty() {
            let daemons_ref = imp.daemons.clone();
            let self_weak = self.downgrade();
            let unplugged_clone = unplugged_serials.clone();

            glib::MainContext::default().spawn_local(async move {
                let _guard = TOKIO_RT.enter();
                for serial in unplugged_clone {
                    let mut daemon_opt = {
                        let mut map = daemons_ref.borrow_mut();
                        map.remove(&serial)
                    };
                    if let Some(mut daemon) = daemon_opt.take() {
                        tracing::info!("Device {} unplugged, stopping stream daemon", serial);
                        daemon.stop_stream().await;
                        if let Some(page) = self_weak.upgrade() {
                            page.notify_user(
                                &format!("{} ({})", i18n::tr("device_disconnected"), serial),
                                &format!("unplug-{}", serial),
                            );
                        }
                    }
                }
            });
        }

        *imp.known_devices.borrow_mut() = devices.clone();
        let streaming: Vec<String> = imp.daemons.borrow().keys().cloned().collect();
        imp.port_slots
            .borrow_mut()
            .release_unused(&devices, &streaming);

        let mut device_infos = Vec::new();
        for serial in &devices {
            let cached_opt = imp.cached_details.borrow().get(serial).cloned();
            let (name, is_tablet) = if let Some(cached) = cached_opt {
                cached
            } else {
                let s_clone = serial.clone();
                let fetched = TOKIO_RT
                    .spawn_blocking(move || crate::daemon::device_details(&s_clone))
                    .await
                    .unwrap_or_else(|_| (format!("Android Device ({})", serial), true));

                imp.cached_details
                    .borrow_mut()
                    .insert(serial.clone(), fetched.clone());
                fetched
            };

            let is_streaming = imp
                .daemons
                .borrow()
                .get(serial)
                .map(|d| d.is_streaming)
                .unwrap_or(false);

            device_infos.push(DeviceInfo {
                serial: serial.clone(),
                name,
                is_tablet,
                is_streaming,
                available: crate::daemon::is_available(serial),
                pairing: crate::daemon::is_pairing_candidate(serial),
            });
        }

        let views: Vec<GroupView> = groups
            .iter()
            .map(|g| GroupView {
                id: g.id.clone(),
                members: g
                    .keys
                    .iter()
                    .filter_map(|k| device_infos.iter().find(|i| &i.serial == k).cloned())
                    .collect(),
            })
            .filter(|v| !v.members.is_empty())
            .collect();

        if *imp.cached_device_infos.borrow() != views {
            *imp.cached_device_infos.borrow_mut() = views.clone();
            self.render(&views);
        }
    }

    /// The way of reaching a device the user chose for it, if any: this run's choice, else the
    /// one remembered from earlier runs.
    pub(super) fn preferred_medium(&self, group: &str) -> Option<String> {
        self.imp()
            .chosen_medium
            .borrow()
            .get(group)
            .cloned()
            .or_else(|| settings::load_preferred_medium(group))
    }

    /// Switches a device to another way of reaching it and remembers the choice. Only offered
    /// while nothing is streaming to it.
    pub(super) fn choose_medium(&self, group: &str, to: &str) {
        self.imp()
            .chosen_medium
            .borrow_mut()
            .insert(group.to_string(), to.to_string());
        settings::save_preferred_medium(group, to);
        let views = self.imp().cached_device_infos.borrow().clone();
        self.render(&views);
    }
}
