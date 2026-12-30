//! The list of devices: one row per physical device, with a switch between its ways of reaching it.

use super::*;

mod group_view;
use crate::ui::accessible;
pub use group_view::GroupView;
use group_view::{active_index, recommended_index, stale_pairings};

/// Whether a device can be forgotten from its own row: a paired Wi-Fi device with no other way
/// of reaching it, and not streaming.
fn forgettable(view: &GroupView, info: &DeviceInfo) -> bool {
    view.members.len() == 1 && crate::daemon::is_paired_wifi(&info.serial) && !info.is_streaming
}

/// Whether a device is paired but out of reach, so there is nothing to start.
fn is_offline(info: &DeviceInfo) -> bool {
    !info.available && !info.is_streaming && !info.pairing
}

impl ConnectionStatusPage {
    /// Rebuilds the rows and the tray from the devices as grouped: one row each, showing the
    /// way of reaching it that is in use or would be used, and letting the user pick another.
    pub(super) fn render(&self, views: &[GroupView]) {
        let imp = self.imp();
        let actives: Vec<DeviceInfo> = views
            .iter()
            .map(|v| {
                v.members[active_index(&v.members, self.preferred_medium(&v.id).as_deref())].clone()
            })
            .collect();

        // Remove previous Libadwaita ActionRows
        for row in imp.device_rows.borrow_mut().drain(..) {
            imp.devices_group.remove(&row);
        }
        for row in imp.offline_rows.borrow_mut().drain(..) {
            imp.offline_group.remove(&row);
        }

        let stale = stale_pairings(views, crate::daemon::is_paired_wifi);

        // A device that is on the network or on the cable is listed to be started; one that is
        // not is listed apart, with nothing to start. At launch the search for Wi-Fi devices
        // has not finished, so none is called absent yet.
        let settled = imp.settled.get();
        let mut ready = 0;
        for (view, info) in views.iter().zip(&actives) {
            let offline = is_offline(info);
            if offline && !settled {
                continue;
            }
            let row = self.build_row(view, info, stale.contains(&info.serial));
            if offline {
                imp.offline_group.add(&row);
                imp.offline_rows.borrow_mut().push(row);
            } else {
                ready += 1;
                imp.devices_group.add(&row);
                imp.device_rows.borrow_mut().push(row);
            }
        }
        imp.offline_group
            .set_visible(!imp.offline_rows.borrow().is_empty());

        if ready == 0 {
            let row = adw::ActionRow::new();
            if settled {
                row.set_title(i18n::tr("no_devices_title"));
                row.set_subtitle(i18n::tr("no_devices_subtitle"));
                row.add_prefix(&gtk4::Image::from_icon_name("display-symbolic"));
            } else {
                row.set_title(i18n::tr("searching_devices"));
                row.add_prefix(&gtk4::Spinner::builder().spinning(true).build());
            }
            imp.devices_group.add(&row);
            imp.device_rows.borrow_mut().push(row);
        }

        // Update Top Bar Indicator
        if let Some(app) = gio::Application::default() {
            if let Ok(nib_app) = app.downcast::<crate::application::NibApplication>() {
                if let Some(indicator) = nib_app.indicator() {
                    indicator.update_devices(
                        actives
                            .into_iter()
                            .filter(|d| d.available && !d.pairing)
                            .collect(),
                    );
                }
            }
        }
    }

    /// One row: the device, the way it is reached (a menu when there are several), and the
    /// button to start or stop it.
    pub(super) fn build_row(
        &self,
        view: &GroupView,
        info: &DeviceInfo,
        stale: bool,
    ) -> adw::ActionRow {
        let row = adw::ActionRow::new();
        let icon_name = if info.is_computer {
            "computer-symbolic"
        } else if info.is_tablet {
            "tablet-symbolic"
        } else {
            "phone-symbolic"
        };
        row.set_title(&info.name);
        row.set_subtitle(&self.row_subtitle(info, stale));
        row.add_prefix(&gtk4::Image::from_icon_name(icon_name));

        row.add_suffix(&self.medium_widget(view, info));

        // A paired Wi-Fi device that has no other way of reaching it can be forgotten from its
        // options; one with several has that in its connection menu. A pairing that is probably
        // left over from an earlier installation is replaced from here, as that is what is
        // needed next.
        let forgettable = forgettable(view, info);
        if forgettable && stale {
            row.add_suffix(&self.replace_button(&info.serial, &info.name));
        }
        if !info.pairing {
            row.add_suffix(&self.options_button(view, info, forgettable && !stale));
        }

        let btn = self.action_button(info);
        if !is_offline(info) {
            row.add_suffix(&btn);
        }
        row
    }

