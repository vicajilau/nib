use super::KeyAction;

/// What the typing side is told: a key, or that the connection the keys came over has ended and
/// whatever is still held must be let go, or it would stay pressed for good.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyEvent {
    /// One key, and what happened to it.
    Key { keysym: u32, action: KeyAction },
    /// The connection ended: let go of every key still held.
    ReleaseAll,
}
