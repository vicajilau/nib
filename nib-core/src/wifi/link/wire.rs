use super::CONNECT_TIMEOUT;
use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::os::unix::net::UnixStream;
use std::time::Duration;

/// How long a link may be silent before the computer asks the device whether it is there.
const KEEPALIVE_IDLE: Duration = Duration::from_secs(5);
/// How often it asks after that, and how many unanswered asks end the link: about eleven
/// seconds in all, as on the iPhone's side.
const KEEPALIVE_EVERY: Duration = Duration::from_secs(2);
const KEEPALIVE_TRIES: u32 = 3;
/// How long what was sent may go unanswered before the link is given up. The asks above only
/// run while the link is silent; while the video moves, this is what notices a device that is
/// gone, where the system would otherwise keep sending for minutes.
const UNANSWERED_FOR: Duration = Duration::from_secs(12);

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
        // A Wi-Fi that drops without a word leaves nothing to tell the computer, which would
        // otherwise take the link for alive until the system gave up on it, or until the device
        // was back and reset it. A device that comes back finds the stream waiting for a link.
        if let Err(e) = watch(&tcp) {
            tracing::debug!("The link could not be watched for a silent drop: {e}");
        }
        Ok(Wire::Tcp(tcp))
    }

    /// A connection that a computer made to this device.
    pub fn accepted(tcp: TcpStream) -> io::Result<Self> {
        tcp.set_nodelay(true)?;
        if let Err(e) = watch(&tcp) {
            tracing::debug!("The link could not be watched for a silent drop: {e}");
        }
        Ok(Wire::Tcp(tcp))
    }

    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(match self {
            Wire::Tcp(s) => Wire::Tcp(s.try_clone()?),
            Wire::Tunnel(s) => Wire::Tunnel(s.try_clone()?),
        })
    }

    pub fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        match self {
            Wire::Tcp(s) => s.set_read_timeout(timeout),
            Wire::Tunnel(s) => s.set_read_timeout(timeout),
        }
    }

    pub fn set_write_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        match self {
            Wire::Tcp(s) => s.set_write_timeout(timeout),
            Wire::Tunnel(s) => s.set_write_timeout(timeout),
        }
    }

    pub fn shutdown(&self) -> io::Result<()> {
        match self {
            Wire::Tcp(s) => s.shutdown(Shutdown::Both),
            Wire::Tunnel(s) => s.shutdown(Shutdown::Both),
        }
    }
}

/// Makes the system notice a connection whose other end is gone without having said so.
fn watch(tcp: &TcpStream) -> io::Result<()> {
    let socket = socket2::SockRef::from(tcp);
    socket.set_tcp_keepalive(
        &socket2::TcpKeepalive::new()
            .with_time(KEEPALIVE_IDLE)
            .with_interval(KEEPALIVE_EVERY)
            .with_retries(KEEPALIVE_TRIES),
    )?;
    socket.set_tcp_user_timeout(Some(UNANSWERED_FOR))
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn a_link_over_the_network_is_watched_for_a_silent_drop() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let Wire::Tcp(tcp) = Wire::tcp(listener.local_addr().unwrap()).unwrap() else {
            panic!("a connection over the network is a TCP one");
        };
        let socket = socket2::SockRef::from(&tcp);
        assert!(socket.keepalive().unwrap());
        assert_eq!(socket.tcp_keepalive_time().unwrap(), KEEPALIVE_IDLE);
        assert_eq!(socket.tcp_keepalive_interval().unwrap(), KEEPALIVE_EVERY);
        assert_eq!(socket.tcp_keepalive_retries().unwrap(), KEEPALIVE_TRIES);
        assert_eq!(socket.tcp_user_timeout().unwrap(), Some(UNANSWERED_FOR));
    }
}
