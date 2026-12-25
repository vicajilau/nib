//! The few choices Nib remembers between runs, kept in a key file in the user's config
//! directory.

use crate::daemon::monitor_layout::{Arrangement, Placement};
use crate::daemon::virtual_monitor::DisplayMode;
use gtk4::glib;
use std::path::{Path, PathBuf};

const GROUP: &str = "stream";
const MODE_KEY: &str = "display-mode";
const SPEAKER_KEY: &str = "speaker";
const MICROPHONE_KEY: &str = "microphone";
const CLIPBOARD_KEY: &str = "clipboard";
const RECONNECT_KEY: &str = "reconnect";
/// Which device id each USB serial turned out to be, learned when a stream is opened over the
/// cable. It lets the list show a cable entry and a Wi-Fi entry as one device.
const MEDIUM_GROUP: &str = "preferred-connection";
const DEVICES_GROUP: &str = "device-ids";
/// How the user arranged the screens while each device was the extra screen.
const ARRANGEMENT_GROUP: &str = "screen-arrangement";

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

/// Whether the device is also a speaker for the computer's sound. On unless turned off: it only
/// adds an output to the sound settings and changes nothing until it is chosen there.
pub fn load_speaker() -> bool {
    let file = existing(&path());
    file.boolean(GROUP, SPEAKER_KEY).unwrap_or(true)
}

/// Remembers whether the device is a speaker. Failing to is only worth a warning.
pub fn save_speaker(on: bool) {
    let path = path();
    let file = existing(&path);
    file.set_boolean(GROUP, SPEAKER_KEY, on);
    if let Err(e) = write(&path, &file) {
        tracing::warn!("Couldn't remember the speaker choice: {e}");
    }
}

/// Whether the device is also a microphone for the computer. Off unless turned on: it listens to
/// the room, so it only does so when asked.
pub fn load_microphone() -> bool {
    let file = existing(&path());
    file.boolean(GROUP, MICROPHONE_KEY).unwrap_or(false)
}

/// Remembers whether the device is a microphone. Failing to is only worth a warning.
pub fn save_microphone(on: bool) {
    let path = path();
    let file = existing(&path);
    file.set_boolean(GROUP, MICROPHONE_KEY, on);
    if let Err(e) = write(&path, &file) {
        tracing::warn!("Couldn't remember the microphone choice: {e}");
    }
}

/// Whether the clipboard's text is shared with the device. Off unless turned on: what is copied
/// is often private.
pub fn load_clipboard() -> bool {
    let file = existing(&path());
    file.boolean(GROUP, CLIPBOARD_KEY).unwrap_or(false)
}

/// Remembers whether the clipboard is shared. Failing to is only worth a warning.
pub fn save_clipboard(on: bool) {
    let path = path();
    let file = existing(&path);
    file.set_boolean(GROUP, CLIPBOARD_KEY, on);
    if let Err(e) = write(&path, &file) {
        tracing::warn!("Couldn't remember the clipboard choice: {e}");
    }
}

/// Whether a Wi-Fi stream is started again by itself when its link drops and the device comes
/// back. On unless turned off: the app on an iPhone or iPad stops serving whenever it leaves the
/// screen, and what the user wants then is to find the stream again.
pub fn load_reconnect() -> bool {
    let file = existing(&path());
    file.boolean(GROUP, RECONNECT_KEY).unwrap_or(true)
}

/// Remembers whether a dropped Wi-Fi link is reconnected. Failing to is only worth a warning.
pub fn save_reconnect(on: bool) {
    let path = path();
    let file = existing(&path);
    file.set_boolean(GROUP, RECONNECT_KEY, on);
    if let Err(e) = write(&path, &file) {
        tracing::warn!("Couldn't remember the reconnect choice: {e}");
    }
}

/// The way of reaching a device the user chose for it, by the key `list_devices` gives it.
pub fn load_preferred_medium(group: &str) -> Option<String> {
    let file = glib::KeyFile::new();
    file.load_from_file(path(), glib::KeyFileFlags::NONE).ok()?;
    file.string(MEDIUM_GROUP, group).ok().map(Into::into)
}

/// Remembers the way of reaching a device the user chose for it.
pub fn save_preferred_medium(group: &str, key: &str) {
    let path = path();
    let file = existing(&path);
    file.set_string(MEDIUM_GROUP, group, key);
    if let Err(e) = write(&path, &file) {
        tracing::warn!("Couldn't remember the chosen connection: {e}");
    }
}

/// How the screens were arranged while the device was the extra screen: one line each, the main
/// screen first (as `main,<key>`), then every screen as `<dx>,<dy>,<scale>,<key>`.
pub fn load_arrangement(device: &str) -> Option<Arrangement> {
    let file = glib::KeyFile::new();
    file.load_from_file(path(), glib::KeyFileFlags::NONE).ok()?;
    let text = file.string(ARRANGEMENT_GROUP, device).ok()?;
    parse_arrangement(text.lines())
}

