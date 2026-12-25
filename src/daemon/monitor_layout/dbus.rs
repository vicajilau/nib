//! The compositor's display configuration, over `org.gnome.Mutter.DisplayConfig`: what the
//! screens are, where each is, and putting them somewhere else.

// `zbus` has renamed its variant types and keeps the old names, marked as deprecated, for the
// version in use; the old ones are what its proxy takes and gives here.
#![allow(deprecated)]

use super::geometry::{offset_from, place, Rect};
use super::Arrangement;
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
    rect: Rect,
    scale: f64,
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
    /// The layout's own serial, which the compositor wants back with a new one so that a change
    /// made over a stale reading is refused.
    serial: u32,
    screens: Vec<Screen>,
}

impl Layout {
    /// The places of the screens as offsets from the main screen, by the screens' keys, with
    /// the main screen's key. Nothing when the layout can't be told apart: no main screen, a
    /// screen cast screen that is not exactly one, or two screens with the same key.
    pub fn arrangement(&self) -> Option<Arrangement> {
        let main = self.screens.iter().find(|s| s.primary)?;
        if self.screens.iter().filter(|s| s.is_virtual()).count() != 1 {
            return None;
        }
        let mut offsets = BTreeMap::new();
        for screen in &self.screens {
            let at = offset_from(&main.rect, &screen.rect);
            if offsets.insert(screen.key(), at).is_some() {
                return None;
            }
        }
        Some(Arrangement {
            main: main.key(),
            offsets,
        })
    }

    /// The rectangles the screens would have in `arrangement`, or nothing if it doesn't fit
    /// these screens.
    pub fn rects_for(&self, arrangement: &Arrangement) -> Option<Vec<(String, Rect)>> {
        let main = self.screens.iter().find(|s| s.primary)?;
        if arrangement.main != main.key() || arrangement.offsets.len() != self.screens.len() {
            return None;
        }
        arrangement
            .offsets
            .iter()
            .map(|(key, offset)| {
                let screen = self.screens.iter().find(|s| s.key() == *key)?;
                let size = (screen.rect.w, screen.rect.h);
                Some((key.clone(), place(&main.rect, *offset, size)))
            })
            .collect()
    }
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
            serial,
            screens: logicals
                .iter()
                .map(|l| screen_of(l, &monitors, logical_mode))
                .collect(),
        })
    }

    /// Puts every screen at its rectangle in `places` (by key) and changes nothing else.
    pub async fn arrange(
        &self,
        layout: &Layout,
        places: &[(String, Rect)],
    ) -> Result<(), ashpd::zbus::Error> {
        let logicals: Vec<ConfigLogical> = layout
            .screens
            .iter()
            .map(|s| {
                let at = places
                    .iter()
                    .find(|(key, _)| *key == s.key())
                    .map_or(s.rect, |(_, rect)| *rect);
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
                (at.x, at.y, s.scale, s.transform, s.primary, monitors)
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
    let mut size = (0, 0);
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
            size = size.max((mode.1, mode.2));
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
        size = (size.1, size.0);
    }
    let divisor = if layout_mode == 1 { *scale } else { 1.0 };
    Screen {
        rect: Rect {
            x: *x,
            y: *y,
            w: (size.0 as f64 / divisor).round() as i32,
            h: (size.1 as f64 / divisor).round() as i32,
        },
        scale: *scale,
        transform: *transform,
        primary: *primary,
        monitors: shown,
    }
}
