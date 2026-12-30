//! The few choices Nib remembers between runs, kept in a key file in the user's config
//! directory.

use crate::daemon::camera::Facing;
use crate::daemon::monitor_layout::{Arrangement, Placement};
use crate::daemon::virtual_monitor::DisplayMode;
use gtk4::glib;
use std::path::{Path, PathBuf};

mod device_options;
pub use device_options::DeviceOptions;

/// Where the options were kept before each device had its own: only read, to start from.
const GROUP: &str = "stream";
/// The start of the group of each device's own options.
const OPTIONS_GROUP_PREFIX: &str = "device:";
const MODE_KEY: &str = "display-mode";
const SPEAKER_KEY: &str = "speaker";
const MICROPHONE_KEY: &str = "microphone";
const CAMERA_KEY: &str = "camera";
const CAMERA_FACING_KEY: &str = "camera-facing";
const CLIPBOARD_KEY: &str = "clipboard";
const RECONNECT_KEY: &str = "reconnect";
/// Which device id each USB serial turned out to be, learned when a stream is opened over the
/// cable. It lets the list show a cable entry and a Wi-Fi entry as one device.
const MEDIUM_GROUP: &str = "preferred-connection";
const DEVICES_GROUP: &str = "device-ids";
const RECEIVING_GROUP: &str = "receiving";
const RECEIVING_KEY: &str = "enabled";
const POINTER_SPEED_KEY: &str = "pointer-speed";
const KEY_HINT_KEY: &str = "key-hint-shown";
/// How many times the keys of the viewer are said when it opens: enough to be learned, not to
/// become noise.
const KEY_HINT_TIMES: u32 = 3;
/// The slowest and the fastest the pointer over another computer's screen can be made.
pub const POINTER_SPEED_RANGE: (f64, f64) = (0.5, 3.0);
/// How the user arranged the screens while each device was the extra screen.
const ARRANGEMENT_GROUP: &str = "screen-arrangement";

fn path() -> PathBuf {
    glib::user_config_dir().join("nib").join("settings.ini")
}

/// Whether this computer lets the ones it is paired with use its screen as an extra one. Off
/// until the user turns it on.
pub fn receiving_enabled() -> bool {
    receiving_enabled_in(&path())
}

pub fn set_receiving_enabled(enabled: bool) {
    if let Err(e) = set_receiving_enabled_in(&path(), enabled) {
        tracing::warn!("Couldn't remember whether this computer is a display: {e}");
    }
}

/// How many times faster than the trackpad or mouse moves the pointer goes over the screen of
/// another computer; 1 when it was never chosen.
pub fn pointer_speed() -> f64 {
    pointer_speed_in(&path())
}

pub fn set_pointer_speed(speed: f64) {
    if let Err(e) = set_pointer_speed_in(&path(), speed) {
        tracing::warn!("Couldn't remember the pointer speed: {e}");
    }
}

fn pointer_speed_in(path: &Path) -> f64 {
    existing(path)
        .double(RECEIVING_GROUP, POINTER_SPEED_KEY)
        .ok()
        .filter(|speed| speed.is_finite())
        .map_or(1.0, |speed| {
            speed.clamp(POINTER_SPEED_RANGE.0, POINTER_SPEED_RANGE.1)
        })
}

fn set_pointer_speed_in(path: &Path, speed: f64) -> Result<(), Box<dyn std::error::Error>> {
    let file = existing(path);
    file.set_double(RECEIVING_GROUP, POINTER_SPEED_KEY, speed);
    write(path, &file)
}

/// Whether the keys of the viewer window should be said now, as it opens. They are said the first
/// few times, and counted as said by this call.
pub fn take_key_hint() -> bool {
    match take_key_hint_in(&path()) {
        Ok(say) => say,
        Err(e) => {
            tracing::warn!("Couldn't count the times the keys were said: {e}");
            false
        }
    }
}

fn take_key_hint_in(path: &Path) -> Result<bool, Box<dyn std::error::Error>> {
    let file = existing(path);
    let said = file
        .integer(RECEIVING_GROUP, KEY_HINT_KEY)
        .ok()
        .and_then(|times| u32::try_from(times).ok())
        .unwrap_or(0);
    if said >= KEY_HINT_TIMES {
        return Ok(false);
    }
    file.set_integer(RECEIVING_GROUP, KEY_HINT_KEY, (said + 1) as i32);
    write(path, &file)?;
    Ok(true)
}

fn receiving_enabled_in(path: &Path) -> bool {
    existing(path)
        .boolean(RECEIVING_GROUP, RECEIVING_KEY)
        .unwrap_or(false)
}

