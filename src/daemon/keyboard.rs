//! Typing from the device: every key it reports is pressed and released on the computer through
//! the same portal session that carries the screen.
//!
//! The portal takes the key as an X11 keysym, which names the character itself instead of a
//! position on a particular layout. Text typed on the device therefore comes out the same
//! whatever layout the computer has, accents and symbols included.

use ashpd::desktop::remote_desktop::{KeyState, NotifyKeyboardKeysymOptions, RemoteDesktop};
use ashpd::desktop::Session;
use std::sync::Arc;
use tokio::sync::mpsc;

/// Starts typing whatever keysyms are sent to the returned channel, until every sender is
/// dropped. A key that can't be typed is logged and the rest go on.
pub fn start(session: Arc<Session<RemoteDesktop>>) -> mpsc::UnboundedSender<u32> {
    let (tx, mut rx) = mpsc::unbounded_channel::<u32>();
    tokio::spawn(async move {
        let remote_desktop = match RemoteDesktop::new().await {
            Ok(proxy) => proxy,
            Err(e) => {
                tracing::warn!("Typing from the device is unavailable: {e}");
                return;
            }
        };
        while let Some(keysym) = rx.recv().await {
            for state in [KeyState::Pressed, KeyState::Released] {
                if let Err(e) = remote_desktop
                    .notify_keyboard_keysym(
                        &session,
                        keysym as i32,
                        state,
                        NotifyKeyboardKeysymOptions::default(),
                    )
                    .await
                {
                    tracing::warn!("Couldn't type keysym {keysym:#x}: {e}");
                    break;
                }
            }
        }
    });
    tx
}
