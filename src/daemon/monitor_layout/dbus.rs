//! The compositor's display configuration, over `org.gnome.Mutter.DisplayConfig`: what the
//! screens are, where each is, and putting them somewhere else.

// `zbus` has renamed its variant types and keeps the old names, marked as deprecated, for the
// version in use; the old ones are what its proxy takes and gives here.
#![allow(deprecated)]

use super::geometry::{offset_from, place, Rect};
use super::{Arrangement, Placement};
use ashpd::zbus::zvariant::{OwnedValue, Value};
use ashpd::zbus::{Connection, Proxy};
use std::collections::{BTreeMap, HashMap};

const DEST: &str = "org.gnome.Mutter.DisplayConfig";
const PATH: &str = "/org/gnome/Mutter/DisplayConfig";
/// The vendor Mutter gives the screens it makes for screen casts.
const VIRTUAL_VENDOR: &str = "MetaVendor";
/// Changes the layout for as long as the session lasts, without writing `monitors.xml`.
const TEMPORARY: u32 = 1;

type MonitorId = (String, String, String, String);
type Props = HashMap<String, OwnedValue>;
type Mode = (String, i32, i32, f64, f64, Vec<f64>, Props);
type RawMonitor = (MonitorId, Vec<Mode>, Props);
type RawLogical = (i32, i32, f64, u32, bool, Vec<MonitorId>, Props);
type RawState = (u32, Vec<RawMonitor>, Vec<RawLogical>, Props);
type ConfigMonitor<'a> = (String, String, HashMap<String, Value<'a>>);
type ConfigLogical<'a> = (i32, i32, f64, u32, bool, Vec<ConfigMonitor<'a>>);

/// One screen as the desktop lays it out.
struct Screen {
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

/// The desktop's layout at one moment.
pub struct Layout {
    /// How the layout counts its size: by the scale (1), or in the monitors' pixels (0).
    layout_mode: u32,
    /// The layout's own serial, which the compositor wants back with a new one so that a change
    /// made over a stale reading is refused.
    serial: u32,
    screens: Vec<Screen>,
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

/// Where and at what scale a screen is to be put.
pub struct Target {
    pub key: String,
    pub rect: Rect,
    scale: f64,
}

/// A connection to the display configuration.
pub struct DisplayConfig<'a> {
    proxy: Proxy<'a>,
}

impl DisplayConfig<'_> {
    /// Connects to the compositor's display configuration on the session bus.
    pub async fn connect() -> Result<DisplayConfig<'static>, ashpd::zbus::Error> {
        let connection = Connection::session().await?;
        let proxy = Proxy::new(&connection, DEST, PATH, DEST).await?;
        Ok(DisplayConfig { proxy })
    }

    /// The stream of notices that the screens changed.
    pub async fn changes(
        &self,
    ) -> Result<ashpd::zbus::proxy::SignalStream<'_>, ashpd::zbus::Error> {
        self.proxy.receive_signal("MonitorsChanged").await
    }

    /// Reads the layout as it is now.
    pub async fn layout(&self) -> Result<Layout, ashpd::zbus::Error> {
        let (serial, monitors, logicals, props): RawState =
            self.proxy.call("GetCurrentState", &()).await?;
        let logical_mode = props
            .get("layout-mode")
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(1);
        Ok(Layout {
            layout_mode: logical_mode,
            serial,
            screens: logicals
                .iter()
                .map(|l| screen_of(l, &monitors, logical_mode))
                .collect(),
        })
    }

    /// Puts every screen as its target says, in place and in scale, and changes nothing else.
    pub async fn arrange(
        &self,
        layout: &Layout,
        targets: &[Target],
    ) -> Result<(), ashpd::zbus::Error> {
        let logicals: Vec<ConfigLogical> = layout
            .screens
            .iter()
            .map(|s| {
                let key = s.key();
                let (at, scale) = targets
                    .iter()
                    .find(|t| t.key == key)
                    .map_or((s.rect, s.scale), |t| (t.rect, t.scale));
                let monitors = s
                    .monitors
                    .iter()
                    .map(|(id, mode, kept)| {
                        let props = kept
                            .iter()
                            .map(|(k, v)| (k.clone(), Value::U32(*v)))
                            .collect();
                        (id.0.clone(), mode.clone(), props)
                    })
                    .collect();
                (at.x, at.y, scale, s.transform, s.primary, monitors)
            })
            .collect();
        let none: HashMap<String, Value> = HashMap::new();
        self.proxy
            .call::<_, _, ()>(
                "ApplyMonitorsConfig",
                &(layout.serial, TEMPORARY, logicals, none),
            )
            .await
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
