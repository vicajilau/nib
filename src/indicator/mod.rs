use ksni::blocking::Handle;
use ksni::blocking::TrayMethods;
use std::sync::Arc;

mod device_info;
mod nib_tray;
pub use device_info::DeviceInfo;
pub use nib_tray::NibTray;

/// Thread-safe manager handle for updating top bar tray menus and device status notifications.
pub struct IndicatorManager {
    /// Handle to the background-spawned KSNI tray, used to push device list updates.
    handle: Handle<NibTray>,
}

impl IndicatorManager {
    /// Creates and spawns a new background system tray indicator instance.
    ///
    /// Returns `None` (logging an error) if the tray couldn't be spawned - e.g. no
    /// StatusNotifierItem host is running on the desktop. The app remains fully usable without
    /// a tray icon, so this is not a fatal condition.
    pub fn new(
        show_window_cb: Arc<dyn Fn() + Send + Sync>,
        toggle_device_cb: Arc<dyn Fn(String) + Send + Sync>,
        quit_cb: Arc<dyn Fn() + Send + Sync>,
    ) -> Option<Self> {
        let tray = NibTray {
            devices: Vec::new(),
            show_window_cb,
            toggle_device_cb,
            quit_cb,
        };

        // Avoid requesting the well-known `org.kde.StatusNotifierItem-*` D-Bus name: the
        // connection's own unique name works just as well for registration and needs no extra
        // permission.
        match tray.disable_dbus_name(true).spawn() {
            Ok(handle) => Some(Self { handle }),
            Err(e) => {
                tracing::error!("Failed to spawn top bar indicator tray: {}", e);
                None
            }
        }
    }

    /// Dynamically updates the active list of connected devices in the system tray context menu.
    pub fn update_devices(&self, devices: Vec<DeviceInfo>) {
        self.handle.update(move |tray| {
            tray.devices = devices;
        });
    }
}
