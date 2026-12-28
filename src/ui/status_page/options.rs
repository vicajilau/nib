//! The options of each device: the form that sets them, the button on its row, and what is asked
//! the first time the device is started.

use super::*;
use crate::daemon::camera::Facing;
use crate::settings::DeviceOptions;
use std::cell::Cell;

/// What the form calls when an option changes: the options as they were and as they are now.
type Changed = Rc<dyn Fn(DeviceOptions, DeviceOptions)>;

/// The display mode a combo row shows.
fn selected_mode(row: &adw::ComboRow) -> DisplayMode {
    match row.selected() {
        1 => DisplayMode::Mirror,
        _ => DisplayMode::Extend,
    }
}

/// The camera a combo row shows.
fn selected_facing(row: &adw::ComboRow) -> Facing {
    match row.selected() {
        1 => Facing::Back,
        _ => Facing::Front,
    }
}

/// Applies `edit` to the options and tells `changed`, if they are not what they were.
fn edit(state: &Cell<DeviceOptions>, changed: &Changed, edit: impl FnOnce(&mut DeviceOptions)) {
    let old = state.get();
    let mut new = old;
    edit(&mut new);
    if new != old {
        state.set(new);
        changed(old, new);
    }
}

/// A switch for one yes-or-no option.
fn switch_row(
    title: &str,
    hint: &str,
    icon: &str,
    active: bool,
    state: &Rc<Cell<DeviceOptions>>,
    changed: &Changed,
    set: impl Fn(&mut DeviceOptions, bool) + 'static,
) -> adw::SwitchRow {
    let row = adw::SwitchRow::new();
    row.set_title(title);
    row.set_subtitle(hint);
    row.add_prefix(&gtk4::Image::from_icon_name(icon));
    row.set_active(active);
    let (state, changed) = (state.clone(), changed.clone());
    row.connect_active_notify(move |row| {
        let on = row.is_active();
        edit(&state, &changed, |options| set(options, on));
    });
    row
}

/// The form of a device's options, and the options it holds, which change as the user changes
/// them, each with a line saying what it does. `mode_locked` is for a device that is streaming,
/// whose mode can't change meanwhile. A `computer` that is a display has no microphone or camera
/// to be used, so those are not offered.
fn options_form(
    initial: DeviceOptions,
    mode_locked: bool,
    computer: bool,
    changed: impl Fn(DeviceOptions, DeviceOptions) + 'static,
) -> (adw::PreferencesGroup, Rc<Cell<DeviceOptions>>) {
    let state = Rc::new(Cell::new(initial));
    let changed: Changed = Rc::new(changed);
    let group = adw::PreferencesGroup::new();

    let mode = adw::ComboRow::new();
    mode.set_title(i18n::tr("mode_title"));
    mode.add_prefix(&gtk4::Image::from_icon_name("video-display-symbolic"));
    mode.set_model(Some(&gtk4::StringList::new(&[
        i18n::tr("mode_extend"),
        i18n::tr("mode_mirror"),
    ])));
    mode.set_selected(match initial.mode {
        DisplayMode::Extend => 0,
        DisplayMode::Mirror => 1,
    });
    if mode_locked {
        mode.set_sensitive(false);
        mode.set_subtitle(i18n::tr("options_mode_locked"));
    }
    let (mode_state, mode_changed) = (state.clone(), changed.clone());
    mode.connect_selected_notify(move |row| {
        let chosen = selected_mode(row);
        edit(&mode_state, &mode_changed, |options| options.mode = chosen);
    });
    group.add(&mode);

    group.add(&switch_row(
        i18n::tr("speaker_title"),
        i18n::tr("speaker_hint"),
        "audio-speakers-symbolic",
        initial.speaker,
        &state,
        &changed,
        |options, on| options.speaker = on,
    ));
    let microphone = switch_row(
        i18n::tr("mic_title"),
        i18n::tr("mic_hint"),
        "audio-input-microphone-symbolic",
        initial.microphone,
        &state,
        &changed,
        |options, on| options.microphone = on,
    );
    if !computer {
        group.add(&microphone);
    }
    let camera = switch_row(
        i18n::tr("camera_title"),
        i18n::tr("camera_hint"),
        "camera-web-symbolic",
        initial.camera,
        &state,
        &changed,
        |options, on| options.camera = on,
    );
    if !computer {
        group.add(&camera);
    }
    let facing = adw::ComboRow::new();
    facing.set_title(i18n::tr("camera_facing_title"));
    facing.add_prefix(&gtk4::Image::from_icon_name("camera-photo-symbolic"));
    facing.set_model(Some(&gtk4::StringList::new(&[
        i18n::tr("camera_front"),
        i18n::tr("camera_back"),
    ])));
    facing.set_selected(match initial.camera_facing {
        Facing::Front => 0,
        Facing::Back => 1,
    });
    // Which camera only matters while the camera is on.
    facing.set_sensitive(initial.camera);
    let sensitive = facing.downgrade();
    camera.connect_active_notify(move |row| {
        if let Some(facing) = sensitive.upgrade() {
            facing.set_sensitive(row.is_active());
        }
    });
    let (facing_state, facing_changed) = (state.clone(), changed.clone());
    facing.connect_selected_notify(move |row| {
        let chosen = selected_facing(row);
        edit(&facing_state, &facing_changed, |options| {
            options.camera_facing = chosen
        });
    });
    if !computer {
        group.add(&facing);
    }
    group.add(&switch_row(
        i18n::tr("clipboard_title"),
        i18n::tr("clipboard_hint"),
        "edit-paste-symbolic",
        initial.clipboard,
        &state,
        &changed,
        |options, on| options.clipboard = on,
    ));
    group.add(&switch_row(
        i18n::tr("reconnect_title"),
        i18n::tr("reconnect_hint"),
        "view-refresh-symbolic",
        initial.reconnect,
        &state,
        &changed,
        |options, on| options.reconnect = on,
    ));
    (group, state)
}

