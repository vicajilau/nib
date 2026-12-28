//! Sharing the clipboard between the computer and the device, in both directions.
//!
//! It is off unless the user turns it on, and then only while the stream lasts. What is shared
//! is a short list of kinds of content, each up to a limit: plain text, formatted text (HTML)
//! and PNG images. Anything else on the clipboard is left where it is. The computer's side goes
//! through the portal's clipboard, which works whichever window has the focus and is asked for
//! together with the screen-sharing session, so the system's own dialog says so. The device's
//! side talks to a local port the link carries, like the microphone does.
//!
//! On that port each message is one copy: a 4-byte big-endian length of the rest, a count of
//! items, and for each item the length of its type and the type, then the 4-byte length of its
//! data and the data. The computer greets a connection that passed the token check with a
//! single byte, [`SYNCING`], and the app only starts watching its clipboard once it has seen it.

mod bridge;
use nib_core::clipboard as protocol;
mod server;

pub use bridge::{request_for, Bridge, PasteNotice};
pub use protocol::Clip;
pub use server::ClipboardServer;
