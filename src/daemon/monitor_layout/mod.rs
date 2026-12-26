//! Remembers how the user arranges the screens while a device is the extra screen, and puts
//! them back that way.
//!
//! GNOME keeps the layout of a set of screens by their serial numbers, and Mutter gives each
//! screen it makes for a screen cast a new one, so with the extra screen in it the set is never
//! one it has a layout for (Mutter issue 5145). It lays all of them out by default: the extra
//! screen on the far side, and the user's own arrangement of the real ones lost for as long as
//! the stream lasts. Until that is fixed there, this keeps the arrangement itself: it follows
//! the layout while a stream lasts, notes where every screen is relative to the main one and at what scale, and
//! puts them back when the extra screen appears again.
//!
//! It only changes places and scales, never anything else, and only to an arrangement of the same screens
//! in which none overlap and all are connected, which the compositor takes. The change lasts for
//! the session and does not touch the user's saved layouts.

mod dbus;
mod geometry;

use dbus::DisplayConfig;
use futures_util::StreamExt;
use std::time::Duration;

mod appearance;
mod arrangement;
mod placement;
use appearance::{Appearance, SavedInSettings};
pub use arrangement::Arrangement;
pub use placement::Placement;

/// How long to let a burst of changes settle before looking at the layout.
const SETTLE: Duration = Duration::from_millis(300);

/// Follows the layout until the task is aborted, for the stream to `device`.
pub async fn follow(device: String) {
    let config = match DisplayConfig::connect().await {
        Ok(config) => config,
        Err(e) => {
            tracing::debug!("The display layout is out of reach: {e}");
            return;
        }
    };
    let Ok(mut changes) = config.changes().await else {
        return;
    };

    let mut state = Appearance::default();
    loop {
        match config.layout().await {
            Ok(layout) => {
                state
                    .react(&config, &SavedInSettings, &device, &layout)
                    .await
            }
            Err(e) => tracing::debug!("Couldn't read the display layout: {e}"),
        }
        if changes.next().await.is_none() {
            return;
        }
        tokio::time::sleep(SETTLE).await;
        while futures_util::poll!(changes.next()).is_ready() {}
    }
}
