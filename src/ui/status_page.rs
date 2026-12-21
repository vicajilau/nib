use crate::config;
use crate::daemon::virtual_monitor::DisplayMode;
use crate::daemon::{Connection, NibDaemon, StreamConfig};
use crate::i18n;
use crate::indicator::DeviceInfo;
use crate::settings;
use gtk4::glib;
use gtk4::subclass::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::LazyLock;

/// Shared Tokio multi-threaded runtime used to drive async daemon/portal calls from the
/// GTK main thread via `glib::MainContext::spawn_local`.
static TOKIO_RT: LazyLock<tokio::runtime::Runtime> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("Failed to create Tokio runtime")
});

/// How many devices can hold a port pair at once. Bounds the port range Nib occupies to
/// 6000..=6019, matching what the client's `adb reverse` mapping expects.
const MAX_DEVICE_SLOTS: u16 = 10;

/// Maps a slot index to its (video, input) TCP port pair.
fn ports_for_slot(slot: u16) -> (u16, u16) {
    (6000 + slot * 2, 6001 + slot * 2)
}

/// Returns the slot `serial` already holds in `slots`, or claims the lowest free one for it.
/// `None` once all `MAX_DEVICE_SLOTS` slots are taken.
fn claim_slot(slots: &mut HashMap<String, u16>, serial: &str) -> Option<u16> {
    if let Some(slot) = slots.get(serial) {
        return Some(*slot);
    }
    let slot = (0..MAX_DEVICE_SLOTS).find(|candidate| !slots.values().any(|s| s == candidate))?;
    slots.insert(serial.to_string(), slot);
    Some(slot)
}

/// The display mode the combo row currently shows.
fn selected_mode(row: &adw::ComboRow) -> DisplayMode {
    match row.selected() {
        1 => DisplayMode::Mirror,
        _ => DisplayMode::Extend,
    }
}

thread_local! {
    /// Devices whose stream is being started. Only touched from the GTK thread.
    static STARTING: RefCell<std::collections::HashSet<String>> = RefCell::default();
}

/// Marks a device as starting for as long as it lives.
struct StartGuard(String);

impl StartGuard {
    /// `None` if that device is already starting.
    fn new(serial: &str) -> Option<Self> {
        STARTING
            .with(|s| s.borrow_mut().insert(serial.to_string()))
            .then(|| Self(serial.to_string()))
    }
}

impl Drop for StartGuard {
    fn drop(&mut self) {
        STARTING.with(|s| s.borrow_mut().remove(&self.0));
    }
}

/// GObject subclass implementation details for `ConnectionStatusPage`.
mod imp {
    use super::*;

    /// Private instance state backing the `ConnectionStatusPage` GObject subclass.
    #[derive(Default)]
    pub struct ConnectionStatusPage {
        pub status_page: adw::StatusPage,
        pub toast_overlay: adw::ToastOverlay,
        /// Preferences group listing each connected device as an action row.
        pub devices_group: adw::PreferencesGroup,
        /// Action rows currently displayed, kept in sync with `known_devices`.
        pub device_rows: Rc<RefCell<Vec<adw::ActionRow>>>,
        /// Active streaming daemons keyed by ADB device serial.
        pub daemons: Rc<RefCell<HashMap<String, NibDaemon>>>,
        /// Selects between extending the desktop and mirroring the primary display.
        pub mode_row: adw::ComboRow,
        /// Serials of devices seen on the last device-monitoring poll.
        pub known_devices: Rc<RefCell<Vec<String>>>,
        /// Port slot reserved for each device serial, released when the device goes away with
        /// no daemon still attached to it. See `ConnectionStatusPage::ports_for_serial`.
        pub port_slots: Rc<RefCell<HashMap<String, u16>>>,
        /// Cache of resolved (display name, is_tablet) per serial, to avoid repeated ADB queries.
        pub cached_details: Rc<RefCell<HashMap<String, (String, bool)>>>,
        /// Last rendered device info list, used to skip UI rebuilds when nothing changed.
        pub cached_device_infos: Rc<RefCell<Vec<DeviceInfo>>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ConnectionStatusPage {
        const NAME: &'static str = "ConnectionStatusPage";
        type Type = super::ConnectionStatusPage;
        type ParentType = gtk4::Box;
    }

