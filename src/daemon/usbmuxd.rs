//! A client of `usbmuxd`, the service that lets a computer open a TCP connection to a port of an
//! Apple device over its USB cable. It is what Xcode uses, and on Linux it is what the
//! `usbmuxd` package runs. Android has its own way over the cable (see `usb_transport`); this
//! is the iPhone and iPad one.
//!
//! The protocol's first version is binary and needs nothing to read it: a 16 byte header (the
//! length, the version, what the message is, and a tag the answer repeats) and a payload.
//! `Listen` is answered with a result and then one `Attached` message for each device already
//! plugged in. `Connect` is answered with a result, and when it is a success the socket is the
//! tunnel from then on.

use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

const SOCKET: &str = "/var/run/usbmuxd";

const VERSION: u32 = 0;
const RESULT: u32 = 1;
const CONNECT: u32 = 2;
const LISTEN: u32 = 3;
const ATTACHED: u32 = 4;
const DETACHED: u32 = 5;
const HEADER: usize = 16;
/// How long the devices that are already plugged in are waited for after `Listen` is answered.
const LISTING_WINDOW: Duration = Duration::from_millis(150);
const REPLY_TIMEOUT: Duration = Duration::from_secs(5);
/// `Connect` was answered with a result other than zero: the device has nothing on that port.
const REFUSED: u32 = 3;

/// A device on a cable, as `usbmuxd` knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    /// How `connect` names it, for as long as it stays plugged in.
    pub id: u32,
    pub serial: String,
}

fn message(kind: u32, tag: u32, payload: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(HEADER + payload.len());
    bytes.extend_from_slice(&((HEADER + payload.len()) as u32).to_le_bytes());
    bytes.extend_from_slice(&VERSION.to_le_bytes());
    bytes.extend_from_slice(&kind.to_le_bytes());
    bytes.extend_from_slice(&tag.to_le_bytes());
    bytes.extend_from_slice(payload);
    bytes
}

fn connect_message(device: u32, port: u16) -> Vec<u8> {
    let mut payload = Vec::with_capacity(8);
    payload.extend_from_slice(&device.to_le_bytes());
    // The port goes in network order, whatever the rest is.
    payload.extend_from_slice(&port.to_be_bytes());
    payload.extend_from_slice(&[0, 0]);
    message(CONNECT, 1, &payload)
}

/// What came in the stream of messages after `Listen`.
#[derive(Debug, PartialEq, Eq)]
enum Event {
    /// The answer to a request: zero means it worked.
    Result(u32),
    /// A device was plugged in.
    Attached(Device),
    /// The device with this id was unplugged.
    Detached(u32),
}

/// Reads the whole messages at the start of `buffer`, and says how many bytes they took. A
/// message that is not all there yet, or that nothing here is about, is left or skipped.
fn parse(buffer: &[u8]) -> (Vec<Event>, usize) {
    let u32_at = |at: usize| u32::from_le_bytes(buffer[at..at + 4].try_into().expect("4 bytes"));
    let mut events = Vec::new();
    let mut at = 0;
    while buffer.len() - at >= HEADER {
        let length = u32_at(at) as usize;
        if length < HEADER {
            // Not something this can make sense of: nothing after it can be trusted either.
            return (events, buffer.len());
        }
        if buffer.len() - at < length {
            break;
        }
        let kind = u32_at(at + 8);
        let body = &buffer[at + HEADER..at + length];
        match kind {
            RESULT if body.len() >= 4 => events.push(Event::Result(u32_at(at + HEADER))),
            // Device id, product id, then the serial number as a 256 byte string.
            ATTACHED if body.len() >= 6 + 256 => {
                let serial = &body[6..6 + 256];
                let end = serial.iter().position(|&b| b == 0).unwrap_or(serial.len());
                events.push(Event::Attached(Device {
                    id: u32_at(at + HEADER),
                    serial: String::from_utf8_lossy(&serial[..end]).into_owned(),
                }));
            }
            DETACHED if body.len() >= 4 => events.push(Event::Detached(u32_at(at + HEADER))),
            _ => {}
        }
        at += length;
    }
    (events, at)
}

