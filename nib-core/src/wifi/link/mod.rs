//! A TLS connection that one thread can read while another writes.
//!
//! rustls keeps the whole connection in one object, so the two directions share it behind a lock
//! that is only ever held for the time it takes to encrypt or decrypt a piece: the thread that
//! waits for bytes from the network waits on the raw socket, outside the lock.

use rustls::{ConnectionCommon, SideData};
use std::io::{self, Read};
use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use std::time::Duration;

mod tls_link;
mod wire;
pub use tls_link::TlsLink;
pub use wire::Wire;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// How often a waiting reader looks at the stop flag.
const POLL: Duration = Duration::from_millis(200);

/// Everything the connection has decrypted and not yet handed over.
fn take_plaintext<C, D: SideData>(conn: &mut C, scratch: &mut [u8]) -> io::Result<Vec<u8>>
where
    C: DerefMut + Deref<Target = ConnectionCommon<D>>,
{
    let mut taken = Vec::new();
    loop {
        match conn.reader().read(scratch) {
            Ok(0) => break,
            Ok(n) => taken.extend_from_slice(&scratch[..n]),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
            Err(e) => return Err(e),
        }
    }
    Ok(taken)
}

/// Keeps a link shared between the multiplexer's threads and its owner.
pub type SharedLink = Arc<TlsLink>;
