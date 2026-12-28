//! What the user does in the window that shows the other computer's screen, as the packets that
//! computer reads from its input channel.
//!
//! The mouse is a stylus that hovers: it moves the pointer, and pressing the left button is
//! touching the screen with it. The keys are sent as the X11 keysyms the protocol carries.

/// The length of a packet.
pub const PACKET_LEN: usize = 20;
const MAGIC: u8 = 0x53;

/// The port the computer reads input from.
pub const INPUT_PORT: u16 = 6001;

/// Something the user did, with positions as fractions (0.0 to 1.0) of the shown screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Input {
    /// The pointer moved, with the button held or not.
    Move { x: f32, y: f32 },
    /// The left button went down.
    Press { x: f32, y: f32 },
    /// The left button went up.
    Release { x: f32, y: f32 },
    /// A key went down or up, as the keysym of what it types.
    Key { keysym: u32, down: bool },
}

impl Input {
    /// The packet that says it, or nothing if it is something the protocol cannot carry.
    pub fn packet(self) -> Option<[u8; PACKET_LEN]> {
        match self {
            Input::Move { x, y } => Some(pointer(0x05, x, y)),
            Input::Press { x, y } => Some(pointer(0x04, x, y)),
            Input::Release { x, y } => Some(pointer(0x06, x, y)),
            Input::Key { keysym, down } => {
                let keysym = carried(keysym)?;
                let mut bytes = [0u8; PACKET_LEN];
                bytes[0] = MAGIC;
                bytes[1] = if down { 0x11 } else { 0x12 };
                bytes[4..8].copy_from_slice(&keysym.to_le_bytes());
                Some(bytes)
            }
        }
    }
}

fn pointer(kind: u8, x: f32, y: f32) -> [u8; PACKET_LEN] {
    let mut bytes = [0u8; PACKET_LEN];
    bytes[0] = MAGIC;
    bytes[1] = kind;
    bytes[4..8].copy_from_slice(&x.clamp(0.0, 1.0).to_le_bytes());
    bytes[8..12].copy_from_slice(&y.clamp(0.0, 1.0).to_le_bytes());
    bytes
}

/// The keysym the protocol carries for a key: the right-hand modifiers are the left-hand ones, and
/// the keypad is what it types.
fn carried(keysym: u32) -> Option<u32> {
    Some(match keysym {
        // Shift, Control, Alt and Super on the right.
        0xffe2 => 0xffe1,
        0xffe4 => 0xffe3,
        0xffea => 0xffe9,
        0xffec => 0xffeb,
        // Enter on the keypad.
        0xff8d => 0xff0d,
        // The keypad's digits and signs.
        0xffb0..=0xffb9 => keysym - 0xffb0 + 0x30,
        0xffaa => 0x2a,
        0xffab => 0x2b,
        0xffad => 0x2d,
        0xffae => 0x2e,
        0xffaf => 0x2f,
        _ => keysym,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::input_injector::{InputEvent, KeyAction};

    #[test]
    fn the_pointer_is_a_stylus_that_hovers_and_touches() {
        let parse = |input: Input| InputEvent::parse(&input.packet().unwrap());
        assert_eq!(
            parse(Input::Move { x: 0.25, y: 0.5 }),
            Some(InputEvent::StylusMove { x: 0.25, y: 0.5 })
        );
        assert_eq!(
            parse(Input::Press { x: 0.1, y: 0.2 }),
            Some(InputEvent::StylusDown { x: 0.1, y: 0.2 })
        );
        assert_eq!(
            parse(Input::Release { x: 0.1, y: 0.2 }),
            Some(InputEvent::StylusUp { x: 0.1, y: 0.2 })
        );
    }

    #[test]
    fn a_position_outside_the_screen_is_kept_inside() {
        let packet = Input::Move { x: -3.0, y: 7.0 }.packet().unwrap();
        assert_eq!(
            InputEvent::parse(&packet),
            Some(InputEvent::StylusMove { x: 0.0, y: 1.0 })
        );
    }

    #[test]
    fn keys_go_as_their_keysym_and_those_the_computer_cannot_type_are_not_sent() {
        let key = |keysym, down| InputEvent::parse(&Input::Key { keysym, down }.packet().unwrap());
        assert_eq!(
            key(0x61, true),
            Some(InputEvent::Key {
                keysym: 0x61,
                action: KeyAction::Down
            })
        );
        assert_eq!(
            key(0xff0d, false),
            Some(InputEvent::Key {
                keysym: 0xff0d,
                action: KeyAction::Up
            })
        );
        // Right Shift is Shift, and the keypad's 5 is a 5.
        assert_eq!(
            key(0xffe2, true),
            Some(InputEvent::Key {
                keysym: 0xffe1,
                action: KeyAction::Down
            })
        );
        assert_eq!(
            key(0xffb5, true),
            Some(InputEvent::Key {
                keysym: 0x35,
                action: KeyAction::Down
            })
        );
        // A key the computer does not type is dropped by it, not by this.
        assert_eq!(key(0xff7f, true), None);
    }
}
