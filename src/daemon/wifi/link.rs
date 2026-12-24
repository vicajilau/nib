//! A TLS connection that one thread can read while another writes.
//!
//! rustls keeps the whole connection in one object, so the two directions share it behind a lock
//! that is only ever held for the time it takes to encrypt or decrypt a piece: the thread that
//! waits for bytes from the network waits on the raw socket, outside the lock.

use crate::daemon::sync::lock;
use rustls::{ClientConnection, ProtocolVersion};
use std::io::{self, Cursor, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// How often a waiting reader looks at the stop flag.
const POLL: Duration = Duration::from_millis(200);

/// Everything the connection has decrypted and not yet handed over.
fn take_plaintext(conn: &mut ClientConnection, scratch: &mut [u8]) -> io::Result<Vec<u8>> {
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

/// What the TLS connection runs over: a TCP connection to a device on the network, or the tunnel
/// `usbmuxd` opens to a port of a device on a cable. Both are plain byte streams.
pub enum Wire {
    Tcp(TcpStream),
    Tunnel(UnixStream),
}

impl Wire {
    /// Connects to a device on the network.
    pub fn tcp(addr: SocketAddr) -> io::Result<Self> {
        let tcp = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT)?;
        tcp.set_nodelay(true)?;
        Ok(Wire::Tcp(tcp))
    }

    fn try_clone(&self) -> io::Result<Self> {
        Ok(match self {
            Wire::Tcp(s) => Wire::Tcp(s.try_clone()?),
            Wire::Tunnel(s) => Wire::Tunnel(s.try_clone()?),
        })
    }

    fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        match self {
            Wire::Tcp(s) => s.set_read_timeout(timeout),
            Wire::Tunnel(s) => s.set_read_timeout(timeout),
        }
    }

    fn set_write_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        match self {
            Wire::Tcp(s) => s.set_write_timeout(timeout),
            Wire::Tunnel(s) => s.set_write_timeout(timeout),
        }
    }

    fn shutdown(&self) -> io::Result<()> {
        match self {
            Wire::Tcp(s) => s.shutdown(Shutdown::Both),
            Wire::Tunnel(s) => s.shutdown(Shutdown::Both),
        }
    }
}

impl Read for Wire {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Wire::Tcp(s) => s.read(buf),
            Wire::Tunnel(s) => s.read(buf),
        }
    }
}

impl Write for Wire {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Wire::Tcp(s) => s.write(buf),
            Wire::Tunnel(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Wire::Tcp(s) => s.flush(),
            Wire::Tunnel(s) => s.flush(),
        }
    }
}

struct Inner {
    conn: ClientConnection,
    tcp: Wire,
}

pub struct TlsLink {
    inner: Mutex<Inner>,
    /// Second handle to the socket, for waiting on bytes without holding the lock.
    incoming: Mutex<Wire>,
}

impl TlsLink {
    /// Connects and completes the handshake, which authenticates both ends (see `tls`). Nothing
    /// is sent on the connection before that succeeds.
    pub fn connect(addr: SocketAddr, conn: ClientConnection) -> io::Result<Self> {
        Self::connect_over(Wire::tcp(addr)?, conn)
    }

    /// The same over a connection that is already open, such as a tunnel through a cable.
    pub fn connect_over(mut tcp: Wire, mut conn: ClientConnection) -> io::Result<Self> {
        tcp.set_read_timeout(Some(HANDSHAKE_TIMEOUT))?;
        tcp.set_write_timeout(Some(HANDSHAKE_TIMEOUT))?;
        while conn.is_handshaking() {
            conn.complete_io(&mut tcp)?;
        }
        if conn.protocol_version() != Some(ProtocolVersion::TLSv1_3) {
            return Err(io::Error::other("the device did not negotiate TLS 1.3"));
        }
        tcp.set_read_timeout(None)?;
        tcp.set_write_timeout(None)?;
        // The two handles share the socket, and so its timeouts: this one goes last so that the
        // reader keeps looking at the stop flag.
        let incoming = tcp.try_clone()?;
        incoming.set_read_timeout(Some(POLL))?;
        Ok(TlsLink {
            inner: Mutex::new(Inner { conn, tcp }),
            incoming: Mutex::new(incoming),
        })
    }

    /// Runs `f` with the connection as a plain blocking stream, for the one-off exchanges (the
    /// purpose byte, pairing) that happen before the multiplexer takes over.
    pub fn with_stream<T>(
        &self,
        timeout: Duration,
        f: impl FnOnce(&mut rustls::Stream<'_, ClientConnection, Wire>) -> T,
    ) -> T {
        let mut inner = lock(&self.inner);
        let Inner { conn, tcp } = &mut *inner;
        let _ = tcp.set_read_timeout(Some(timeout));
        let mut stream = rustls::Stream::new(conn, tcp);
        let result = f(&mut stream);
        let _ = tcp.set_read_timeout(None);
        result
    }

    pub fn write_all(&self, data: &[u8]) -> io::Result<()> {
        let mut inner = lock(&self.inner);
        let Inner { conn, tcp } = &mut *inner;
        conn.writer().write_all(data)?;
        while conn.wants_write() {
            conn.write_tls(tcp)?;
        }
        Ok(())
    }

    /// Hands every decrypted piece to `on_data` until `stop` is set or the device goes away.
    pub fn read_loop(&self, stop: &AtomicBool, on_data: &mut dyn FnMut(&[u8])) -> io::Result<()> {
        let mut incoming = lock(&self.incoming);
        let mut cipher = vec![0u8; 32 * 1024];
        let mut plain = vec![0u8; 32 * 1024];
        // Whatever the exchange before the stream already decrypted, which can include the
        // first frames if the device sent them right behind its answer. The socket has nothing
        // more to say about those bytes, so waiting on it would leave them stuck.
        let buffered = take_plaintext(&mut lock(&self.inner).conn, &mut plain)?;
        if !buffered.is_empty() {
            on_data(&buffered);
        }
        while !stop.load(Ordering::Relaxed) {
            let n = match incoming.read(&mut cipher) {
                Ok(0) => return Ok(()),
                Ok(n) => n,
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    continue
                }
                Err(e) => return Err(e),
            };
            let mut received = Vec::new();
            {
                let mut inner = lock(&self.inner);
                let Inner { conn, tcp } = &mut *inner;
                let mut input = Cursor::new(&cipher[..n]);
                while (input.position() as usize) < n {
                    conn.read_tls(&mut input)?;
                    conn.process_new_packets().map_err(io::Error::other)?;
                    received.extend(take_plaintext(conn, &mut plain)?);
                }
                while conn.wants_write() {
                    conn.write_tls(tcp)?;
                }
            }
            if !received.is_empty() {
                on_data(&received);
            }
        }
        Ok(())
    }

    /// Tells the device the session is over and closes the socket.
    pub fn close(&self) {
        let mut inner = lock(&self.inner);
        let Inner { conn, tcp } = &mut *inner;
        conn.send_close_notify();
        while conn.wants_write() {
            if conn.write_tls(tcp).is_err() {
                break;
            }
        }
        let _ = tcp.shutdown();
    }
}

/// Keeps a link shared between the multiplexer's threads and its owner.
pub type SharedLink = Arc<TlsLink>;
