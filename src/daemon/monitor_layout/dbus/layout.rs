use super::same_scale;
use super::Screen;
use super::Target;
use crate::daemon::monitor_layout::geometry::{offset_from, place};
use crate::daemon::monitor_layout::{Arrangement, Placement};
use std::collections::BTreeMap;

/// The desktop's layout at one moment.
pub struct Layout {
    /// How the layout counts its size: by the scale (1), or in the monitors' pixels (0).
    pub(crate) layout_mode: u32,
    /// The layout's own serial, which the compositor wants back with a new one so that a change
    /// made over a stale reading is refused.
    pub(crate) serial: u32,
    pub(in crate::daemon::monitor_layout) screens: Vec<Screen>,
}

impl Layout {
    /// Where each screen is relative to the main one, and its scale, by the screens' keys, with
    /// the main screen's key. Nothing when the layout can't be told apart: no main screen, a
    /// screen cast screen that is not exactly one, or two screens with the same key.
    pub fn arrangement(&self) -> Option<Arrangement> {
        let main = self.screens.iter().find(|s| s.primary)?;
        if self.screens.iter().filter(|s| s.is_virtual()).count() != 1 {
            return None;
        }
        let mut places = BTreeMap::new();
        for screen in &self.screens {
            let (x, y) = offset_from(&main.rect, &screen.rect);
            let place = Placement {
                x,
                y,
                scale: screen.scale,
            };
            if places.insert(screen.key(), place).is_some() {
                return None;
            }
        }
        Some(Arrangement {
            main: main.key(),
            places,
        })
    }

    /// What the screens would be in `arrangement`, or nothing if it is not for these screens. A
    /// scale a screen can't be set to is left as it is.
    pub fn targets_for(&self, arrangement: &Arrangement) -> Option<Vec<Target>> {
        let main = self.screens.iter().find(|s| s.primary)?;
        if arrangement.main != main.key() || arrangement.places.len() != self.screens.len() {
            return None;
        }
        arrangement
            .places
            .iter()
            .map(|(key, wanted)| {
                let screen = self.screens.iter().find(|s| s.key() == *key)?;
                let scale = if screen.scales.iter().any(|s| same_scale(*s, wanted.scale)) {
                    wanted.scale
                } else {
                    screen.scale
                };
                let size = screen.logical_size(scale, self.layout_mode);
                Some(Target {
                    key: key.clone(),
                    rect: place(&main.rect, (wanted.x, wanted.y), size),
                    scale,
                })
            })
            .collect()
    }
}