/// The Apple devices plugged in right now. An empty list when `usbmuxd` isn't running.
pub fn devices() -> io::Result<Vec<Device>> {
    devices_at(Path::new(SOCKET))
}

fn devices_at(socket: &Path) -> io::Result<Vec<Device>> {
    let mut stream = match UnixStream::connect(socket) {
        Ok(stream) => stream,
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
            ) =>
        {
            return Ok(Vec::new())
        }
        Err(e) => return Err(e),
    };
    stream.set_write_timeout(Some(REPLY_TIMEOUT))?;
    stream.write_all(&message(LISTEN, 1, &[]))?;
    // The answer is waited for like a reply; what follows only until the window passes, since
    // after the devices that are there the service keeps sending as they come and go.
    stream.set_read_timeout(Some(REPLY_TIMEOUT))?;
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let mut listed = false;
    let mut found: Vec<Device> = Vec::new();
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => buffer.extend_from_slice(&chunk[..n]),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                break
            }
            Err(e) => return Err(e),
        }
        let (events, used) = parse(&buffer);
        buffer.drain(..used);
        for event in events {
            match event {
                Event::Result(0) => {
                    listed = true;
                    stream.set_read_timeout(Some(LISTING_WINDOW))?;
                }
                Event::Result(code) => {
                    return Err(io::Error::other(format!("usbmuxd refused to list: {code}")))
                }
                Event::Attached(device) => found.push(device),
                Event::Detached(id) => found.retain(|d| d.id != id),
            }
        }
    }
    if listed {
        Ok(found)
    } else {
        Err(io::Error::other("usbmuxd did not answer"))
    }
}

/// Opens a tunnel to `port` on the device. An error of kind `ConnectionRefused` is the device
/// saying nothing listens there, which is what a device without the app open says.
pub fn connect(device: u32, port: u16) -> io::Result<UnixStream> {
    connect_at(Path::new(SOCKET), device, port)
}

