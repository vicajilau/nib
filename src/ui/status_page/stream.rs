//! Starting and stopping streams, pairing, and the sound switches.

use super::*;

/// Which of the extras a stream was asked to start with could not be made.
struct Unavailable {
    speaker: bool,
    clipboard: bool,
    microphone: bool,
    camera: bool,
}

impl ConnectionStatusPage {
    /// Stops every currently active device stream and clears the daemon map.
    pub fn stop_active_stream(&self) {
        let daemons_ref = self.imp().daemons.clone();
        glib::MainContext::default().spawn_local(async move {
            let _guard = TOKIO_RT.enter();
            let mut active_daemons = {
                let mut map = daemons_ref.borrow_mut();
                std::mem::take(&mut *map)
            };
            for (_, mut daemon) in active_daemons.drain() {
                if daemon.is_streaming {
                    daemon.stop_stream().await;
                }
            }
        });
    }

    /// Returns whether any device currently has an active stream.
    pub fn is_streaming(&self) -> bool {
        if let Ok(daemons) = self.imp().daemons.try_borrow() {
            return daemons.values().any(|d| d.is_streaming);
        }
        false
    }

    /// Toggles streaming for the first known connected device, if any.
    pub fn toggle_stream(&self) {
        let devices = self.imp().known_devices.borrow().clone();
        if let Some(first_serial) = devices.first() {
            self.toggle_stream_for_device(first_serial);
        }
    }

    /// Shows a message as an in-app toast if the window is focused, otherwise as a GNOME
    /// desktop notification.
    pub fn notify_user(&self, message: &str, notification_id: &str) {
        let is_window_active = self
            .native()
            .and_then(|n| n.downcast::<gtk4::Window>().ok())
            .map(|w| w.is_active())
            .unwrap_or(false);

        tracing::info!(
            "notify_user triggered: message='{}', id='{}', is_window_active={}",
            message,
            notification_id,
            is_window_active
        );

        if is_window_active {
            tracing::info!("Displaying in-app Libadwaita Toast overlay");
            self.imp().toast_overlay.add_toast(adw::Toast::new(message));
        } else if let Some(app) = gio::Application::default() {
            tracing::info!("Sending GNOME Desktop Notification via GIO Application");
            let notification = gio::Notification::new("Nib");
            notification.set_body(Some(message));
            notification.set_icon(&gio::ThemedIcon::new("dialog-warning-symbolic"));
            app.send_notification(Some(notification_id), &notification);
        }
    }

    /// Shows a message as a toast in the window whether or not it has the focus, and also as a
    /// desktop notification when it doesn't, for what happens while the user is looking at the
    /// device or at another window and should find it written down when they come back.
    pub fn notify_status(&self, message: &str, notification_id: &str) {
        self.imp().toast_overlay.add_toast(adw::Toast::new(message));
        let is_window_active = self
            .native()
            .and_then(|n| n.downcast::<gtk4::Window>().ok())
            .map(|w| w.is_active())
            .unwrap_or(false);
        if !is_window_active {
            self.notify_user(message, notification_id);
        }
    }

    /// Tells the user the speaker could not be made, and turns the option off for that device
    /// so it doesn't look as if it were on.
    pub(super) fn speaker_unavailable(&self, group: &str) {
        self.notify_user(i18n::tr("speaker_failed"), "speaker-failed");
        self.update_options(group, |options| options.speaker = false);
    }

    /// Tells the user the microphone could not be made, and turns the option off.
    pub(super) fn microphone_unavailable(&self, group: &str) {
        self.notify_user(i18n::tr("mic_failed"), "mic-failed");
        self.update_options(group, |options| options.microphone = false);
    }

    /// Tells the user the camera could not be made, and turns the option off.
    pub(super) fn camera_unavailable(&self, group: &str) {
        self.notify_user(i18n::tr("camera_failed"), "camera-failed");
        self.update_options(group, |options| options.camera = false);
    }

    /// Tells the user the clipboard could not be shared, and turns the option off.
    pub(super) fn clipboard_unavailable(&self, group: &str) {
        self.update_options(group, |options| options.clipboard = false);
        self.notify_user(i18n::tr("clipboard_failed"), "clipboard-failed");
    }

