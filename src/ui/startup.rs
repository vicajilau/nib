//! The two switches that say how Nib starts with the user's session: whether it starts at all, and
//! whether its window opens when it does. What they show is read from the autostart file each
//! time, and what they do is write it (see [`crate::autostart`]).

use crate::autostart::{self, Startup};
use crate::i18n;
use crate::ui::receiving::Notify;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::rc::Rc;

/// How the switch for the window looks: whether it is on, and whether it can be changed.
#[derive(Debug, PartialEq, Eq)]
struct WindowSwitch {
    on: bool,
    can_change: bool,
}

/// The window switch for what the file says and whether the desktop has a top bar icon. Without
/// one the window is always what opens, because it would be the only sign that Nib is running,
/// so the choice is not offered. While Nib does not start there is nothing to choose either.
fn window_switch(startup: Startup, has_tray: bool) -> WindowSwitch {
    WindowSwitch {
        on: startup.shows_window || !has_tray,
        can_change: startup.enabled && has_tray,
    }
}

/// The group with both switches. `has_tray` is whether Nib could put its icon in the top bar.
pub fn group(has_tray: bool, notify: Notify) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    group.set_title(i18n::tr("startup_group_title"));

    let startup = autostart::current();
    let login = adw::SwitchRow::new();
    login.set_title(i18n::tr("startup_login_title"));
    login.set_subtitle(i18n::tr("startup_login_subtitle"));
    login.set_active(startup.enabled);
    group.add(&login);

    let window = adw::SwitchRow::new();
    window.set_title(i18n::tr("startup_window_title"));
    window.set_subtitle(i18n::tr(if has_tray {
        "startup_window_subtitle"
    } else {
        "startup_no_tray"
    }));
    let shown = window_switch(startup, has_tray);
    window.set_active(shown.on);
    window.set_sensitive(shown.can_change);
    group.add(&window);

    // Writes what the switches say, and puts them back if that was not possible. Putting them back
    // changes them, which would write again, hence the guard.
    let settling = Rc::new(std::cell::Cell::new(false));
    let write = {
        let (login, window, settling) = (login.clone(), window.clone(), settling.clone());
        Rc::new(move || {
            if settling.get() {
                return;
            }
            let wanted = Startup {
                enabled: login.is_active(),
                shows_window: window.is_active(),
            };
            if let Err(e) = autostart::apply(wanted.enabled, wanted.shows_window) {
                tracing::warn!("Couldn't change how Nib starts: {e}");
                notify(i18n::tr("startup_failed"), "startup-failed");
                settling.set(true);
                let now = autostart::current();
                login.set_active(now.enabled);
                let shown = window_switch(now, has_tray);
                window.set_active(shown.on);
                settling.set(false);
            }
            // The window switch is open while Nib starts; the switches now show what the file says.
            window.set_sensitive(login.is_active() && has_tray);
        })
    };
    let again = write.clone();
    login.connect_active_notify(move |_| write());
    window.connect_active_notify(move |_| again());
    group
}

#[cfg(test)]
mod tests {
    use super::*;

    fn startup(enabled: bool, shows_window: bool) -> Startup {
        Startup {
            enabled,
            shows_window,
        }
    }

    #[test]
    fn with_an_icon_the_choice_is_open_only_while_nib_starts() {
        assert_eq!(
            window_switch(startup(true, false), true),
            WindowSwitch {
                on: false,
                can_change: true
            }
        );
        assert!(!window_switch(startup(false, true), true).can_change);
    }

    #[test]
    fn without_an_icon_the_window_always_opens_and_cannot_be_hidden() {
        assert_eq!(
            window_switch(startup(true, false), false),
            WindowSwitch {
                on: true,
                can_change: false
            }
        );
    }
}
