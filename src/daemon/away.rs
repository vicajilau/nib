//! Knowing when the computer is locked or asleep.
//!
//! GNOME closes the screen-sharing portal sessions when the screen locks and a suspend breaks
//! the link to the device, so a stream that ends that way is not one the user stopped. Telling
//! the two apart lets the app start the stream again once the user is back.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long after the computer comes back a stream that ended still counts as ended by the
/// lock or the sleep: the app only notices a closed session on its next poll.
const AFTERMATH: Duration = Duration::from_secs(30);

#[derive(Default)]
struct State {
    /// Reasons the computer is away right now; a lock and a sleep can overlap.
    locked: bool,
    asleep: bool,
    /// When the computer last stopped being away.
    back_at: Option<Instant>,
    /// When the computer last became away.
    began_at: Option<Instant>,
}

static STATE: Mutex<State> = Mutex::new(State {
    locked: false,
    asleep: false,
    back_at: None,
    began_at: None,
});

fn update(change: impl FnOnce(&mut State)) {
    let mut state = super::sync::lock(&STATE);
    let was_away = state.locked || state.asleep;
    change(&mut state);
    let is_away = state.locked || state.asleep;
    if was_away && !is_away {
        state.back_at = Some(Instant::now());
    }
    if !was_away && is_away {
        state.began_at = Some(Instant::now());
    }
}

/// Records that the screen was locked or unlocked.
pub fn set_locked(locked: bool) {
    update(|s| s.locked = locked);
}

/// Records that the computer is going to sleep or has woken up.
pub fn set_asleep(asleep: bool) {
    update(|s| s.asleep = asleep);
}

/// Whether the user is away right now.
pub fn is_away() -> bool {
    let state = super::sync::lock(&STATE);
    state.locked || state.asleep
}

/// Whether a stream that closed at `closed_at` was most likely closed by the computer being
/// locked or put to sleep, rather than by the user. The desktop can announce the lock a moment
/// after the session closes, so this can turn true some seconds after the closure.
pub fn explains_a_closed_stream(closed_at: Instant) -> bool {
    let state = super::sync::lock(&STATE);
    let near = |moment: Option<Instant>| moment.is_some_and(|m| m + AFTERMATH >= closed_at);
    state.locked || state.asleep || near(state.back_at) || near(state.began_at)
}

/// Follows the lock and sleep signals of the desktop for as long as the application runs. Must
/// be called from the GTK main thread; a bus that can't be reached just leaves the state as it
/// is, so streams that end are never restarted.
pub fn watch() {
    use gtk4::gio;
    use gtk4::glib;

    #[allow(deprecated)] // the replacement drops the subscription with its handle
    glib::MainContext::default().spawn_local(async move {
        if let Ok(system) = gio::bus_get_future(gio::BusType::System).await {
            system.signal_subscribe(
                Some("org.freedesktop.login1"),
                Some("org.freedesktop.login1.Manager"),
                Some("PrepareForSleep"),
                Some("/org/freedesktop/login1"),
                None,
                gio::DBusSignalFlags::NONE,
                |_, _, _, _, _, params| {
                    if let Some((sleeping,)) = params.get::<(bool,)>() {
                        tracing::debug!("Sleep state changed: asleep={}", sleeping);
                        set_asleep(sleeping);
                    }
                },
            );
        }
        if let Ok(session) = gio::bus_get_future(gio::BusType::Session).await {
            session.signal_subscribe(
                None,
                Some("org.gnome.ScreenSaver"),
                Some("ActiveChanged"),
                None,
                None,
                gio::DBusSignalFlags::NONE,
                |_, _, _, _, _, params| {
                    if let Some((locked,)) = params.get::<(bool,)>() {
                        tracing::debug!("Screen lock changed: locked={}", locked);
                        set_locked(locked);
                    }
                },
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    // The state is process-wide, so the cases share one test.
    #[test]
    fn tells_a_lock_from_a_stop_by_the_user() {
        set_locked(false);
        set_asleep(false);
        assert!(!is_away());

        let long_ago = Instant::now() - AFTERMATH - Duration::from_secs(5);
        set_locked(true);
        assert!(is_away());
        assert!(explains_a_closed_stream(Instant::now()));

        set_asleep(true);
        set_locked(false);
        assert!(is_away(), "still asleep after the unlock");

        set_asleep(false);
        assert!(!is_away());
        assert!(
            explains_a_closed_stream(Instant::now()),
            "a stream found closed just after coming back still counts"
        );

        update(|s| {
            s.back_at = Some(long_ago);
            s.began_at = Some(long_ago);
        });
        assert!(
            !explains_a_closed_stream(Instant::now()),
            "long after, it was the user"
        );
        assert!(
            explains_a_closed_stream(long_ago),
            "a stream that closed during that time was not"
        );
    }
}