    impl ObjectImpl for ConnectionStatusPage {
        /// Builds the status page UI and starts device polling once construction finishes.
        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            obj.setup_ui();
        }
    }

    impl WidgetImpl for ConnectionStatusPage {}
    impl BoxImpl for ConnectionStatusPage {}
}

glib::wrapper! {
    /// Main connection page listing connected Android/iOS devices, touch and stylus help, and
    /// controls for starting/stopping their streams.
    pub struct ConnectionStatusPage(ObjectSubclass<imp::ConnectionStatusPage>)
        @extends gtk4::Widget, gtk4::Box,
        @implements gtk4::Accessible, gtk4::Buildable, gtk4::ConstraintTarget, gtk4::Orientable;
}

impl ConnectionStatusPage {
    /// Instantiates a new `ConnectionStatusPage`.
    pub fn new() -> Self {
        glib::Object::builder().build()
    }
}

impl Default for ConnectionStatusPage {
    fn default() -> Self {
        Self::new()
    }
}

impl ConnectionStatusPage {
    /// Returns the (video, input) TCP port pair reserved for `serial`, claiming the lowest
    /// free slot the first time the device is seen and returning that same pair on every
    /// later call. Returns `None` once all `MAX_DEVICE_SLOTS` slots are taken.
    ///
    /// Deriving the slot from a hash of the serial instead would be simpler, but two
    /// simultaneously connected devices could then land on the same pair - ADB serials from
    /// one vendor share a prefix and differ in very few bytes - and the second stream's
    /// `TcpListener::bind` would fail after the session had already been set up. Handing out
    /// slots from a pool makes a collision impossible by construction.
    fn ports_for_serial(&self, serial: &str) -> Option<(u16, u16)> {
        let mut slots = self.imp().port_slots.borrow_mut();
        let had_slot = slots.contains_key(serial);
        match claim_slot(&mut slots, serial) {
            Some(slot) => {
                if !had_slot {
                    tracing::info!("Reserved port slot {} for device {}", slot, serial);
                }
                Some(ports_for_slot(slot))
            }
            None => {
                tracing::warn!(
                    "No free port slot left for device {} ({} slots in use)",
                    serial,
                    slots.len()
                );
                None
            }
        }
    }

    /// Releases the port slots of devices that are neither connected nor still owned by a
    /// daemon, so a long-running session doesn't exhaust the pool as devices come and go.
    /// A device that merely blinks out of `adb devices` while a stream is running keeps its
    /// slot, since its daemon still holds the bound ports.
    fn release_unused_port_slots(&self, connected: &[String]) {
        let imp = self.imp();
        let streaming: Vec<String> = imp.daemons.borrow().keys().cloned().collect();
        imp.port_slots.borrow_mut().retain(|serial, slot| {
            let keep = connected.contains(serial) || streaming.contains(serial);
            if !keep {
                tracing::info!("Released port slot {} held by device {}", slot, serial);
            }
            keep
        });
    }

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

