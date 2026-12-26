/// Where a screen is relative to the main one, and its scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// The screen's corner from the main screen's corner.
    pub x: i32,
    pub y: i32,
    pub scale: f64,
}
