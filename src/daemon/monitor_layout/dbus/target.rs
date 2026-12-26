use crate::daemon::monitor_layout::geometry::Rect;

/// Where and at what scale a screen is to be put.
pub struct Target {
    pub key: String,
    pub rect: Rect,
    pub(crate) scale: f64,
}
