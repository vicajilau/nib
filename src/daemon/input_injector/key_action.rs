/// What happened to a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAction {
    /// Pressed and released again.
    Typed,
    /// Pressed, and held until it is released: a modifier waiting for the key it goes with.
    Down,
    /// Released, after a `Down`.
    Up,
}
