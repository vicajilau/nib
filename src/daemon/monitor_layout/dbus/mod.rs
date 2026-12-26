//! The compositor's display configuration, over `org.gnome.Mutter.DisplayConfig`: what the
//! screens are, where each is, and putting them somewhere else.

use super::geometry::Rect;
use ashpd::zbus::{OwnedVariant, Variant};
use std::collections::HashMap;

mod display_config;
mod layout;
mod target;
pub use display_config::DisplayConfig;
pub use layout::Layout;
pub use target::Target;

const DEST: &str = "org.gnome.Mutter.DisplayConfig";
const PATH: &str = "/org/gnome/Mutter/DisplayConfig";
/// The vendor Mutter gives the screens it makes for screen casts.
const VIRTUAL_VENDOR: &str = "MetaVendor";
/// Changes the layout for as long as the session lasts, without writing `monitors.xml`.
const TEMPORARY: u32 = 1;

type MonitorId = (String, String, String, String);
type Props = HashMap<String, OwnedVariant>;
type Mode = (String, i32, i32, f64, f64, Vec<f64>, Props);
type RawMonitor = (MonitorId, Vec<Mode>, Props);
type RawLogical = (i32, i32, f64, u32, bool, Vec<MonitorId>, Props);
type RawState = (u32, Vec<RawMonitor>, Vec<RawLogical>, Props);
type ConfigMonitor<'a> = (String, String, HashMap<String, Variant<'a>>);
type ConfigLogical<'a> = (i32, i32, f64, u32, bool, Vec<ConfigMonitor<'a>>);

/// One screen as the desktop lays it out.
pub(crate) struct Screen {
    /// Where it is and how big, in the layout's own (logical) pixels.
    rect: Rect,
    /// Its size in the monitors' own pixels, before the scale.
    pixels: (i32, i32),
    scale: f64,
    /// The scales its monitors can all be set to in the mode they are in.
    scales: Vec<f64>,
    transform: u32,
    primary: bool,
    /// The monitors it shows, each with the mode it is in and the settings to keep when asking
    /// for a new layout.
    monitors: Vec<(MonitorId, String, HashMap<String, u32>)>,
}

impl Screen {
    fn is_virtual(&self) -> bool {
        self.monitors.iter().any(|(id, ..)| id.1 == VIRTUAL_VENDOR)
    }

    /// What names the screen from one time to the next, as the compositor names it: the
    /// vendor, product and serial of its monitors, never the port. The screen made for a
    /// screen cast has no lasting name, so it is called by what it is.
    /// The size it takes up in the layout at `scale`.
    fn logical_size(&self, scale: f64, layout_mode: u32) -> (i32, i32) {
        size_in_layout(self.pixels, scale, layout_mode)
    }

    fn key(&self) -> String {
        if self.is_virtual() {
            return "virtual".to_string();
        }
        let mut ids: Vec<String> = self
            .monitors
            .iter()
            .map(|(id, ..)| format!("{} {} {}", id.1, id.2, id.3))
            .collect();
        ids.sort();
        ids.join(" + ")
    }
}

fn screen_of(logical: &RawLogical, monitors: &[RawMonitor], layout_mode: u32) -> Screen {
    let (x, y, scale, transform, primary, ids, _) = logical;
    let mut pixels = (0, 0);
    let mut scales: Option<Vec<f64>> = None;
    let mut shown = Vec::new();
    for id in ids {
        let Some((_, modes, props)) = monitors.iter().find(|m| &m.0 == id) else {
            continue;
        };
        let current = modes.iter().find(|m| {
            m.6.get("is-current")
                .and_then(|v| bool::try_from(v).ok())
                .unwrap_or(false)
        });
        if let Some(mode) = current {
            pixels = pixels.max((mode.1, mode.2));
            // Only what every monitor of the screen can do.
            scales = Some(match scales {
                None => mode.5.clone(),
                Some(known) => known
                    .into_iter()
                    .filter(|k| mode.5.iter().any(|s| same_scale(*s, *k)))
                    .collect(),
            });
            // What the compositor would otherwise put back to its default.
            let kept = ["color-mode", "rgb-range"]
                .into_iter()
                .filter_map(|k| Some((k.to_string(), u32::try_from(props.get(k)?).ok()?)))
                .collect();
            shown.push((id.clone(), mode.0.clone(), kept));
        }
    }
    // A quarter turn swaps width and height.
    if transform % 2 == 1 {
        pixels = (pixels.1, pixels.0);
    }
    let (w, h) = size_in_layout(pixels, *scale, layout_mode);
    Screen {
        rect: Rect { x: *x, y: *y, w, h },
        pixels,
        scale: *scale,
        scales: scales.unwrap_or_default(),
        transform: *transform,
        primary: *primary,
        monitors: shown,
    }
}

/// The size a screen takes up in the layout.
fn size_in_layout((w, h): (i32, i32), scale: f64, layout_mode: u32) -> (i32, i32) {
    let divisor = if layout_mode == 1 { scale } else { 1.0 };
    (
        (f64::from(w) / divisor).round() as i32,
        (f64::from(h) / divisor).round() as i32,
    )
}

/// Scales come as floating point numbers and are the same when they differ by no more than
/// the rounding of a few decimals.
fn same_scale(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screen_takes_up_its_pixels_over_the_scale() {
        assert_eq!(size_in_layout((2560, 1600), 1.0, 1), (2560, 1600));
        assert_eq!(size_in_layout((2560, 1600), 2.0, 1), (1280, 800));
        assert_eq!(
            size_in_layout((1920, 1200), 1.3333333730697632, 1),
            (1440, 900)
        );
    }

    #[test]
    fn when_the_layout_counts_pixels_the_scale_does_not_change_the_size() {
        assert_eq!(size_in_layout((2560, 1600), 2.0, 0), (2560, 1600));
    }

    #[test]
    fn scales_that_differ_by_rounding_are_the_same() {
        assert!(same_scale(1.3333333730697632, 1.333333333));
        assert!(!same_scale(1.25, 1.5));
    }
}
