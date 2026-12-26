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
}