fn set_receiving_enabled_in(path: &Path, enabled: bool) -> Result<(), Box<dyn std::error::Error>> {
    let file = existing(path);
    file.set_boolean(RECEIVING_GROUP, RECEIVING_KEY, enabled);
    write(path, &file)
}

/// The options saved for a device, by its group id, or nothing if it was never set up.
pub fn load_device_options(device: &str) -> Option<DeviceOptions> {
    load_options_from(&path(), device)
}

/// Remembers how a device is to work. Failing to is only worth a warning.
pub fn save_device_options(device: &str, options: &DeviceOptions) {
    if let Err(e) = save_options_to(&path(), device, options) {
        tracing::warn!("Couldn't remember the options of a device: {e}");
    }
}

/// What a device that was never set up starts from: what the app remembered before each device
/// had its own, so that nobody is asked to choose again what they had already chosen, and the
/// usual choices otherwise.
pub fn starting_options() -> DeviceOptions {
    starting_options_from(&path())
}

fn options_group(device: &str) -> String {
    format!("{OPTIONS_GROUP_PREFIX}{device}")
}

fn load_options_from(path: &Path, device: &str) -> Option<DeviceOptions> {
    let file = existing(path);
    let group = options_group(device);
    if !file.has_group(&group) {
        return None;
    }
    let base = DeviceOptions::default();
    Some(DeviceOptions {
        mode: mode_in(&file, &group),
        speaker: file.boolean(&group, SPEAKER_KEY).unwrap_or(base.speaker),
        microphone: file
            .boolean(&group, MICROPHONE_KEY)
            .unwrap_or(base.microphone),
        camera: file.boolean(&group, CAMERA_KEY).unwrap_or(base.camera),
        camera_facing: facing_in(&file, &group),
        clipboard: file
            .boolean(&group, CLIPBOARD_KEY)
            .unwrap_or(base.clipboard),
        reconnect: file
            .boolean(&group, RECONNECT_KEY)
            .unwrap_or(base.reconnect),
    })
}

fn save_options_to(
    path: &Path,
    device: &str,
    options: &DeviceOptions,
) -> Result<(), Box<dyn std::error::Error>> {
    let file = existing(path);
    let group = options_group(device);
    file.set_string(&group, MODE_KEY, mode_name(options.mode));
    file.set_boolean(&group, SPEAKER_KEY, options.speaker);
    file.set_boolean(&group, MICROPHONE_KEY, options.microphone);
    file.set_boolean(&group, CAMERA_KEY, options.camera);
    file.set_string(&group, CAMERA_FACING_KEY, options.camera_facing.name());
    file.set_boolean(&group, CLIPBOARD_KEY, options.clipboard);
    file.set_boolean(&group, RECONNECT_KEY, options.reconnect);
    write(path, &file)
}

fn starting_options_from(path: &Path) -> DeviceOptions {
    let file = existing(path);
    let base = DeviceOptions::default();
    DeviceOptions {
        mode: mode_in(&file, GROUP),
        speaker: file.boolean(GROUP, SPEAKER_KEY).unwrap_or(base.speaker),
        microphone: file
            .boolean(GROUP, MICROPHONE_KEY)
            .unwrap_or(base.microphone),
        // A camera is never carried over from before: it did not exist.
        camera: base.camera,
        camera_facing: base.camera_facing,
        clipboard: file.boolean(GROUP, CLIPBOARD_KEY).unwrap_or(base.clipboard),
        reconnect: file.boolean(GROUP, RECONNECT_KEY).unwrap_or(base.reconnect),
    }
}

fn mode_in(file: &glib::KeyFile, group: &str) -> DisplayMode {
    match file.string(group, MODE_KEY).as_deref() {
        Ok("mirror") => DisplayMode::Mirror,
        _ => DisplayMode::Extend,
    }
}

/// The camera chosen for a device: the front one unless the file says the back one.
fn facing_in(file: &glib::KeyFile, group: &str) -> Facing {
    file.string(group, CAMERA_FACING_KEY)
        .ok()
        .and_then(|name| Facing::parse(name.as_str()))
        .unwrap_or_default()
}

