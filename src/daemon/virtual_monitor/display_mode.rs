/// Selects how the streamed display is exposed on the GNOME desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayMode {
    /// Creates a new independent Virtual Display in GNOME (Extended Desktop).
    Extend,
    /// Captures an existing physical monitor (Screen Mirroring).
    Mirror,
}
