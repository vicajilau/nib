use super::CONNECT_TIMEOUT;
use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::os::unix::net::UnixStream;
use std::time::Duration;

/// What the TLS connection runs over: a TCP connection to a device on the network, or the tunnel
/// `usbmuxd` opens to a port of a device on a cable. Both are plain byte streams.
pub enum Wire {
    /// A TCP connection to a device on the network.
    Tcp(TcpStream),
    /// The tunnel `usbmuxd` opened through a cable.
    Tunnel(UnixStream),
}

impl Wire {
    /// Connects to a device on the network.
    pub fn tcp(addr: SocketAddr) -> io::Result<Self> {
        let tcp = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT)?;
        tcp.set_nodelay(true)?;
        Ok(Wire::Tcp(tcp))
    }

    pub(crate) fn try_clone(&self) -> io::Result<Self> {
        Ok(match self {
            Wire::Tcp(s) => Wire::Tcp(s.try_clone()?),
            Wire::Tunnel(s) => Wire::Tunnel(s.try_clone()?),
        })
    }

    pub(crate) fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        match self {
            Wire::Tcp(s) => s.set_read_timeout(timeout),
            Wire::Tunnel(s) => s.set_read_timeout(timeout),
        }
    }

    pub(crate) fn set_write_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        match self {
            Wire::Tcp(s) => s.set_write_timeout(timeout),
            Wire::Tunnel(s) => s.set_write_timeout(timeout),
        }
    }

    pub(crate) fn shutdown(&self) -> io::Result<()> {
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