impl ConnectionStatusPage {
    /// The device a serial belongs to, which is what its options are kept under. A device that
    /// has gone off the list, as an iPhone does when its app goes to the background, is still
    /// the one it was when it was last listed.
    pub(super) fn group_for(&self, serial: &str) -> String {
        let imp = self.imp();
        let listed = reconcile::group_of(&imp.cached_device_infos.borrow(), serial);
        let mut known = imp.groups_by_serial.borrow_mut();
        match listed {
            Some(group) => {
                known.insert(serial.to_string(), group.clone());
                group
            }
            None => known
                .get(serial)
                .cloned()
                .unwrap_or_else(|| serial.to_string()),
        }
    }

    /// The options of the device a serial belongs to: its own if it was set up, or what a new
    /// device starts from.
    pub(super) fn options_for(&self, serial: &str) -> DeviceOptions {
        settings::load_device_options(&self.group_for(serial))
            .unwrap_or_else(settings::starting_options)
    }

    /// Changes some of a device's options and remembers them.
    pub(super) fn update_options(&self, group: &str, change: impl FnOnce(&mut DeviceOptions)) {
        let mut options =
            settings::load_device_options(group).unwrap_or_else(settings::starting_options);
        change(&mut options);
        settings::save_device_options(group, &options);
    }

    /// The button on a device's row that opens its options and, at the bottom and apart, the way
    /// to forget the device if it can be forgotten.
    pub(super) fn options_button(
        &self,
        view: &GroupView,
        info: &DeviceInfo,
        can_forget: bool,
    ) -> gtk4::MenuButton {
        let group = view.id.clone();
        let page = self.clone();
        let (form, _) = options_form(
            self.options_for(&info.serial),
            info.is_streaming,
            info.is_computer,
            move |old, new| page.options_changed(&group, old, new),
        );
        form.set_width_request(420);
        let content = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
        content.set_margin_top(12);
        content.set_margin_bottom(12);
        content.set_margin_start(12);
        content.set_margin_end(12);
        content.append(&form);
        let popover = gtk4::Popover::new();
        if can_forget {
            content.append(&gtk4::Separator::new(gtk4::Orientation::Horizontal));
            let forget = self.forget_button(&info.serial, &info.name);
            forget.add_css_class("destructive-action");
            let popover_weak = popover.downgrade();
            forget.connect_clicked(move |_| {
                if let Some(popover) = popover_weak.upgrade() {
                    popover.popdown();
                }
            });
            content.append(&forget);
        }
        popover.set_child(Some(&content));
        let button = gtk4::MenuButton::new();
        button.set_icon_name("emblem-system-symbolic");
        button.add_css_class("flat");
        button.set_valign(gtk4::Align::Center);
        button.set_tooltip_text(Some(i18n::tr("options_tooltip")));
        button.set_popover(Some(&popover));
        button
    }

