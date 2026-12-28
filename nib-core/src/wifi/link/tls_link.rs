use super::take_plaintext;
use super::Wire;
use super::HANDSHAKE_TIMEOUT;
use super::POLL;
use crate::sync::lock;
use crate::wifi::identity::Fingerprint;
use rustls::{ClientConnection, ConnectionCommon, ProtocolVersion, SideData};
use std::io::{self, Cursor, Read, Write};
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

struct Inner<C> {
    conn: C,
    tcp: Wire,
}

pub struct TlsLink<C = ClientConnection> {
    inner: Mutex<Inner<C>>,
    /// Second handle to the socket, for waiting on bytes without holding the lock.
    incoming: Mutex<Wire>,
}

impl<C, D: SideData> TlsLink<C>
where
    C: DerefMut + Deref<Target = ConnectionCommon<D>>,
{
    /// Completes the handshake over a connection that is already open, which authenticates both
    /// ends (see `tls`). Nothing is sent on the connection before that succeeds.
    pub fn over(mut tcp: Wire, mut conn: C) -> io::Result<Self> {
        tcp.set_read_timeout(Some(HANDSHAKE_TIMEOUT))?;
        tcp.set_write_timeout(Some(HANDSHAKE_TIMEOUT))?;
        while conn.is_handshaking() {
            conn.complete_io(&mut tcp)?;
        }
        if conn.protocol_version() != Some(ProtocolVersion::TLSv1_3) {
            return Err(io::Error::other("TLS 1.3 was not negotiated"));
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
        f: impl FnOnce(&mut rustls::Stream<'_, C, Wire>) -> T,
    ) -> T {
        let mut inner = lock(&self.inner);
        let Inner { conn, tcp } = &mut *inner;
        let _ = tcp.set_read_timeout(Some(timeout));
        let mut stream = rustls::Stream::new(conn, tcp);
        let result = f(&mut stream);
        // The reader shares this socket and looks at its stop flag each time a read times out, so
        // it goes back to the interval it waits by and not to waiting for ever.
        let _ = tcp.set_read_timeout(Some(POLL));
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

impl TlsLink<ClientConnection> {
    /// Completes the handshake as the one that connected. See [`over`](Self::over).
    pub fn connect_over(tcp: Wire, conn: ClientConnection) -> io::Result<Self> {
        Self::over(tcp, conn)
    }
}

impl<C, D: SideData> TlsLink<C>
where
    C: DerefMut + Deref<Target = ConnectionCommon<D>>,
{
    /// The fingerprint of the certificate the other end presented, once the handshake is done.
    pub fn peer_fingerprint(&self) -> Option<Fingerprint> {
        let inner = lock(&self.inner);
        let chain = inner.conn.peer_certificates()?;
        chain.first().map(Fingerprint::of)
    }
}
