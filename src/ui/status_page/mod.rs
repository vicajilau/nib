use crate::config;
use crate::daemon::reconnect::Cause;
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
use std::collections::{HashMap, HashSet};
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

mod guard;
mod held;
mod monitor;
mod reconcile;
mod rows;
mod stream;

use guard::{BusyButton, StartGuard};
use rows::GroupView;
use stream::selected_mode;

/// A stream that ended without the user stopping it: when, and what ended it.
#[derive(Clone, Copy)]
pub struct Closed {
    at: std::time::Instant,
    cause: Cause,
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
        /// Paired devices that are not on the network, listed apart with nothing to start.
        pub offline_group: adw::PreferencesGroup,
        pub offline_rows: Rc<RefCell<Vec<adw::ActionRow>>>,
        /// Whether the first moments after launch are over. Until then a paired Wi-Fi device
        /// may only look absent because the network search has not found it yet.
        pub settled: std::cell::Cell<bool>,
        /// Active streaming daemons keyed by device key.
        pub daemons: Rc<RefCell<HashMap<String, NibDaemon>>>,
        /// Devices whose stream ended without the user stopping it. Each is started again if the
        /// computer's lock or sleep explains it, or if its Wi-Fi link dropped and the user asked
        /// for that, and is reported as stopped if not.
        pub to_restart: Rc<RefCell<HashMap<String, Closed>>>,
        /// Devices whose stream is waiting for a new link (see `NibDaemon::hold`) and that are
        /// being reached right now, so that a second attempt doesn't start meanwhile.
        pub reattaching: Rc<RefCell<std::collections::HashSet<String>>>,
        /// Selects between extending the desktop and mirroring the primary display.
        pub mode_row: adw::ComboRow,
        /// Whether the connected devices are also speakers for the computer's sound.
        pub speaker_row: adw::SwitchRow,
        /// Whether the connected devices are also microphones for the computer.
        pub mic_row: adw::SwitchRow,
        /// Whether the clipboard's text is shared with the connected devices.
        pub clipboard_row: adw::SwitchRow,
        /// Whether a Wi-Fi stream is started again after its link drops.
        pub reconnect_row: adw::SwitchRow,
        /// Serials of devices seen on the last device-monitoring poll.
        pub known_devices: Rc<RefCell<Vec<String>>>,
        /// The port pair reserved for each device, released when the device goes away with no
        /// daemon still attached to it.
        pub port_slots: Rc<RefCell<crate::daemon::slots::Slots>>,
        /// Cache of resolved (display name, is_tablet) per key, to avoid repeated lookups.
        pub cached_details: Rc<RefCell<HashMap<String, (String, bool)>>>,
        /// Last rendered device info list, used to skip UI rebuilds when nothing changed.
        pub cached_device_infos: Rc<RefCell<Vec<GroupView>>>,
        /// The way of reaching each device the user chose this run, by group id; what was chosen
        /// in earlier runs is read from the settings.
        pub chosen_medium: Rc<RefCell<HashMap<String, String>>>,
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
    /// Builds the status page layout: device list, touch and stylus help rows, and starts device polling.
    fn setup_ui(&self) {
        let imp = self.imp();
        self.set_orientation(gtk4::Orientation::Vertical);

        imp.status_page.set_icon_name(Some(config::APP_ID));
        imp.status_page.set_title(i18n::tr("app_title"));

        imp.devices_group.set_title(i18n::tr("devices_group_title"));
        // Until the first look for devices comes back, so the list isn't just empty; the first
        // `render` takes it away.
        let searching = adw::ActionRow::new();
        searching.set_title(i18n::tr("searching_devices"));
        searching.add_prefix(&gtk4::Spinner::builder().spinning(true).build());
        imp.devices_group.add(&searching);
        imp.device_rows.borrow_mut().push(searching);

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

        imp.speaker_row.set_title(i18n::tr("speaker_title"));
        imp.speaker_row.set_subtitle(i18n::tr("speaker_subtitle"));
        imp.speaker_row
            .add_prefix(&gtk4::Image::from_icon_name("audio-speakers-symbolic"));
        imp.speaker_row.set_active(settings::load_speaker());
        let page = self.downgrade();
        imp.speaker_row.connect_active_notify(move |row| {
            let on = row.is_active();
            settings::save_speaker(on);
            if let Some(page) = page.upgrade() {
                page.apply_speaker(on);
            }
        });
        mode_group.add(&imp.speaker_row);

        imp.mic_row.set_title(i18n::tr("mic_title"));
        imp.mic_row.set_subtitle(i18n::tr("mic_subtitle"));
        imp.mic_row.add_prefix(&gtk4::Image::from_icon_name(
            "audio-input-microphone-symbolic",
        ));
        imp.mic_row.set_active(settings::load_microphone());
        let page = self.downgrade();
        imp.mic_row.connect_active_notify(move |row| {
            let on = row.is_active();
            settings::save_microphone(on);
            if let Some(page) = page.upgrade() {
                page.apply_microphone(on);
            }
        });
        mode_group.add(&imp.mic_row);

        imp.clipboard_row.set_title(i18n::tr("clipboard_title"));
        imp.clipboard_row
            .set_subtitle(i18n::tr("clipboard_subtitle"));
        imp.clipboard_row
            .add_prefix(&gtk4::Image::from_icon_name("edit-paste-symbolic"));
        imp.clipboard_row.set_active(settings::load_clipboard());
        imp.clipboard_row
            .connect_active_notify(|row| settings::save_clipboard(row.is_active()));
        mode_group.add(&imp.clipboard_row);

        imp.reconnect_row.set_title(i18n::tr("reconnect_title"));
        imp.reconnect_row
            .set_subtitle(i18n::tr("reconnect_subtitle"));
        imp.reconnect_row
            .add_prefix(&gtk4::Image::from_icon_name("view-refresh-symbolic"));
        imp.reconnect_row.set_active(settings::load_reconnect());
        imp.reconnect_row
            .connect_active_notify(|row| settings::save_reconnect(row.is_active()));
        mode_group.add(&imp.reconnect_row);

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

        imp.offline_group.set_title(i18n::tr("offline_group_title"));
        imp.offline_group.set_visible(false);

        let button_box = gtk4::Box::new(gtk4::Orientation::Vertical, 16);
        button_box.append(&imp.devices_group);
        button_box.append(&imp.offline_group);
        button_box.append(&mode_group);
        button_box.append(&gestures_group);

        imp.status_page.set_child(Some(&button_box));
        imp.toast_overlay.set_child(Some(&imp.status_page));
        self.append(&imp.toast_overlay);

        crate::daemon::away::watch();
        self.start_device_monitoring();
    }
}
