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
    /// The pointer moved by this many pixels, whatever it pointed at before: a mouse's motion.
    Moved { dx: f32, dy: f32 },
    /// A mouse button went down or up: 1 is the left, 2 the middle and 3 the right.
    Button { button: u8, down: bool },
    /// A wheel or two fingers scrolled, by this many pixels.
    Scrolled { dx: f32, dy: f32 },
    /// A key went down or up, as the keysym of what it types.
    Key { keysym: u32, down: bool },
    /// A character that was typed, whatever keys it took: an accent, a compose sequence, a
    /// symbol that needs AltGr. It is pressed and released over there in one go.
    Typed { keysym: u32 },
}

impl Input {
    /// The packet that says it, or nothing if it is something the protocol cannot carry.
    pub fn packet(self) -> Option<[u8; PACKET_LEN]> {
        match self {
            Input::Move { x, y } => Some(pointer(0x05, x, y)),
            Input::Press { x, y } => Some(pointer(0x04, x, y)),
            Input::Release { x, y } => Some(pointer(0x06, x, y)),
            Input::Moved { dx, dy } => Some(by(0x07, dx, dy)),
            Input::Scrolled { dx, dy } => Some(by(0x09, dx, dy)),
            Input::Button { button, down } => {
                let mut bytes = [0u8; PACKET_LEN];
                bytes[0] = MAGIC;
                bytes[1] = 0x08;
                bytes[2] = button;
                bytes[4] = u8::from(down);
                Some(bytes)
            }
            Input::Typed { keysym } => {
                let keysym = carried(keysym)?;
                let mut bytes = [0u8; PACKET_LEN];
                bytes[0] = MAGIC;
                bytes[1] = 0x10;
                bytes[4..8].copy_from_slice(&keysym.to_le_bytes());
                Some(bytes)
            }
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

/// The keysym of a character: the character itself for Latin-1, which the legacy keysyms number as
/// the characters are, and the Unicode range for the rest.
pub fn keysym_of(c: char) -> u32 {
    match u32::from(c) {
        cp @ (0x20..=0x7e | 0xa0..=0xff) => cp,
        cp => 0x0100_0000 | cp,
    }
}

/// The keys that are down, by the key of the keyboard and not by what it types now. A key can be
/// let go of with a different character from the one it was pressed with: Shift lifted before the
/// letter, say, and the letter then goes up as a lower case one. Letting go of what was pressed
/// is what keeps nothing held over there.
#[derive(Debug, Default)]
pub struct Held(std::collections::HashMap<u32, u32>);

impl Held {
    /// A key went down. A key repeating is pressed again.
    pub fn press(&mut self, keycode: u32, keysym: u32) -> Input {
        self.0.insert(keycode, keysym);
        Input::Key { keysym, down: true }
    }

    /// A key went up: what to send, if it was pressed here.
    pub fn release(&mut self, keycode: u32) -> Option<Input> {
        self.0.remove(&keycode).map(|keysym| Input::Key {
            keysym,
            down: false,
        })
    }
}

fn by(kind: u8, dx: f32, dy: f32) -> [u8; PACKET_LEN] {
    let mut bytes = [0u8; PACKET_LEN];
    bytes[0] = MAGIC;
    bytes[1] = kind;
    bytes[4..8].copy_from_slice(&dx.to_le_bytes());
    bytes[8..12].copy_from_slice(&dy.to_le_bytes());
    bytes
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
    fn the_viewer_writes_the_shared_mouse_vectors() {
        use nib_core::test_vectors::{of, unhex};
        for v in of("mouse") {
            let input = match v[0] {
                "move" => Input::Moved {
                    dx: v[2].parse().unwrap(),
                    dy: v[3].parse().unwrap(),
                },
                "button_down" | "button_up" => Input::Button {
                    button: v[1].parse().unwrap(),
                    down: v[0] == "button_down",
                },
                "scroll" => Input::Scrolled {
                    dx: v[2].parse().unwrap(),
                    dy: v[3].parse().unwrap(),
                },
                other => panic!("unknown mouse vector {other}"),
            };
            assert_eq!(input.packet().unwrap().to_vec(), unhex(v[4]), "{}", v[0]);
        }
    }

    #[test]
    fn a_mouse_moves_by_amounts_and_presses_buttons() {
        let parse = |input: Input| InputEvent::parse(&input.packet().unwrap());
        assert_eq!(
            parse(Input::Moved { dx: -3.5, dy: 12.0 }),
            Some(InputEvent::PointerBy { dx: -3.5, dy: 12.0 })
        );
        assert_eq!(
            parse(Input::Button {
                button: 3,
                down: true
            }),
            Some(InputEvent::PointerButton {
                button: 3,
                down: true
            })
        );
        assert_eq!(
            parse(Input::Button {
                button: 2,
                down: false
            }),
            Some(InputEvent::PointerButton {
                button: 2,
                down: false
            })
        );
        assert_eq!(
            parse(Input::Scrolled { dx: 0.0, dy: -30.0 }),
            Some(InputEvent::Scroll { dx: 0.0, dy: -30.0 })
        );
        // A button that is not one of the three is not carried, and neither is nonsense.
        let mut odd = Input::Button {
            button: 1,
            down: true,
        }
        .packet()
        .unwrap();
        odd[2] = 9;
        assert_eq!(InputEvent::parse(&odd), None);
        let mut nan = Input::Moved { dx: 0.0, dy: 0.0 }.packet().unwrap();
        nan[4..8].copy_from_slice(&f32::NAN.to_le_bytes());
        assert_eq!(InputEvent::parse(&nan), None);
    }

    #[test]
    fn a_character_typed_is_a_typed_key_and_not_a_pressed_one() {
        let packet = Input::Typed {
            keysym: keysym_of('á'),
        }
        .packet()
        .unwrap();
        assert_eq!(
            InputEvent::parse(&packet),
            Some(InputEvent::Key {
                keysym: 0xe1,
                action: KeyAction::Typed
            })
        );
        // Beyond Latin-1 it is a Unicode keysym, and the euro sign is one.
        assert_eq!(keysym_of('€'), 0x0100_20ac);
        let euro = Input::Typed {
            keysym: keysym_of('€'),
        }
        .packet()
        .unwrap();
        assert!(matches!(
            InputEvent::parse(&euro),
            Some(InputEvent::Key {
                keysym: 0x0100_20ac,
                action: KeyAction::Typed
            })
        ));
        // A control character is not something that is typed.
        assert_eq!(
            InputEvent::parse(
                &Input::Typed {
                    keysym: keysym_of('\n')
                }
                .packet()
                .unwrap()
            ),
            None
        );
    }

    #[test]
    fn a_key_is_let_go_of_as_what_was_pressed() {
        let mut held = Held::default();
        // Shift down, then A (the key 38 types an upper case A), then Shift up before the letter.
        assert_eq!(
            held.press(50, 0xffe1),
            Input::Key {
                keysym: 0xffe1,
                down: true
            }
        );
        assert_eq!(
            held.press(38, 0x41),
            Input::Key {
                keysym: 0x41,
                down: true
            }
        );
        assert_eq!(
            held.release(50),
            Some(Input::Key {
                keysym: 0xffe1,
                down: false
            })
        );
        // The letter comes up as a lower case a, but it is the A that goes.
        assert_eq!(
            held.release(38),
            Some(Input::Key {
                keysym: 0x41,
                down: false
            })
        );
        // A key that was never pressed here has nothing to let go of.
        assert_eq!(held.release(38), None);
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