    /// Starts a stream for the given device serial, or stops it if one is already active.
    /// Reuses per-serial ports so multiple devices can stream concurrently.
    pub fn toggle_stream_for_device(&self, serial: &str) {
        // Reserved up front, on the GTK thread, so the slot is claimed before any other device
        // can be handled and so an exhausted pool is reported instead of failing later inside
        // the pipeline's `TcpListener::bind`.
        let Some((v_port, i_port)) = self.ports_for_serial(serial) else {
            self.notify_user(i18n::tr("no_free_ports"), "no-free-ports");
            return;
        };

        let serial_string = serial.to_string();
        let daemons_ref = self.imp().daemons.clone();
        let display_mode = selected_mode(&self.imp().mode_row);
        let self_weak = self.downgrade();

        glib::MainContext::default().spawn_local(async move {
            let _guard = TOKIO_RT.enter();

            let mut existing_daemon = {
                let mut daemons = daemons_ref.borrow_mut();
                daemons.remove(&serial_string)
            };

            if let Some(mut daemon) = existing_daemon.take() {
                if daemon.is_streaming {
                    tracing::info!("Stopping stream for device {}", serial_string);
                    daemon.stop_stream().await;
                    return;
                }
            }

            // A start can take a while (a device may need to be accepted on its own screen), and
            // a second click meanwhile must not start another one.
            let Some(_starting) = StartGuard::new(&serial_string) else {
                return;
            };
            tracing::info!("Starting stream for device {}", serial_string);
            let config = StreamConfig {
                display_mode,
                device_serial: Some(serial_string.clone()),
                video_port: v_port,
                input_port: i_port,
            };

            let mut daemon = NibDaemon::new(config);
            match daemon.start_stream().await {
                Ok(()) => {
                    daemons_ref.borrow_mut().insert(serial_string, daemon);
                }
                Err(e) => {
                    if let Some(page) = self_weak.upgrade() {
                        if e.is_cancelled() {
                            tracing::info!(
                                "Stream request cancelled by user for device {}",
                                serial_string
                            );
                            page.notify_user(i18n::tr("stream_cancelled"), "stream-cancel");
                        } else {
                            tracing::error!("Failed to start stream for {}: {}", serial_string, e);
                            page.notify_user(
                                &format!("{}: {}", i18n::tr("stream_error"), e),
                                "stream-error",
                            );
                        }
                    }
                }
            }
        });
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
    async fn confirm_forget(&self, name: &str) -> bool {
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

    /// Builds the status page layout: device list, touch and stylus help rows, and starts device polling.
    fn setup_ui(&self) {
        let imp = self.imp();
        self.set_orientation(gtk4::Orientation::Vertical);

        imp.status_page.set_icon_name(Some(config::APP_ID));
        imp.status_page.set_title(i18n::tr("app_title"));

        imp.devices_group.set_title(i18n::tr("devices_group_title"));

        let mode_group = adw::PreferencesGroup::new();
        imp.mode_row.set_title(i18n::tr("mode_title"));
        imp.mode_row
            .add_prefix(&gtk4::Image::from_icon_name("video-display-symbolic"));
        imp.mode_row.set_model(Some(&gtk4::StringList::new(&[
            i18n::tr("mode_extend"),
            i18n::tr("mode_mirror"),
        ])));
        imp.mode_row
            .set_selected(match settings::load_display_mode() {
                DisplayMode::Extend => 0,
                DisplayMode::Mirror => 1,
            });
        imp.mode_row
            .connect_selected_notify(|row| settings::save_display_mode(selected_mode(row)));
        mode_group.add(&imp.mode_row);

        let gestures_group = adw::PreferencesGroup::new();
        gestures_group.set_title(i18n::tr("gestures_group_title"));

        let row1 = adw::ActionRow::new();
        row1.set_title(i18n::tr("row1_title"));
        row1.set_subtitle(i18n::tr("row1_subtitle"));
        row1.add_prefix(&gtk4::Image::from_icon_name("input-touchpad-symbolic"));
        gestures_group.add(&row1);

        let row2 = adw::ActionRow::new();
        row2.set_title(i18n::tr("row2_title"));
        row2.set_subtitle(i18n::tr("row2_subtitle"));
        row2.add_prefix(&gtk4::Image::from_icon_name("input-tablet-symbolic"));
        gestures_group.add(&row2);

        let button_box = gtk4::Box::new(gtk4::Orientation::Vertical, 16);
        button_box.append(&imp.devices_group);
        button_box.append(&mode_group);
        button_box.append(&gestures_group);

        imp.status_page.set_child(Some(&button_box));
        imp.toast_overlay.set_child(Some(&imp.status_page));
        self.append(&imp.toast_overlay);

        self.start_device_monitoring();
    }

    /// Polls `adb devices` every 3 seconds on the Tokio runtime and applies updates on the
    /// GTK main thread.
    fn start_device_monitoring(&self) {
        let self_weak = self.downgrade();
        glib::timeout_add_seconds_local(3, move || {
            let page = match self_weak.upgrade() {
                Some(p) => p,
                None => return glib::ControlFlow::Break,
            };

            let self_weak_async = page.downgrade();
            glib::MainContext::default().spawn_local(async move {
                let devices = TOKIO_RT
                    .spawn_blocking(crate::daemon::list_devices)
                    .await
                    .unwrap_or_default();

                if let Some(page) = self_weak_async.upgrade() {
                    page.handle_device_update(devices).await;
                }
            });

            glib::ControlFlow::Continue
        });
    }

    /// Reconciles the latest device list against known state: stops streams for unplugged
    /// devices, resolves display names/form factor for new devices, and rebuilds the device
    /// rows and tray indicator only if the device set actually changed.
    async fn handle_device_update(&self, mut devices: Vec<String>) {
        let imp = self.imp();
        devices.sort();

        // Detect streams whose portal session was closed externally - most notably GNOME
        // Shell's own screen-sharing system indicator ("Turn Off" button) - rather than
        // through nib's "Stop stream" control. Without this, `is_streaming` stays stuck true
        // and the device keeps showing as connected even though the phone/tablet already
        // disconnected on its end.
        let externally_stopped_serials: Vec<String> = {
            let daemons = imp.daemons.borrow();
            daemons
                .iter()
                .filter(|(_, d)| d.is_streaming && !d.is_session_alive())
                .map(|(serial, _)| serial.clone())
                .collect()
        };

        if !externally_stopped_serials.is_empty() {
            let daemons_ref = imp.daemons.clone();
            let self_weak = self.downgrade();

            glib::MainContext::default().spawn_local(async move {
                let _guard = TOKIO_RT.enter();
                for serial in externally_stopped_serials {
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
                        if let Some(page) = self_weak.upgrade() {
                            page.notify_user(
                                &format!("{} ({})", i18n::tr("stream_stopped_externally"), serial),
                                &format!("external-stop-{}", serial),
                            );
                        }
                    }
                }
            });
        }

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
        self.release_unused_port_slots(&devices);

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

        if *imp.cached_device_infos.borrow() != device_infos {
            *imp.cached_device_infos.borrow_mut() = device_infos.clone();

            // Remove previous Libadwaita ActionRows
            for row in imp.device_rows.borrow_mut().drain(..) {
                imp.devices_group.remove(&row);
            }

            if device_infos.is_empty() {
                let row = adw::ActionRow::new();
                row.set_title(i18n::tr("no_devices_title"));
                row.set_subtitle(i18n::tr("no_devices_subtitle"));
                row.add_prefix(&gtk4::Image::from_icon_name("display-symbolic"));
                imp.devices_group.add(&row);
                imp.device_rows.borrow_mut().push(row);
            } else {
                for info in &device_infos {
                    let row = adw::ActionRow::new();
                    let icon_name = if info.is_tablet {
                        "tablet-symbolic"
                    } else {
                        "phone-symbolic"
                    };
                    row.set_title(&info.name);
                    let id_label = match info
                        .serial
                        .strip_prefix(crate::daemon::usb_transport::SERIAL_PREFIX)
                    {
                        Some(id) => format!("USB: {}", id),
                        None if crate::daemon::Connection::of(&info.serial)
                            == crate::daemon::Connection::Wifi =>
                        {
                            format!(
                                "Wi-Fi: {}",
                                info.serial.chars().skip(5).take(8).collect::<String>()
                            )
                        }
                        None => format!("ADB Serial: {}", info.serial),
                    };
                    row.set_subtitle(&if info.pairing {
                        i18n::tr("wifi_waiting_pair").to_string()
                    } else if !info.available && !info.is_streaming {
                        i18n::tr("wifi_offline").to_string()
                    } else {
                        match self.ports_for_serial(&info.serial) {
                            Some((v_port, i_port)) => {
                                format!("{} • Ports: Video {} / Input {}", id_label, v_port, i_port)
                            }
                            None => format!("{} • {}", id_label, i18n::tr("no_free_ports")),
                        }
                    });
                    row.add_prefix(&gtk4::Image::from_icon_name(icon_name));

                    let conn = Connection::of(&info.serial);
                    let conn_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
                    conn_box.set_valign(gtk4::Align::Center);
                    conn_box.set_tooltip_text(Some(i18n::tr(conn.tip_key())));
                    conn_box.add_css_class("dim-label");
                    conn_box.append(&gtk4::Image::from_icon_name(conn.icon_name()));
                    let conn_text = gtk4::Label::new(Some(i18n::tr(conn.label_key())));
                    conn_text.add_css_class("caption");
                    conn_box.append(&conn_text);
                    row.add_suffix(&conn_box);

                    let btn = gtk4::Button::new();
                    if info.pairing {
                        btn.set_label(i18n::tr("pair_device"));
                        btn.add_css_class("suggested-action");
                    } else if info.is_streaming {
                        btn.set_label(i18n::tr("stop_stream"));
                        btn.add_css_class("destructive-action");
                    } else {
                        btn.set_label(i18n::tr("start_stream"));
                        btn.add_css_class("suggested-action");
                        btn.set_sensitive(info.available);
                    }
                    btn.add_css_class("pill");
                    btn.set_valign(gtk4::Align::Center);

                    let self_clone = self.clone();
                    let serial_clone = info.serial.clone();
                    let pairing = info.pairing;
                    btn.connect_clicked(move |_| {
                        if pairing {
                            self_clone.pair_device(&serial_clone);
                        } else {
                            self_clone.toggle_stream_for_device(&serial_clone);
                        }
                    });

                    // A paired Wi-Fi device can be forgotten, which refuses it from then on.
                    if crate::daemon::is_paired_wifi(&info.serial) && !info.is_streaming {
                        let forget = gtk4::Button::with_label(i18n::tr("forget_device"));
                        forget.add_css_class("flat");
                        forget.set_valign(gtk4::Align::Center);
                        let serial = info.serial.clone();
                        let name = row.title().to_string();
                        let page = self.clone();
                        forget.connect_clicked(move |_| {
                            let serial = serial.clone();
                            let name = name.clone();
                            let page = page.clone();
                            glib::spawn_future_local(async move {
                                if page.confirm_forget(&name).await {
                                    crate::daemon::forget_device(&serial);
                                }
                            });
                        });
                        row.add_suffix(&forget);
                    }

                    row.add_suffix(&btn);
                    imp.devices_group.add(&row);
                    imp.device_rows.borrow_mut().push(row);
                }
            }

            // Update Top Bar Indicator
            if let Some(app) = gio::Application::default() {
                if let Ok(nib_app) = app.downcast::<crate::application::NibApplication>() {
                    if let Some(indicator) = nib_app.indicator() {
                        indicator.update_devices(
                            device_infos
                                .into_iter()
                                .filter(|d| d.available && !d.pairing)
                                .collect(),
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_maps_to_its_port_pair() {
        assert_eq!(ports_for_slot(0), (6000, 6001));
        assert_eq!(ports_for_slot(1), (6002, 6003));
        assert_eq!(ports_for_slot(MAX_DEVICE_SLOTS - 1), (6018, 6019));
    }

    #[test]
    fn same_serial_keeps_its_slot() {
        let mut slots = HashMap::new();
        let first = claim_slot(&mut slots, "ABC123").unwrap();
        assert_eq!(claim_slot(&mut slots, "ABC123"), Some(first));
        assert_eq!(slots.len(), 1);
    }

    #[test]
    fn distinct_serials_never_share_a_slot() {
        // Two pairs of realistic ADB serials that each collide under the sum-of-bytes hash the
        // old scheme derived slots from: transposing any two characters leaves the sum, and so
        // the slot, unchanged. Both pairs used to be handed the same port pair.
        let serials = ["R58N12ABCDE", "R58N12ABCED", "ZY22GHKLMN", "ZY22GHKLNM"];
        let mut slots = HashMap::new();
        let mut assigned = Vec::new();
        for serial in serials {
            assigned.push(claim_slot(&mut slots, serial).unwrap());
        }
        let mut unique = assigned.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), assigned.len(), "slots handed out twice");
    }

    #[test]
    fn claims_the_lowest_free_slot() {
        let mut slots = HashMap::new();
        for i in 0..3 {
            claim_slot(&mut slots, &format!("device{}", i));
        }
        slots.remove("device1");
        assert_eq!(claim_slot(&mut slots, "newcomer"), Some(1));
    }

    #[test]
    fn pool_exhaustion_reports_none_instead_of_reusing() {
        let mut slots = HashMap::new();
        for i in 0..MAX_DEVICE_SLOTS {
            assert!(claim_slot(&mut slots, &format!("device{}", i)).is_some());
        }
        assert_eq!(claim_slot(&mut slots, "one-too-many"), None);
        assert_eq!(slots.len(), MAX_DEVICE_SLOTS as usize);
    }
}
