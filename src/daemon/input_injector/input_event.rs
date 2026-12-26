use super::KeyAction;

/// Input events sent by the client. Coordinates are normalized to 0.0..1.0 of its screen.
#[derive(Debug, Clone, PartialEq)]
pub enum InputEvent {
    /// A finger touched the screen. `id` is its slot while it stays down.
    TouchDown { x: f32, y: f32, id: i32 },
    /// A finger moved.
    TouchMove { x: f32, y: f32, id: i32 },
    /// A finger lifted.
    TouchUp { id: i32 },
    /// The stylus made contact.
    StylusDown { x: f32, y: f32 },
    /// The stylus moved, in contact or hovering.
    StylusMove { x: f32, y: f32 },
    /// The stylus lifted.
    StylusUp { x: f32, y: f32 },
    /// A key of the device's keyboard. It is the X11 keysym of the character or key, so any
    /// text can be typed whatever the computer's layout is.
    Key { keysym: u32, action: KeyAction },
    /// Whether the device's screen is in view. Not an input: it goes to whoever decides whether
    /// the video is worth encoding, and never to the computer's input.
    Visibility { visible: bool },
}
