//! Typing from the device: every key it reports is pressed and released on the computer through
//! a portal session of its own.
//!
//! The portal takes the key as an X11 keysym, which names the character itself instead of a
//! position on a particular layout. Text typed on the device therefore comes out the same
//! whatever layout the computer has, accents and symbols included.
//!
//! A key the device holds down, such as Ctrl waiting for the letter it goes with, is kept track
//! of so that it is let go when the device lets go of it, or goes away without doing so.

use crate::daemon::input_injector::{KeyAction, KeyEvent};
use ashpd::desktop::remote_desktop::{
    DeviceType, KeyState, NotifyKeyboardKeysymOptions, RemoteDesktop, SelectDevicesOptions,
};
use ashpd::desktop::{PersistMode, Session};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

/// How long a key can be held before it is let go of by this side. A key that stays down for
/// longer than this was not let go of by whoever pressed it: the link dropped, or it was told the
/// wrong key. Left down, it makes everything typed on the computer afterwards come out with it.
pub const MAX_HELD: Duration = Duration::from_secs(15);

/// The keys held, and since when.
pub type Held = HashMap<u32, Instant>;

/// What to do on the computer for a [`KeyEvent`], given the keys it is holding: the presses and
/// releases in order, and the keys held afterwards.
pub fn plan(held: &mut Held, event: KeyEvent, now: Instant) -> Vec<(u32, KeyState)> {
    match event {
        KeyEvent::Key {
            keysym,
            action: KeyAction::Typed,
        } => vec![(keysym, KeyState::Pressed), (keysym, KeyState::Released)],
        KeyEvent::Key {
            keysym,
            action: KeyAction::Down,
        } => {
            // A key that is already down is not pressed again.
            if held.insert(keysym, now).is_none() {
                vec![(keysym, KeyState::Pressed)]
            } else {
                // Pressed again, so it has not been forgotten.
                Vec::new()
            }
        }
        KeyEvent::Key {
            keysym,
            action: KeyAction::Up,
        } => {
            if held.remove(&keysym).is_some() {
                vec![(keysym, KeyState::Released)]
            } else {
                Vec::new()
            }
        }
        KeyEvent::ReleaseAll => {
            let mut keys: Vec<u32> = held.drain().map(|(keysym, _)| keysym).collect();
            keys.sort_unstable();
            keys.into_iter()
                .map(|keysym| (keysym, KeyState::Released))
                .collect()
        }
    }
}

/// The keys that have been held for too long, to be let go of. They are taken out of `held`.
pub fn expired(held: &mut Held, now: Instant) -> Vec<(u32, KeyState)> {
    let mut keys: Vec<u32> = held
        .iter()
        .filter(|(_, since)| now.duration_since(**since) >= MAX_HELD)
        .map(|(keysym, _)| *keysym)
        .collect();
    keys.sort_unstable();
    for keysym in &keys {
        held.remove(keysym);
    }
    keys.into_iter()
        .map(|keysym| (keysym, KeyState::Released))
        .collect()
}

/// Opens a portal session for the keyboard alone.
///
/// The session that carries the screen can't be used: once it has connected to libei the portal
/// refuses its `NotifyKeyboard` calls, as it takes either one way of injecting input or the other.
async fn open_session() -> Result<(RemoteDesktop, Session<RemoteDesktop>), ashpd::Error> {
    let remote_desktop = RemoteDesktop::new().await?;
    let session = remote_desktop.create_session(Default::default()).await?;
    let remembered = super::permission::load("keyboard");
    remote_desktop
        .select_devices(
            &session,
            SelectDevicesOptions::default()
                .set_devices(DeviceType::KEYBOARD)
                .set_persist_mode(PersistMode::ExplicitlyRevoked)
                .set_restore_token(remembered.as_deref()),
        )
        .await?;
    let response = remote_desktop
        .start(&session, None, Default::default())
        .await?
        .response()?;
    tracing::debug!(
        "Portal restore token for the keyboard: {}",
        response.restore_token().is_some()
    );
    super::permission::save("keyboard", response.restore_token());
    Ok((remote_desktop, session))
}

