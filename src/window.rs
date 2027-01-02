use gtk4::subclass::prelude::*;
use gtk4::{gio, glib};
use libadwaita as adw;
use libadwaita::prelude::*;
use libadwaita::subclass::prelude::*;

use crate::ui::status_page::ConnectionStatusPage;

/// GObject subclass implementation details for `NibWindow`.
mod imp {
    use super::*;

    /// Private instance state backing the `NibWindow` GObject subclass.
    #[derive(Default)]
    pub struct NibWindow {
        /// Root content: the connected devices and their streams.
        pub view: ConnectionStatusPage,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for NibWindow {
        const NAME: &'static str = "NibWindow";
        type Type = super::NibWindow;
        type ParentType = adw::ApplicationWindow;
    }

    impl ObjectImpl for NibWindow {
        /// Builds the window UI once the GObject instance has finished construction.
        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            obj.setup_ui();
        }
    }

    impl WidgetImpl for NibWindow {}
    impl WindowImpl for NibWindow {}
    impl ApplicationWindowImpl for NibWindow {}
    impl AdwApplicationWindowImpl for NibWindow {}
}

glib::wrapper! {
    /// Main Libadwaita window managing window layout, header bar actions, and close-to-tray behaviors.
    pub struct NibWindow(ObjectSubclass<imp::NibWindow>)
        @extends gtk4::Widget, gtk4::Window, gtk4::ApplicationWindow, adw::ApplicationWindow,
        @implements gtk4::Accessible, gtk4::Buildable, gtk4::ConstraintTarget, gtk4::Native, gtk4::Root, gtk4::ShortcutManager, gio::ActionGroup, gio::ActionMap;
}

/// The narrowest the window can be made, in pixels.
const MIN_WIDTH: i32 = 560;

impl NibWindow {
    /// Instantiates a new `NibWindow` attached to the GTK application instance.
    pub fn new(app: &crate::application::NibApplication) -> Self {
        glib::Object::builder()
            .property("application", app)
            .property("title", "Nib")
            .build()
    }

    /// Initializes header bar widgets, primary menu actions, and close-to-tray handlers.
    fn setup_ui(&self) {
        let imp = self.imp();

        let header_bar = adw::HeaderBar::new();

        let menu_button = gtk4::MenuButton::new();
        menu_button.set_icon_name("open-menu-symbolic");
        menu_button.set_tooltip_text(Some("Main Menu"));

        let menu = gio::Menu::new();
        menu.append(Some(crate::i18n::tr("menu_settings")), Some("win.settings"));
        menu.append(
            Some(crate::i18n::tr("menu_diagnostics")),
            Some("app.diagnostics"),
        );
        menu.append(Some(crate::i18n::tr("menu_about")), Some("app.about"));
        menu.append(Some(crate::i18n::tr("tray_quit")), Some("app.quit"));
        menu_button.set_menu_model(Some(&menu));

        header_bar.pack_end(&menu_button);

        let settings = gio::SimpleAction::new("settings", None);
        let view = imp.view.clone();
        settings.connect_activate(move |_, _| view.show_settings());
        self.add_action(&settings);

        let main_box = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        // A device's row needs room for its name, its connection, its options and its button; below
        // this it breaks into a column of letters.
        main_box.set_width_request(MIN_WIDTH);
        main_box.append(&header_bar);
        main_box.append(&imp.view);

        adw::prelude::AdwApplicationWindowExt::set_content(self, Some(&main_box));
        self.fit_height_to_content(&main_box);

        self.connect_close_request(move |win| {
            tracing::info!("Hiding window to top bar indicator...");
            win.set_visible(false);
            glib::Propagation::Stop
        });
    }

    /// Opens the window tall enough to show everything without scrolling, up to most of the
    /// screen. Room is left for what arrives after the window is built: the device rows.
    fn fit_height_to_content(&self, content: &gtk4::Box) {
        const WIDTH: i32 = 800;
        const ROOM_FOR_DEVICES: i32 = 240;
        const MIN_HEIGHT: i32 = 420;
        let (_, natural, _, _) = content.measure(gtk4::Orientation::Vertical, WIDTH);
        let screen = gtk4::gdk::Display::default()
            .and_then(|d| d.monitors().item(0))
            .and_then(|m| m.downcast::<gtk4::gdk::Monitor>().ok())
            .map(|m| m.geometry().height())
            .unwrap_or(1080);
        let height = (natural + ROOM_FOR_DEVICES)
            .max(MIN_HEIGHT)
            .min(screen * 9 / 10);
        tracing::debug!("Window height: content {natural}, screen {screen}, using {height}");
        self.set_default_size(WIDTH, height);
    }

    /// Tells the user something, as a toast in the window.
    pub fn notify(&self, message: &str, id: &str) {
        self.imp().view.notify_user(message, id);
    }

    /// Toggles active display streaming for the first available connected device.
    pub fn toggle_stream(&self) {
        self.imp().view.toggle_stream();
    }

    /// Toggles active display streaming for a specific device identified by serial number.
    pub fn toggle_stream_for_device(&self, serial: &str) {
        self.imp().view.toggle_stream_for_device(serial);
    }
}