/// Remembers how the screens are arranged while the device is the extra screen.
pub fn save_arrangement(device: &str, arrangement: &Arrangement) {
    let path = path();
    let file = existing(&path);
    file.set_string(
        ARRANGEMENT_GROUP,
        device,
        &format_arrangement(arrangement).join("\n"),
    );
    if let Err(e) = write(&path, &file) {
        tracing::warn!("Couldn't remember how the screens are arranged: {e}");
    }
}

fn format_arrangement(arrangement: &Arrangement) -> Vec<String> {
    let mut items = vec![format!("main,{}", arrangement.main)];
    items.extend(
        arrangement
            .places
            .iter()
            .map(|(key, p)| format!("{},{},{},{key}", p.x, p.y, p.scale)),
    );
    items
}

fn parse_arrangement<'a>(mut items: impl Iterator<Item = &'a str>) -> Option<Arrangement> {
    let main = items.next()?.strip_prefix("main,")?.to_string();
    let mut places = std::collections::BTreeMap::new();
    for item in items {
        let mut parts = item.splitn(4, ',');
        let place = Placement {
            x: parts.next()?.parse().ok()?,
            y: parts.next()?.parse().ok()?,
            scale: parts.next()?.parse().ok()?,
        };
        places.insert(parts.next()?.to_string(), place);
    }
    Some(Arrangement { main, places })
}

/// The device id learned for a USB serial, if any.
pub fn load_device_id(serial: &str) -> Option<String> {
    let file = glib::KeyFile::new();
    file.load_from_file(path(), glib::KeyFileFlags::NONE).ok()?;
    file.string(DEVICES_GROUP, serial).ok().map(Into::into)
}

/// Remembers the device id of a USB serial. Failing to is only worth a warning.
pub fn save_device_id(serial: &str, id: &str) {
    if load_device_id(serial).as_deref() == Some(id) {
        return;
    }
    if let Err(e) = save_device_id_to(&path(), serial, id) {
        tracing::warn!("Couldn't remember which device {serial} is: {e}");
    }
}

fn save_device_id_to(
    path: &Path,
    serial: &str,
    id: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let file = existing(path);
    file.set_string(DEVICES_GROUP, serial, id);
    write(path, &file)
}

/// The settings already saved, or an empty set. Saving one choice must not drop the others.
fn existing(path: &Path) -> glib::KeyFile {
    let file = glib::KeyFile::new();
    let _ = file.load_from_file(path, glib::KeyFileFlags::NONE);
    file
}

fn write(path: &Path, file: &glib::KeyFile) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    file.save_to_file(path)?;
    Ok(())
}

fn save_to(path: &Path, mode: DisplayMode) -> Result<(), Box<dyn std::error::Error>> {
    let file = existing(path);
    let value = match mode {
        DisplayMode::Extend => "extend",
        DisplayMode::Mirror => "mirror",
    };
    file.set_string(GROUP, MODE_KEY, value);
    write(path, &file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(x: i32, y: i32, scale: f64) -> Placement {
        Placement { x, y, scale }
    }

    #[test]
    fn an_arrangement_survives_being_written_and_read() {
        let arrangement = Arrangement {
            main: "GSM LG IPS QHD 505TFRH14086".into(),
            places: [
                ("GSM LG IPS QHD 505TFRH14086".to_string(), place(0, 0, 1.0)),
                ("RTK ANMITE 0x19201200".to_string(), place(-640, 1440, 1.0)),
                ("virtual".to_string(), place(2240, 1440, 1.3333333730697632)),
            ]
            .into(),
        };
        let text = format_arrangement(&arrangement).join("\n");
        assert_eq!(parse_arrangement(text.lines()), Some(arrangement));
    }

    #[test]
    fn a_damaged_arrangement_is_not_read() {
        assert_eq!(parse_arrangement(["nothing"].into_iter()), None);
        assert_eq!(parse_arrangement(["main,a", "1,2,x,b"].into_iter()), None);
    }

    #[test]
    fn a_saved_mode_is_loaded_back_and_a_missing_file_means_extend() {
        let dir = std::env::temp_dir().join(format!("nib-settings-{}", std::process::id()));
        let path = dir.join("settings.ini");
        assert_eq!(load_from(&path), DisplayMode::Extend);
        save_to(&path, DisplayMode::Mirror).unwrap();
        assert_eq!(load_from(&path), DisplayMode::Mirror);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn saving_one_choice_keeps_the_others() {
        let dir = std::env::temp_dir().join(format!("nib-settings-keep-{}", std::process::id()));
        let path = dir.join("settings.ini");
        save_device_id_to(&path, "c10dd0800e5c", "0123456789abcdef").unwrap();
        save_to(&path, DisplayMode::Mirror).unwrap();
        assert_eq!(load_from(&path), DisplayMode::Mirror);
        let file = existing(&path);
        assert_eq!(
            file.string(DEVICES_GROUP, "c10dd0800e5c").unwrap().as_str(),
            "0123456789abcdef"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