    /// The line under a device's name: what it is waiting for, or how it is reached.
    fn row_subtitle(&self, info: &DeviceInfo, stale: bool) -> String {
        if info.pairing {
            i18n::tr("wifi_waiting_pair").to_string()
        } else if stale {
            i18n::tr("wifi_reinstalled").to_string()
        } else if !info.available && !info.is_streaming {
            i18n::tr("wifi_offline").to_string()
        } else {
            let id = id_label(&info.serial);
            match self.imp().port_slots.borrow_mut().ports_for(&info.serial) {
                Some((v_port, i_port)) => {
                    format!(
                        "{} • {}",
                        id,
                        i18n::tr("ports_in_use")
                            .replace("{video}", &v_port.to_string())
                            .replace("{input}", &i_port.to_string())
                    )
                }
                None => format!("{} • {}", id, i18n::tr("no_free_ports")),
            }
        }
    }

    /// The button that pairs, starts or stops the device, whichever it is up to.
    fn action_button(&self, info: &DeviceInfo) -> gtk4::Button {
        let btn = gtk4::Button::new();
        let action = if info.pairing {
            "a11y_pair"
        } else if info.is_streaming {
            "a11y_stop"
        } else {
            "a11y_start"
        };
        accessible::name(&btn, &accessible::with_device(i18n::tr(action), &info.name));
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
        btn.connect_clicked(move |btn| {
            if pairing {
                self_clone.pair_device(&serial_clone);
            } else if !BusyButton::is_busy(btn) {
                self_clone.toggle_device(&serial_clone, Some(btn));
            }
        });
        btn
    }

    /// The button of a pairing that is probably left over from an earlier installation of the app
    /// on the device: it forgets it, like the other, and says what to do next. The new pairing
    /// is made the usual way, comparing the code on both screens.
    pub(super) fn replace_button(&self, serial: &str, name: &str) -> gtk4::Button {
        let replace = gtk4::Button::with_label(i18n::tr("replace_pairing"));
        replace.add_css_class("flat");
        replace.set_valign(gtk4::Align::Center);
        accessible::name(
            &replace,
            &accessible::with_device(i18n::tr("a11y_replace"), name),
        );
        let serial = serial.to_string();
        let name = name.to_string();
        let page = self.clone();
        replace.connect_clicked(move |_| {
            let serial = serial.clone();
            let name = name.clone();
            let page = page.clone();
            glib::spawn_future_local(async move {
                if page.confirm_forget(&name).await {
                    crate::daemon::forget_device(&serial);
                    page.notify_user(i18n::tr("replace_next"), &format!("replace-{serial}"));
                }
            });
        });
        replace
    }

    pub(super) fn forget_button(&self, serial: &str, name: &str) -> gtk4::Button {
        let forget = gtk4::Button::with_label(i18n::tr("forget_device"));
        forget.add_css_class("flat");
        forget.set_valign(gtk4::Align::Center);
        accessible::name(
            &forget,
            &accessible::with_device(i18n::tr("a11y_forget"), name),
        );
        let serial = serial.to_string();
        let name = name.to_string();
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
        forget
    }