fn connect_at(socket: &Path, device: u32, port: u16) -> io::Result<UnixStream> {
    let mut stream = UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(REPLY_TIMEOUT))?;
    stream.set_write_timeout(Some(REPLY_TIMEOUT))?;
    stream.write_all(&connect_message(device, port))?;
    // Exactly the answer and nothing more: what follows a success belongs to the tunnel.
    let mut header = [0u8; HEADER];
    stream.read_exact(&mut header)?;
    let length = u32::from_le_bytes(header[..4].try_into().expect("4 bytes")) as usize;
    if !(HEADER + 4..=4096).contains(&length) {
        return Err(io::Error::other(
            "usbmuxd sent an answer that makes no sense",
        ));
    }
    let mut body = vec![0u8; length - HEADER];
    stream.read_exact(&mut body)?;
    match u32::from_le_bytes(body[..4].try_into().expect("4 bytes")) {
        0 => {
            stream.set_read_timeout(None)?;
            stream.set_write_timeout(None)?;
            Ok(stream)
        }
        REFUSED => Err(io::Error::new(
            io::ErrorKind::ConnectionRefused,
            "nothing listens on that port of the device",
        )),
        code => Err(io::Error::other(format!(
            "usbmuxd could not connect: {code}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;
    use std::thread;

    fn attached(id: u32, serial: &str) -> Vec<u8> {
        let mut body = Vec::new();
        body.extend_from_slice(&id.to_le_bytes());
        body.extend_from_slice(&0x12a8u16.to_le_bytes());
        let mut name = serial.as_bytes().to_vec();
        name.resize(256, 0);
        body.extend_from_slice(&name);
        body.extend_from_slice(&[0, 0]);
        body.extend_from_slice(&65548u32.to_le_bytes());
        message(ATTACHED, 0, &body)
    }

    fn result(code: u32) -> Vec<u8> {
        message(RESULT, 1, &code.to_le_bytes())
    }

    fn socket_path(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("nib-usbmuxd-{}-{name}", std::process::id()));
        let _ = std::fs::remove_file(&dir);
        dir
    }

    #[test]
    fn a_connect_request_has_the_port_in_network_order() {
        let bytes = connect_message(7, 6100);
        assert_eq!(bytes.len(), 24);
        assert_eq!(&bytes[..4], &24u32.to_le_bytes());
        assert_eq!(&bytes[8..12], &CONNECT.to_le_bytes());
        assert_eq!(&bytes[16..20], &7u32.to_le_bytes());
        assert_eq!(&bytes[20..22], &6100u16.to_be_bytes());
    }

    #[test]
    fn the_attached_devices_are_read_from_a_stream_of_messages() {
        let mut stream = result(0);
        stream.extend(attached(3, "00008110-001A"));
        stream.extend(message(DETACHED, 0, &3u32.to_le_bytes()));
        let (events, used) = parse(&stream);
        assert_eq!(used, stream.len());
        assert_eq!(events.len(), 3);
        assert_eq!(events[0], Event::Result(0));
        assert_eq!(
            events[1],
            Event::Attached(Device {
                id: 3,
                serial: "00008110-001A".into()
            })
        );
        assert_eq!(events[2], Event::Detached(3));
    }

    #[test]
    fn a_message_that_is_not_all_there_yet_waits() {
        let whole = attached(3, "abc");
        let (events, used) = parse(&whole[..whole.len() - 1]);
        assert!(events.is_empty());
        assert_eq!(used, 0);
    }

    #[test]
    fn a_message_with_an_impossible_length_is_not_followed() {
        let mut bytes = result(0);
        bytes[..4].copy_from_slice(&3u32.to_le_bytes());
        let (events, used) = parse(&bytes);
        assert!(events.is_empty());
        assert_eq!(used, bytes.len());
    }

    #[test]
    fn the_devices_plugged_in_are_listed() {
        let path = socket_path("list");
        let listener = UnixListener::bind(&path).unwrap();
        let server = thread::spawn(move || {
            let (mut peer, _) = listener.accept().unwrap();
            let mut request = [0u8; HEADER];
            peer.read_exact(&mut request).unwrap();
            assert_eq!(&request[8..12], &LISTEN.to_le_bytes());
            let mut reply = result(0);
            reply.extend(attached(1, "AAAA"));
            reply.extend(attached(2, "BBBB"));
            peer.write_all(&reply).unwrap();
            // Stays open, as the real one does.
            thread::sleep(Duration::from_millis(600));
        });
        let found = devices_at(&path).unwrap();
        server.join().unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].serial, "AAAA");
        assert_eq!(found[1].id, 2);
    }

    #[test]
    fn no_service_is_no_devices() {
        assert!(devices_at(&socket_path("absent")).unwrap().is_empty());
    }

    #[test]
    fn a_tunnel_carries_what_follows_the_answer() {
        let path = socket_path("tunnel");
        let listener = UnixListener::bind(&path).unwrap();
        let server = thread::spawn(move || {
            let (mut peer, _) = listener.accept().unwrap();
            let mut request = [0u8; 24];
            peer.read_exact(&mut request).unwrap();
            assert_eq!(&request[16..20], &9u32.to_le_bytes());
            assert_eq!(&request[20..22], &6100u16.to_be_bytes());
            // The answer and the first bytes of the tunnel in one go.
            let mut reply = result(0);
            reply.extend_from_slice(b"hello");
            peer.write_all(&reply).unwrap();
        });
        let mut tunnel = connect_at(&path, 9, 6100).unwrap();
        let mut got = [0u8; 5];
        tunnel.read_exact(&mut got).unwrap();
        server.join().unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(&got, b"hello");
    }

    #[test]
    fn a_port_with_nothing_on_it_is_refused() {
        let path = socket_path("refused");
        let listener = UnixListener::bind(&path).unwrap();
        let server = thread::spawn(move || {
            let (mut peer, _) = listener.accept().unwrap();
            let mut request = [0u8; 24];
            peer.read_exact(&mut request).unwrap();
            peer.write_all(&result(REFUSED)).unwrap();
        });
        let error = connect_at(&path, 9, 6100).unwrap_err();
        server.join().unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(error.kind(), io::ErrorKind::ConnectionRefused);
    }
}