    /// Remembers a device's new options and, for what a running stream can change, applies them
    /// to it now: the sound, the microphone and the camera. The rest takes effect the next time it starts.
    fn options_changed(&self, group: &str, old: DeviceOptions, new: DeviceOptions) {
        settings::save_device_options(group, &new);
        let serials = reconcile::serials_of(&self.imp().cached_device_infos.borrow(), group);
        let (mut speaker_failed, mut mic_failed, mut camera_failed) = (false, false, false);
        for (serial, daemon) in self.imp().daemons.borrow_mut().iter_mut() {
            if !daemon.is_streaming || !serials.contains(serial) {
                continue;
            }
            if old.speaker != new.speaker {
                if let Err(e) = daemon.set_speaker(new.speaker) {
                    tracing::warn!("The device can't be a speaker: {e}");
                    speaker_failed |= new.speaker;
                }
            }
            if old.microphone != new.microphone {
                if let Err(e) = daemon.set_microphone(new.microphone) {
                    tracing::warn!("The device can't be a microphone: {e}");
                    mic_failed |= new.microphone;
                }
            }
            // The camera changes when it is switched on or off, and while it is on when the
            // other one is chosen.
            if old.camera != new.camera || (new.camera && old.camera_facing != new.camera_facing) {
                if let Err(e) = daemon.set_camera(new.camera.then_some(new.camera_facing)) {
                    tracing::warn!("The device can't be a camera: {e}");
                    camera_failed |= new.camera;
                }
            }
        }
        if speaker_failed {
            self.speaker_unavailable(group);
        }
        if camera_failed {
            self.camera_unavailable(group);
        }
        if mic_failed {
            self.microphone_unavailable(group);
        }
    }

    /// The options a device is to start with. The first time, the user is asked, and told where
    /// to change them later; `None` if they would rather not start it.
    pub(super) async fn options_to_start(&self, serial: &str) -> Option<DeviceOptions> {
        let group = self.group_for(serial);
        if let Some(options) = settings::load_device_options(&group) {
            return Some(options);
        }
        let name = self
            .imp()
            .cached_device_infos
            .borrow()
            .iter()
            .flat_map(|v| v.members.iter())
            .find(|m| m.serial == serial)
            .map_or_else(|| serial.to_string(), |m| m.name.clone());
        let (form, chosen) = options_form(
            settings::starting_options(),
            false,
            crate::daemon::is_computer(serial),
            |_, _| {},
        );
        if !self.ask_to_start(&name, &form).await {
            return None;
        }
        let options = chosen.get();
        settings::save_device_options(&group, &options);
        Some(options)
    }

    /// Shows the options of a device that was never set up, with a way to start it or not, and
    /// says whether the user chose to start it.
    async fn ask_to_start(&self, name: &str, form: &adw::PreferencesGroup) -> bool {
        let body = gtk4::Label::new(Some(i18n::tr("first_start_body")));
        body.set_wrap(true);
        body.set_xalign(0.0);
        let content = gtk4::Box::new(gtk4::Orientation::Vertical, 18);
        content.append(&body);
        content.append(form);
        crate::ui::form_dialog::ask(
            self,
            &i18n::tr("first_start_title").replace("{}", name),
            i18n::tr("forget_cancel"),
            i18n::tr("start_stream"),
            &content,
        )
        .await
    }
}