/// Starts typing whatever is sent to the returned channel, until every sender is dropped. A key
/// that can't be typed is logged and the rest go on.
pub async fn start() -> mpsc::UnboundedSender<KeyEvent> {
    let (tx, mut rx) = mpsc::unbounded_channel::<KeyEvent>();
    let (remote_desktop, session) = match open_session().await {
        Ok(opened) => opened,
        Err(e) => {
            tracing::warn!("Typing from the device is unavailable: {e}");
            return tx;
        }
    };
    tokio::spawn(async move {
        let mut held = Held::new();
        let mut check = tokio::time::interval(Duration::from_secs(1));
        let send = |keysym: u32, state: KeyState| {
            let (remote_desktop, session) = (&remote_desktop, &session);
            async move {
                remote_desktop
                    .notify_keyboard_keysym(
                        session,
                        keysym as i32,
                        state,
                        NotifyKeyboardKeysymOptions::default(),
                    )
                    .await
                    .map_err(|e| tracing::warn!("Couldn't type keysym {keysym:#x}: {e}"))
            }
        };
        loop {
            let due = tokio::select! {
                event = rx.recv() => match event {
                    Some(event) => plan(&mut held, event, Instant::now()),
                    None => break,
                },
                _ = check.tick() => expired(&mut held, Instant::now()),
            };
            for (keysym, state) in due {
                if send(keysym, state).await.is_err() {
                    break;
                }
            }
        }
        // Nothing is left pressed when the stream ends.
        for (keysym, state) in plan(&mut held, KeyEvent::ReleaseAll, Instant::now()) {
            let _ = send(keysym, state).await;
        }
        let _ = session.close().await;
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTRL: u32 = 0xffe3;
    const C: u32 = 0x63;

    fn key(keysym: u32, action: KeyAction) -> KeyEvent {
        KeyEvent::Key { keysym, action }
    }

    fn presses(plan: &[(u32, KeyState)]) -> Vec<(u32, bool)> {
        plan.iter()
            .map(|(keysym, state)| (*keysym, matches!(state, KeyState::Pressed)))
            .collect()
    }

    #[test]
    fn a_typed_key_is_pressed_and_released() {
        let mut held = Held::new();
        let plan = plan(&mut held, key(C, KeyAction::Typed), Instant::now());
        assert_eq!(presses(&plan), vec![(C, true), (C, false)]);
        assert!(held.is_empty());
    }

    #[test]
    fn a_modifier_is_held_until_it_is_let_go() {
        let mut held = Held::new();
        assert_eq!(
            presses(&plan(&mut held, key(CTRL, KeyAction::Down), Instant::now())),
            vec![(CTRL, true)]
        );
        assert_eq!(
            presses(&plan(&mut held, key(C, KeyAction::Typed), Instant::now())),
            vec![(C, true), (C, false)]
        );
        assert!(held.contains_key(&CTRL));
        assert_eq!(
            presses(&plan(&mut held, key(CTRL, KeyAction::Up), Instant::now())),
            vec![(CTRL, false)]
        );
        assert!(held.is_empty());
    }

    #[test]
    fn pressing_a_held_key_again_or_letting_go_of_one_not_held_does_nothing() {
        let mut held = Held::new();
        plan(&mut held, key(CTRL, KeyAction::Down), Instant::now());
        assert!(plan(&mut held, key(CTRL, KeyAction::Down), Instant::now()).is_empty());
        assert!(plan(&mut held, key(0xffe9, KeyAction::Up), Instant::now()).is_empty());
        assert_eq!(held.len(), 1);
    }

    #[test]
    fn releasing_all_lets_go_of_everything_held_and_only_that() {
        let mut held = Held::new();
        plan(&mut held, key(CTRL, KeyAction::Down), Instant::now());
        plan(&mut held, key(0xffe9, KeyAction::Down), Instant::now());
        plan(&mut held, key(C, KeyAction::Typed), Instant::now());
        let plan = plan(&mut held, KeyEvent::ReleaseAll, Instant::now());
        assert_eq!(presses(&plan), vec![(0xffe3, false), (0xffe9, false)]);
        assert!(held.is_empty());
        assert!(super::plan(&mut held, KeyEvent::ReleaseAll, Instant::now()).is_empty());
    }

    #[test]
    fn a_key_held_for_too_long_is_let_go_of_and_one_held_for_less_is_not() {
        let start = Instant::now();
        let mut held = Held::new();
        plan(&mut held, key(0xffe1, KeyAction::Down), start);
        plan(&mut held, key(CTRL, KeyAction::Down), start + MAX_HELD / 2);
        // Just before the time is up nothing is let go of.
        assert!(expired(&mut held, start + MAX_HELD - Duration::from_millis(1)).is_empty());
        // Shift is, and Ctrl, pressed later, stays until its own time.
        assert_eq!(
            presses(&expired(&mut held, start + MAX_HELD)),
            vec![(0xffe1, false)]
        );
        assert!(held.contains_key(&CTRL) && held.len() == 1);
        assert_eq!(
            presses(&expired(&mut held, start + MAX_HELD * 2)),
            vec![(CTRL, false)]
        );
        assert!(held.is_empty());
    }
}
