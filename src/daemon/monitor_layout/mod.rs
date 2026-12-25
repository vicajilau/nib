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

use dbus::{DisplayConfig, Layout};
use futures_util::StreamExt;
use geometry::is_valid_layout;
use std::collections::BTreeMap;
use std::time::Duration;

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
            Ok(layout) => react(&config, &device, &layout, &mut state).await,
            Err(e) => tracing::debug!("Couldn't read the display layout: {e}"),
        }
        if changes.next().await.is_none() {
            return;
        }
        tokio::time::sleep(SETTLE).await;
        while futures_util::poll!(changes.next()).is_ready() {}
    }
}

/// Where a screen is relative to the main one, and its scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// The screen's corner from the main screen's corner.
    pub x: i32,
    pub y: i32,
    pub scale: f64,
}

/// Where every screen is relative to the main one, and at what scale.
#[derive(Clone, Debug, PartialEq)]
pub struct Arrangement {
    /// The main screen, by its key.
    pub main: String,
    /// Each screen, by key.
    pub places: BTreeMap<String, Placement>,
}

/// What is known of the arrangement since the extra screen last came.
#[derive(Default)]
struct Appearance {
    /// Whether the saved arrangement was already looked at, and put back if it could be.
    seen: bool,
    /// The arrangement as far as anything has been decided about it. A different one is the
    /// user's doing and is what gets remembered.
    baseline: Option<Arrangement>,
}

/// Looks at the layout once: puts the saved arrangement back when the extra screen has just
/// come, and remembers a new one when the user has changed it since.
async fn react(config: &DisplayConfig<'_>, device: &str, layout: &Layout, state: &mut Appearance) {
    let Some(current) = layout.arrangement() else {
        *state = Appearance::default();
        return;
    };

    if !state.seen {
        state.seen = true;
        state.baseline = Some(current.clone());
        if let Some(saved) = crate::settings::load_arrangement(device) {
            if saved != current {
                restore(config, layout, saved, state).await;
            }
        }
        return;
    }

    if state.baseline.as_ref() != Some(&current) {
        crate::settings::save_arrangement(device, &current);
        state.baseline = Some(current);
    }
}

/// Puts the screens as `saved` has them, if they are the same screens and it would fit.
async fn restore(
    config: &DisplayConfig<'_>,
    layout: &Layout,
    saved: Arrangement,
    state: &mut Appearance,
) {
    let Some(targets) = layout.targets_for(&saved) else {
        tracing::debug!("The screens are not the ones the arrangement was made for");
        return;
    };
    let rects: Vec<_> = targets.iter().map(|t| t.rect).collect();
    if !is_valid_layout(&rects) {
        tracing::debug!("The arrangement that was left would not fit now");
        return;
    }
    match config.arrange(layout, &targets).await {
        Ok(()) => {
            tracing::info!("Put the screens back the way they were left");
            state.baseline = Some(saved);
        }
        Err(e) => tracing::warn!("Couldn't arrange the screens: {e}"),
    }
}