    /// Shows how the device is reached. With only one way it is a label; with several it is a
    /// menu to pick another, which marks the one the app suggests.
    pub(super) fn medium_widget(&self, view: &GroupView, info: &DeviceInfo) -> gtk4::Widget {
        let conn = Connection::of(&info.serial);
        let content = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        content.append(&gtk4::Image::from_icon_name(conn.icon_name()));
        let text = gtk4::Label::new(Some(i18n::tr(conn.label_key())));
        text.add_css_class("caption");
        content.append(&text);

        if view.members.len() < 2 {
            content.set_valign(gtk4::Align::Center);
            content.set_tooltip_text(Some(i18n::tr(conn.tip_key())));
            content.add_css_class("dim-label");
            return content.upcast();
        }

        content.append(&gtk4::Image::from_icon_name("pan-down-symbolic"));
        let menu = gtk4::MenuButton::new();
        menu.set_child(Some(&content));
        menu.add_css_class("flat");
        menu.set_valign(gtk4::Align::Center);
        menu.set_tooltip_text(Some(i18n::tr(conn.tip_key())));

        let list = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
        if info.is_streaming {
            let hint = gtk4::Label::new(Some(i18n::tr("medium_stop_to_change")));
            hint.add_css_class("caption");
            hint.add_css_class("dim-label");
            hint.set_halign(gtk4::Align::Start);
            hint.set_margin_start(12);
            hint.set_margin_end(12);
            hint.set_margin_top(6);
            hint.set_margin_bottom(6);
            list.append(&hint);
        }
        let recommended = recommended_index(&view.members);
        let popover = gtk4::Popover::new();
        for (at, member) in view.members.iter().enumerate() {
            let is_recommended = Some(at) == recommended;
            list.append(&self.medium_choice(view, info, member, is_recommended, &popover));
        }
        popover.set_child(Some(&list));
        menu.set_popover(Some(&popover));
        menu.upcast()
    }

    /// One way of reaching the device in the menu: what it is, whether it can be picked, and
    /// the way to forget it.
    fn medium_choice(
        &self,
        view: &GroupView,
        info: &DeviceInfo,
        member: &DeviceInfo,
        is_recommended: bool,
        popover: &gtk4::Popover,
    ) -> gtk4::Box {
        let medium = Connection::of(&member.serial);
        let item = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);

        let button = gtk4::Button::new();
        button.add_css_class("flat");
        button.set_hexpand(true);
        let lines = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        lines.set_halign(gtk4::Align::Start);
        let title = if is_recommended {
            format!(
                "{} • {}",
                i18n::tr(medium.label_key()),
                i18n::tr("medium_recommended")
            )
        } else {
            i18n::tr(medium.label_key()).to_string()
        };
        let spoken = if member.serial == info.serial {
            i18n::tr("a11y_selected").replace("{}", &title)
        } else {
            title.clone()
        };
        let title = gtk4::Label::new(Some(&title));
        title.set_halign(gtk4::Align::Start);
        lines.append(&title);
        let note = gtk4::Label::new(Some(if member.available {
            i18n::tr(medium.tip_key())
        } else {
            i18n::tr("wifi_offline")
        }));
        note.set_halign(gtk4::Align::Start);
        note.add_css_class("caption");
        note.add_css_class("dim-label");
        lines.append(&note);
        button.set_child(Some(&lines));
        accessible::name(&button, &spoken);
        button.set_sensitive(member.available && !info.is_streaming);

        let page = self.clone();
        let (group, to) = (view.id.clone(), member.serial.clone());
        let popover_weak = popover.downgrade();
        button.connect_clicked(move |_| {
            if let Some(popover) = popover_weak.upgrade() {
                popover.popdown();
            }
            page.choose_medium(&group, &to);
        });
        item.append(&button);

        if member.serial == info.serial {
            item.append(&gtk4::Image::from_icon_name("object-select-symbolic"));
        }
        if crate::daemon::is_paired_wifi(&member.serial) && !info.is_streaming {
            let forget = self.forget_button(&member.serial, &member.name);
            item.append(&forget);
        }
        item
    }
}

/// A short name for a device's serial, with the way it is connected: `USB: ...` or `Wi-Fi: ...`.
fn id_label(serial: &str) -> String {
    match serial.strip_prefix(crate::daemon::usb_transport::SERIAL_PREFIX) {
        Some(id) => format!("USB: {}", id),
        None if crate::daemon::wifi::cable::is_key(serial) => format!(
            "USB: {}",
            serial
                .chars()
                .skip(crate::daemon::wifi::cable::KEY_PREFIX.len())
                .take(8)
                .collect::<String>()
        ),
        None if crate::daemon::Connection::of(serial) == crate::daemon::Connection::Wifi => {
            format!(
                "Wi-Fi: {}",
                serial.chars().skip(5).take(8).collect::<String>()
            )
        }
        None => serial.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_is_named_by_how_it_is_connected_and_the_start_of_its_id() {
        assert_eq!(id_label("usb:ABC123"), "USB: ABC123");
        assert_eq!(id_label("iosusb:0123456789abcdef"), "USB: 01234567");
        assert_eq!(id_label("wifi:0123456789abcdef"), "Wi-Fi: 01234567");
    }
}
