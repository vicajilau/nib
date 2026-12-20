//! The few choices Nib remembers between runs, kept in a key file in the user's config
//! directory (which is writable inside the Flatpak sandbox too).

use crate::daemon::virtual_monitor::DisplayMode;
use gtk4::glib;
use std::path::{Path, PathBuf};

const GROUP: &str = "stream";
const MODE_KEY: &str = "display-mode";

fn path() -> PathBuf {
    glib::user_config_dir().join("nib").join("settings.ini")
}

/// The display mode chosen last time, or `Extend` on the first run.
pub fn load_display_mode() -> DisplayMode {
    load_from(&path())
}

/// Remembers `mode` for the next run. Failing to is only worth a warning.
pub fn save_display_mode(mode: DisplayMode) {
    if let Err(e) = save_to(&path(), mode) {
        tracing::warn!("Couldn't save the display mode: {}", e);
    }
}

fn load_from(path: &Path) -> DisplayMode {
    let file = glib::KeyFile::new();
    if file.load_from_file(path, glib::KeyFileFlags::NONE).is_err() {
        return DisplayMode::Extend;
    }
    match file.string(GROUP, MODE_KEY).as_deref() {
        Ok("mirror") => DisplayMode::Mirror,
        _ => DisplayMode::Extend,
    }
}

fn save_to(path: &Path, mode: DisplayMode) -> Result<(), Box<dyn std::error::Error>> {
    let file = glib::KeyFile::new();
    let value = match mode {
        DisplayMode::Extend => "extend",
        DisplayMode::Mirror => "mirror",
    };
    file.set_string(GROUP, MODE_KEY, value);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    file.save_to_file(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_mode_is_loaded_back_and_a_missing_file_means_extend() {
        let dir = std::env::temp_dir().join(format!("nib-settings-{}", std::process::id()));
        let path = dir.join("settings.ini");
        assert_eq!(load_from(&path), DisplayMode::Extend);
        save_to(&path, DisplayMode::Mirror).unwrap();
        assert_eq!(load_from(&path), DisplayMode::Mirror);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