    /// Starts a stream for the given device serial, or stops it if one is already active.
    /// Reuses per-serial ports so multiple devices can stream concurrently.
    pub fn toggle_stream_for_device(&self, serial: &str) {
        self.toggle_device(serial, None);
    }

    /// Like [`Self::toggle_stream_for_device`], for a click on `button`: the button shows it is
    /// working from the moment it is pressed until the start or the stop is over.
    pub(super) fn toggle_device(&self, serial: &str, button: Option<&gtk4::Button>) {
        // Reserved up front, on the GTK thread, so the slot is claimed before any other device
        // can be handled and so an exhausted pool is reported instead of failing later inside
        // the pipeline's `TcpListener::bind`.
        let Some((v_port, i_port)) = self.imp().port_slots.borrow_mut().ports_for(serial) else {
            self.notify_user(i18n::tr("no_free_ports"), "no-free-ports");
            return;
        };

        let serial_string = serial.to_string();
        let daemons_ref = self.imp().daemons.clone();
        let self_weak = self.downgrade();
        let streaming = daemons_ref
            .borrow()
            .get(serial)
            .is_some_and(|d| d.is_streaming);
        let busy = button.map(|button| BusyButton::new(button, !streaming));

        glib::MainContext::default().spawn_local(async move {
            let busy = busy;
            let _guard = TOKIO_RT.enter();

            let mut existing_daemon = {
                let mut daemons = daemons_ref.borrow_mut();
                daemons.remove(&serial_string)
            };

            if let Some(mut daemon) = existing_daemon.take() {
                if daemon.is_streaming {
                    tracing::info!("Stopping stream for device {}", serial_string);
                    daemon.stop_stream().await;
                    if let Some(busy) = busy {
                        busy.settle(false);
                    }
                    return;
                }
            }

            // A start can take a while (a device may need to be accepted on its own screen), and
            // a second click meanwhile must not start another one.
            let Some(_starting) = StartGuard::new(&serial_string) else {
                return;
            };
            let Some(page) = self_weak.upgrade() else {
                return;
            };
            let Some(options) = page.options_to_start(&serial_string).await else {
                if let Some(busy) = busy {
                    busy.settle(false);
                }
                return;
            };
            let group = page.group_for(&serial_string);
            tracing::info!("Starting stream for device {}", serial_string);
            let config = StreamConfig {
                display_mode: options.mode,
                device_serial: Some(serial_string.clone()),
                video_port: v_port,
                input_port: i_port,
                speaker: options.speaker,
                microphone: options.microphone,
                camera: options.camera.then_some(options.camera_facing),
                clipboard: options.clipboard,
            };

            let mut daemon = NibDaemon::new(config);
            match daemon.start_stream().await {
                Ok(()) => {
                    let speaker_failed = daemon.speaker_failed();
                    let mic_failed = daemon.mic_failed();
                    let camera_failed = daemon.camera_failed();
                    let clipboard_failed = daemon.clipboard_failed();
                    daemons_ref.borrow_mut().insert(serial_string, daemon);
                    if let Some(busy) = busy {
                        busy.settle(true);
                    }
                    page.report_unavailable(
                        &group,
                        Unavailable {
                            speaker: speaker_failed,
                            clipboard: clipboard_failed,
                            microphone: mic_failed,
                            camera: camera_failed,
                        },
                    );
                    page.report_software_encoder();
                }
                Err(e) => {
                    if let Some(page) = self_weak.upgrade() {
                        page.report_start_failure(&serial_string, &e);
                    }
                }
            }
        });
    }