fn mode_name(mode: DisplayMode) -> &'static str {
    match mode {
        DisplayMode::Extend => "extend",
        DisplayMode::Mirror => "mirror",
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

    fn temp(name: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("nib-{name}-{}", std::process::id()));
        let path = dir.join("settings.ini");
        (dir, path)
    }

    #[test]
    fn a_computer_is_not_a_display_until_the_user_says_so() {
        let (dir, path) = temp("receiving");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!receiving_enabled_in(&path));
        set_receiving_enabled_in(&path, true).unwrap();
        assert!(receiving_enabled_in(&path));
        set_receiving_enabled_in(&path, false).unwrap();
        assert!(!receiving_enabled_in(&path));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_device_never_set_up_has_no_options_of_its_own() {
        let (dir, path) = temp("options-none");
        assert_eq!(load_options_from(&path, "abc"), None);
        save_options_to(&path, "other", &DeviceOptions::default()).unwrap();
        assert_eq!(load_options_from(&path, "abc"), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn each_device_keeps_its_own_options() {
        let (dir, path) = temp("options-own");
        let tablet = DeviceOptions {
            mode: DisplayMode::Mirror,
            speaker: false,
            microphone: true,
            camera: true,
            camera_facing: Facing::Back,
            clipboard: true,
            reconnect: false,
        };
        let phone = DeviceOptions::default();
        save_options_to(&path, "tablet", &tablet).unwrap();
        save_options_to(&path, "phone", &phone).unwrap();
        assert_eq!(load_options_from(&path, "tablet"), Some(tablet));
        assert_eq!(load_options_from(&path, "phone"), Some(phone));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_camera_is_off_and_the_front_one_unless_chosen_otherwise() {
        let (dir, path) = temp("options-camera");
        let defaults = DeviceOptions::default();
        assert!(!defaults.camera);
        assert_eq!(defaults.camera_facing, Facing::Front);
        // The chosen camera is kept while the camera is off.
        let off = DeviceOptions {
            camera: false,
            camera_facing: Facing::Back,
            ..defaults
        };
        save_options_to(&path, "tablet", &off).unwrap();
        assert_eq!(load_options_from(&path, "tablet"), Some(off));
        // A file with nothing sensible about it gives the usual.
        let file = existing(&path);
        file.set_string("device:odd", CAMERA_FACING_KEY, "sideways");
        file.set_string("device:odd", MODE_KEY, "extend");
        write(&path, &file).unwrap();
        assert_eq!(
            load_options_from(&path, "odd").unwrap().camera_facing,
            Facing::Front
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn what_was_remembered_before_is_where_a_new_device_starts() {
        let (dir, path) = temp("options-start");
        assert_eq!(starting_options_from(&path), DeviceOptions::default());
        let file = existing(&path);
        file.set_string(GROUP, MODE_KEY, "mirror");
        file.set_boolean(GROUP, SPEAKER_KEY, false);
        file.set_boolean(GROUP, MICROPHONE_KEY, true);
        write(&path, &file).unwrap();
        let start = starting_options_from(&path);
        assert_eq!(start.mode, DisplayMode::Mirror);
        assert!(!start.speaker && start.microphone);
        assert!(
            !start.clipboard && start.reconnect,
            "what was never set keeps its usual value"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn saving_one_choice_keeps_the_others() {
        let (dir, path) = temp("options-keep");
        save_device_id_to(&path, "c10dd0800e5c", "0123456789abcdef").unwrap();
        let options = DeviceOptions {
            mode: DisplayMode::Mirror,
            ..DeviceOptions::default()
        };
        save_options_to(&path, "tablet", &options).unwrap();
        assert_eq!(load_options_from(&path, "tablet"), Some(options));
        let file = existing(&path);
        assert_eq!(
            file.string(DEVICES_GROUP, "c10dd0800e5c").unwrap().as_str(),
            "0123456789abcdef"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_pointer_speed_is_remembered_and_kept_within_reason() {
        let dir = std::env::temp_dir().join(format!("nib-speed-{}", std::process::id()));
        let path = dir.join("settings.ini");
        assert_eq!(pointer_speed_in(&path), 1.0);
        set_pointer_speed_in(&path, 2.0).unwrap();
        assert_eq!(pointer_speed_in(&path), 2.0);
        set_pointer_speed_in(&path, 40.0).unwrap();
        assert_eq!(pointer_speed_in(&path), 3.0);
        set_pointer_speed_in(&path, 0.0).unwrap();
        assert_eq!(pointer_speed_in(&path), 0.5);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_keys_of_the_viewer_are_said_the_first_three_times_only() {
        let dir = std::env::temp_dir().join(format!("nib-hint-{}", std::process::id()));
        let path = dir.join("settings.ini");
        for _ in 0..3 {
            assert!(take_key_hint_in(&path).unwrap());
        }
        assert!(!take_key_hint_in(&path).unwrap());
        assert!(!take_key_hint_in(&path).unwrap());
        let _ = std::fs::remove_dir_all(dir);
    }
}
