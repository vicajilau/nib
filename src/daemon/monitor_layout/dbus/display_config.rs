use super::screen_of;
use super::ConfigLogical;
use super::RawState;
use super::DEST;
use super::PATH;
use super::TEMPORARY;
use super::{Layout, Target};
use ashpd::zbus::{Connection, Proxy, Variant};
use std::collections::HashMap;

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
                            .map(|(k, v)| (k.clone(), Variant::from(*v)))
                            .collect();
                        (id.0.clone(), mode.clone(), props)
                    })
                    .collect();
                (at.x, at.y, scale, s.transform, s.primary, monitors)
            })
            .collect();
        let none: HashMap<String, Variant> = HashMap::new();
        self.proxy
            .call::<_, _, ()>(
                "ApplyMonitorsConfig",
                &(layout.serial, TEMPORARY, logicals, none),
            )
            .await
    }
}
