use crate::camera_protocol::Cameras;

/// What the app reports about its device when the pipe opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceHello {
    pub name: String,
    pub is_tablet: bool,
    pub width: u32,
    pub height: u32,
    /// The start of the device's Wi-Fi fingerprint, the same `id` it announces on the network,
    /// so the computer can tell that a cable and a Wi-Fi entry are one device. Only for grouping
    /// entries: it is never what makes a device trusted. Absent from older apps.
    pub id: Option<String>,
    /// The cameras the device has and what each can deliver, from its `camera.front` and
    /// `camera.back` entries. Empty for an app that does not say, which cannot be a camera.
    pub cameras: Cameras,
}

impl DeviceHello {
    /// Reads the greeting (`key=value` lines), or `None` if what the device needs to say is missing.
    pub fn parse(payload: &[u8]) -> Option<Self> {
        let text = String::from_utf8_lossy(payload);
        let value = |key: &str| {
            text.lines()
                .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
                .map(str::trim)
        };
        let (width, height) = (
            value("width")?.parse().ok()?,
            value("height")?.parse().ok()?,
        );
        Some(Self {
            name: value("name").unwrap_or_default().to_string(),
            is_tablet: value("tablet") == Some("1"),
            width,
            height,
            id: value("id")
                .filter(|id| id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()))
                .map(str::to_ascii_lowercase),
            cameras: Cameras::from_hello(|key| value(key).map(str::to_string)),
        })
    }
}
