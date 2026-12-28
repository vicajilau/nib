use super::KeyAction;
use super::{is_typeable, BINARY_MAGIC_HEADER, PACKET_LEN};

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
    /// A mouse or trackpad moved, by this many pixels of its own screen.
    PointerBy { dx: f32, dy: f32 },
    /// A mouse button changed: `button` is 1 for the left, 2 for the middle and 3 for the right.
    PointerButton { button: u8, down: bool },
    /// A wheel or two fingers scrolled, by this many pixels.
    Scroll { dx: f32, dy: f32 },
    /// A key of the device's keyboard. It is the X11 keysym of the character or key, so any
    /// text can be typed whatever the computer's layout is.
    Key { keysym: u32, action: KeyAction },
    /// Whether the device's screen is in view. Not an input: it goes to whoever decides whether
    /// the video is worth encoding, and never to the computer's input.
    Visibility { visible: bool },
}

/// The most a pointer or a scroll moves in one packet. What a person does is far below it.
const MAX_STEP: f32 = 5000.0;

impl InputEvent {
    /// Parses a 20-byte binary packet starting with magic header `0x53`.
    ///
    /// ### Packet Layout (20 Bytes Little-Endian)
    /// - `[0]`: Magic Header Byte (`0x53` = 'S')
    /// - `[1]`: Event type code (`u8`)
    /// - `[2..4]`: Finger slot ID or flags (`u16` LE)
    /// - `[4..8]`: Parameter 1 (`f32` LE - `norm_x`; for a key, the keysym as a `u32` LE)
    ///
    /// Event types `0x07`, `0x08` and `0x09` are a mouse moving (parameters: the change in x and
    /// y), a mouse button (the slot is the button, parameter 1 is 1 when it is down) and a
    /// scroll (the change in x and y).
    ///
    /// Event types `0x10`, `0x11` and `0x12` are a key typed, pressed and released.
    /// - `[8..12]`: Parameter 2 (`f32` LE - `norm_y`)
    /// - `[12..20]`: Stylus pressure and tilt, which nothing on the host can forward yet
    pub fn parse(bytes: &[u8; PACKET_LEN]) -> Option<Self> {
        if bytes[0] != BINARY_MAGIC_HEADER {
            return None;
        }

        let event_type = bytes[1];
        let slot = u16::from_le_bytes([bytes[2], bytes[3]]) as i32;
        let param1 = f32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        let param2 = f32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
        match event_type {
            0x01 => Some(InputEvent::TouchDown {
                x: param1,
                y: param2,
                id: slot,
            }),
            0x02 => Some(InputEvent::TouchMove {
                x: param1,
                y: param2,
                id: slot,
            }),
            0x03 => Some(InputEvent::TouchUp { id: slot }),
            0x04 => Some(InputEvent::StylusDown {
                x: param1,
                y: param2,
            }),
            0x05 => Some(InputEvent::StylusMove {
                x: param1,
                y: param2,
            }),
            0x06 => Some(InputEvent::StylusUp {
                x: param1,
                y: param2,
            }),
            0x07 if param1.is_finite() && param2.is_finite() => Some(InputEvent::PointerBy {
                dx: param1.clamp(-MAX_STEP, MAX_STEP),
                dy: param2.clamp(-MAX_STEP, MAX_STEP),
            }),
            0x08 if (1..=3).contains(&slot) => Some(InputEvent::PointerButton {
                button: slot as u8,
                down: bytes[4] != 0,
            }),
            0x09 if param1.is_finite() && param2.is_finite() => Some(InputEvent::Scroll {
                dx: param1.clamp(-MAX_STEP, MAX_STEP),
                dy: param2.clamp(-MAX_STEP, MAX_STEP),
            }),
            // The keysym is a whole number, so it is not read as the float the others are.
            0x10..=0x12 => {
                let keysym = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
                let action = match event_type {
                    0x10 => KeyAction::Typed,
                    0x11 => KeyAction::Down,
                    _ => KeyAction::Up,
                };
                is_typeable(keysym).then_some(InputEvent::Key { keysym, action })
            }
            0x20 => Some(InputEvent::Visibility { visible: slot != 0 }),
            _ => None,
        }
    }
}