    /// Says, once per run of the app, that the processor is encoding the picture.
    fn report_software_encoder(&self) {
        static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if crate::daemon::screencast::ScreencastPipeline::uses_software_encoder()
            && !SAID.swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            self.notify_user(i18n::tr("software_encoder"), "software-encoder");
        }
    }

    /// Says which of the extras the stream started without: it goes on, only without them.
    fn report_unavailable(&self, group: &str, unavailable: Unavailable) {
        let Unavailable {
            speaker,
            clipboard,
            microphone,
            camera,
        } = unavailable;
        if camera {
            self.camera_unavailable(group);
        }
        if speaker {
            self.speaker_unavailable(group);
        }
        if clipboard {
            self.clipboard_unavailable(group);
        }
        if microphone {
            self.microphone_unavailable(group);
        }
    }

    /// Says why a stream did not start: because the user cancelled it, or because it failed.
    fn report_start_failure(&self, serial: &str, error: &crate::daemon::DaemonError) {
        if error.is_cancelled() {
            tracing::info!("Stream request cancelled by user for device {}", serial);
            self.notify_user(i18n::tr("stream_cancelled"), "stream-cancel");
        } else {
            tracing::error!("Failed to start stream for {}: {}", serial, error);
            self.notify_user(
                &format!("{}: {}", i18n::tr("stream_error"), error),
                "stream-error",
            );
        }
    }

    /// Pairs with a device that is waiting to be paired. The six digits it produces are shown
    /// here for the user to compare with the device's screen; the device is trusted only if the
    /// user, and the device's own user, confirm they match.
    pub fn pair_device(&self, key: &str) {
        let key = key.to_string();
        let self_weak = self.downgrade();
        glib::MainContext::default().spawn_local(async move {
            let _guard = TOKIO_RT.enter();
            let Some(_pairing) = StartGuard::new(&key) else {
                return;
            };
            let (code_tx, mut code_rx) =
                tokio::sync::mpsc::unbounded_channel::<(String, std::sync::mpsc::Sender<bool>)>();
            let key_for_worker = key.clone();
            let mut worker = TOKIO_RT.spawn_blocking(move || {
                crate::daemon::pair_device(&key_for_worker, move |code| {
                    let (answer_tx, answer_rx) = std::sync::mpsc::channel();
                    if code_tx.send((code.to_string(), answer_tx)).is_err() {
                        return false;
                    }
                    answer_rx.recv().unwrap_or(false)
                })
            });
            let result = loop {
                tokio::select! {
                    Some((code, answer)) = code_rx.recv() => {
                        let accepted = match self_weak.upgrade() {
                            Some(page) => page.ask_pairing_code(&code).await,
                            None => false,
                        };
                        let _ = answer.send(accepted);
                    }
                    done = &mut worker => break done,
                }
            };
            let Some(page) = self_weak.upgrade() else {
                return;
            };
            match result {
                Ok(Ok(())) => page.notify_user(i18n::tr("pair_done"), "pair-done"),
                Ok(Err(e)) => {
                    tracing::warn!("Pairing failed: {e}");
                    page.notify_user(
                        &format!("{}: {}", i18n::tr("pair_failed"), e),
                        "pair-failed",
                    );
                }
                Err(e) => tracing::error!("Pairing task failed: {e}"),
            }
        });
    }

    /// Asks whether to forget a paired device; forgetting makes it necessary to pair again.
    pub(super) async fn confirm_forget(&self, name: &str) -> bool {
        let dialog = adw::AlertDialog::new(
            Some(&i18n::tr("forget_title").replace("{}", name)),
            Some(i18n::tr("forget_body")),
        );
        dialog.add_responses(&[
            ("cancel", i18n::tr("forget_cancel")),
            ("forget", i18n::tr("forget_device")),
        ]);
        dialog.set_response_appearance("forget", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        dialog.choose_future(Some(self)).await == "forget"
    }

    /// Shows the pairing code and returns whether the user says it matches the device's.
    async fn ask_pairing_code(&self, code: &str) -> bool {
        let dialog = adw::AlertDialog::new(
            Some(i18n::tr("pair_code_title")),
            Some(&format!(
                "{}\n\n<span size=\"xx-large\" weight=\"bold\">{} {}</span>",
                i18n::tr("pair_code_body"),
                &code[..code.len() / 2],
                &code[code.len() / 2..]
            )),
        );
        dialog.set_body_use_markup(true);
        dialog.add_responses(&[
            ("differ", i18n::tr("pair_differ")),
            ("match", i18n::tr("pair_match")),
        ]);
        dialog.set_response_appearance("match", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("differ"));
        dialog.set_close_response("differ");
        dialog.choose_future(Some(self)).await == "match"
    }
}
