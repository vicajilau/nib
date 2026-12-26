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

/// Screens and layouts made by hand, for tests here and in what uses them.
#[cfg(test)]
pub(in crate::daemon::monitor_layout) mod testing {
    use super::*;

    /// A screen of `w` by `h` logical pixels at (`x`, `y`), whose monitor is `serial` of `vendor`.
    /// It can be set to the scales 1, 1.25, 1.5 and 2.
    pub fn screen(
        vendor: &str,
        serial: &str,
        (x, y, w, h): (i32, i32, i32, i32),
        scale: f64,
        primary: bool,
    ) -> Screen {
        let id = (
            "DP-1".to_string(),
            vendor.to_string(),
            "product".to_string(),
            serial.to_string(),
        );
        Screen {
            rect: Rect { x, y, w, h },
            pixels: (
                (f64::from(w) * scale).round() as i32,
                (f64::from(h) * scale).round() as i32,
            ),
            scale,
            scales: vec![1.0, 1.25, 1.5, 2.0],
            transform: 0,
            primary,
            monitors: vec![(id, "mode".to_string(), HashMap::new())],
        }
    }

    /// The screen Mutter makes for a screen cast.
    pub fn extra(at: (i32, i32, i32, i32)) -> Screen {
        screen(VIRTUAL_VENDOR, "", at, 1.0, false)
    }

    /// A layout of `screens`, counted by the scale as GNOME does by default.
    pub fn layout(screens: Vec<Screen>) -> Layout {
        Layout {
            layout_mode: 1,
            serial: 7,
            screens,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;
    use crate::daemon::monitor_layout::Arrangement;

    const MAIN: (i32, i32, i32, i32) = (0, 0, 1920, 1080);

    fn main_screen() -> Screen {
        screen("DEL", "A1", MAIN, 1.0, true)
    }

    #[test]
    fn the_extra_screen_is_called_by_what_it_is_and_a_real_one_by_its_monitor() {
        assert_eq!(extra((1920, 0, 2560, 1600)).key(), "virtual");
        assert_eq!(main_screen().key(), "DEL product A1");
    }

    #[test]
    fn a_screen_is_not_called_by_the_port_it_is_plugged_into() {
        let mut moved = main_screen();
        moved.monitors[0].0 .0 = "HDMI-2".to_string();
        assert_eq!(moved.key(), main_screen().key());
    }

    #[test]
    fn nothing_is_arranged_without_a_main_screen() {
        let layout = layout(vec![
            screen("DEL", "A1", MAIN, 1.0, false),
            extra((1920, 0, 2560, 1600)),
        ]);
        assert!(layout.arrangement().is_none());
    }

    #[test]
    fn nothing_is_arranged_unless_there_is_exactly_one_extra_screen() {
        assert!(layout(vec![main_screen()]).arrangement().is_none());
        let two = layout(vec![
            main_screen(),
            extra((1920, 0, 100, 100)),
            extra((0, 1080, 100, 100)),
        ]);
        assert!(two.arrangement().is_none());
    }

    #[test]
    fn nothing_is_arranged_when_two_screens_cannot_be_told_apart() {
        let twin = screen("DEL", "A1", (0, 1080, 1920, 1080), 1.0, false);
        let layout = layout(vec![main_screen(), twin, extra((1920, 0, 2560, 1600))]);
        assert!(layout.arrangement().is_none());
    }

    #[test]
    fn the_arrangement_is_where_each_screen_is_from_the_main_one() {
        let layout = layout(vec![
            main_screen(),
            screen("LG", "B2", (-1280, 200, 1280, 800), 1.5, false),
            extra((1920, 0, 2560, 1600)),
        ]);
        let arrangement = layout.arrangement().unwrap();
        assert_eq!(arrangement.main, "DEL product A1");
        assert_eq!(arrangement.places.len(), 3);
        let at = |key: &str| arrangement.places[key];
        assert_eq!((at("virtual").x, at("virtual").y), (1920, 0));
        assert_eq!((at("LG product B2").x, at("LG product B2").y), (-1280, 200));
        assert_eq!(at("LG product B2").scale, 1.5);
    }

    #[test]
    fn the_arrangement_follows_the_main_screen_wherever_it_is() {
        let at_origin = layout(vec![main_screen(), extra((1920, 0, 2560, 1600))]);
        let shifted = layout(vec![
            screen("DEL", "A1", (500, 300, 1920, 1080), 1.0, true),
            extra((2420, 300, 2560, 1600)),
        ]);
        assert_eq!(at_origin.arrangement(), shifted.arrangement());
    }

    fn wanted(offset: (i32, i32), scale: f64) -> Arrangement {
        let mut places = std::collections::BTreeMap::new();
        places.insert(
            "DEL product A1".to_string(),
            crate::daemon::monitor_layout::Placement {
                x: 0,
                y: 0,
                scale: 1.0,
            },
        );
        places.insert(
            "virtual".to_string(),
            crate::daemon::monitor_layout::Placement {
                x: offset.0,
                y: offset.1,
                scale,
            },
        );
        Arrangement {
            main: "DEL product A1".to_string(),
            places,
        }
    }

    #[test]
    fn the_targets_put_each_screen_where_the_arrangement_says() {
        let layout = layout(vec![main_screen(), extra((1920, 0, 2560, 1600))]);
        let targets = layout.targets_for(&wanted((-2560, 100), 1.0)).unwrap();
        let virtual_screen = targets.iter().find(|t| t.key == "virtual").unwrap();
        assert_eq!(
            virtual_screen.rect,
            Rect {
                x: -2560,
                y: 100,
                w: 2560,
                h: 1600
            }
        );
    }

    #[test]
    fn a_scale_is_applied_to_the_size_of_the_screen() {
        let layout = layout(vec![main_screen(), extra((1920, 0, 2560, 1600))]);
        let targets = layout.targets_for(&wanted((1920, 0), 2.0)).unwrap();
        let virtual_screen = targets.iter().find(|t| t.key == "virtual").unwrap();
        assert_eq!(virtual_screen.scale, 2.0);
        assert_eq!((virtual_screen.rect.w, virtual_screen.rect.h), (1280, 800));
    }

    #[test]
    fn a_scale_the_screen_cannot_be_set_to_is_left_as_it_is() {
        let layout = layout(vec![main_screen(), extra((1920, 0, 2560, 1600))]);
        let targets = layout.targets_for(&wanted((1920, 0), 1.7)).unwrap();
        let virtual_screen = targets.iter().find(|t| t.key == "virtual").unwrap();
        assert_eq!(virtual_screen.scale, 1.0);
    }

    #[test]
    fn an_arrangement_for_other_screens_gives_no_targets() {
        let other_main = layout(vec![
            screen("LG", "Z9", MAIN, 1.0, true),
            extra((1920, 0, 2560, 1600)),
        ]);
        assert!(other_main.targets_for(&wanted((1920, 0), 1.0)).is_none());

        let one_more = layout(vec![
            main_screen(),
            screen("LG", "B2", (0, 1080, 1280, 800), 1.0, false),
            extra((1920, 0, 2560, 1600)),
        ]);
        assert!(one_more.targets_for(&wanted((1920, 0), 1.0)).is_none());
    }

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
