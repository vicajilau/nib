//! Streaming to, and pairing with, a device over Wi-Fi.

use super::identity::{Fingerprint, Identity};
use super::link::{SharedLink, TlsLink, Wire};
use super::pairing::{self, PairError};
use super::tls::{client_config, server_name, Expect, Seen};
use crate::daemon::auth::Token;
use crate::daemon::mux::{Congestion, DeviceHello, Mux};
use crate::daemon::sync::lock;
use crate::daemon::DaemonError;
use rustls::ClientConnection;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

mod paired_device;
mod pairing_failure;
pub use paired_device::PairedDevice;
pub use pairing_failure::PairingFailure;

/// First byte the PC sends once TLS is up, so the device knows what the connection is for. The
/// device answers with one byte: `ACCEPTED` and the exchange goes on, or it refuses (0) and it closes.
/// Whether to trust a computer is decided here, before any data is read, and not in the
/// handshake: that way a refusal is an explicit answer rather than a connection that just breaks.
///
/// - `PURPOSE_STREAM`: accepted only for a computer the device is paired with.
/// - `PURPOSE_PAIR`: accepted only while the user has opened the device's pairing window.
/// - `PURPOSE_FORGET`: the device forgets this computer; accepted only if it knew it.
/// - `PURPOSE_PROBE`: nothing happens, the answer says whether the device still trusts this
///   computer.
const PURPOSE_STREAM: u8 = 1;
const PURPOSE_PAIR: u8 = 2;
const PURPOSE_FORGET: u8 = 3;
const PURPOSE_PROBE: u8 = 4;
const ACCEPTED: u8 = 1;
/// Anything else the device answers means it is not paired, or not waiting to be; the app sends
/// 0. Never to be confused with `BUSY`: a device in use must not make this computer drop its
/// pairing.
const BUSY: u8 = 2;
const ANSWER_TIMEOUT: Duration = Duration::from_secs(10);
/// The user has to read the code on both screens, so pairing waits for a while.
const PAIRING_TIMEOUT: Duration = Duration::from_secs(150);

fn open(
    addr: SocketAddr,
    identity: &Identity,
    expect: Expect,
    purpose: u8,
) -> Result<(SharedLink, Seen), DaemonError> {
    open_over(Wire::tcp(addr), identity, expect, purpose)
}

/// Like `open`, over a connection that was made some other way. It is given as it came out, so a
/// failure to make it is reported as one to open the secure connection, which it is for the user.
fn open_over(
    wire: std::io::Result<Wire>,
    identity: &Identity,
    expect: Expect,
    purpose: u8,
) -> Result<(SharedLink, Seen), DaemonError> {
    let (config, seen) =
        client_config(identity, expect).map_err(|e| DaemonError::other(e.to_string()))?;
    let conn = ClientConnection::new(Arc::new(config), server_name())
        .map_err(|e| DaemonError::other(e.to_string()))?;
    let link = Arc::new(
        wire.and_then(|w| TlsLink::connect_over(w, conn))
            .map_err(|e| {
                DaemonError::other(format!(
                    "Couldn't open a secure connection to the device: {e}"
                ))
            })?,
    );
    let answer = link.with_stream(ANSWER_TIMEOUT, |s| -> std::io::Result<u8> {
        s.write_all(&[purpose])?;
        s.flush()?;
        let mut answer = [0u8; 1];
        s.read_exact(&mut answer)?;
        Ok(answer[0])
    })?;
    match answer {
        ACCEPTED => Ok((link, seen)),
        BUSY => {
            link.close();
            Err(DaemonError::other(
                "The device is already connected to a computer",
            ))
        }
        _ => {
            link.close();
            Err(DaemonError::Unpaired)
        }
    }
}

/// A running Wi-Fi link to one device.
pub struct WifiBridge {
    link: SharedLink,
    mux: Mux,
}

impl WifiBridge {
    /// Connects to a device that was paired earlier. Only that device's certificate is
    /// accepted. `ports` maps each of the app's ports to the local one that serves it.
    pub fn connect(
        addr: SocketAddr,
        identity: &Identity,
        device: Fingerprint,
        ports: HashMap<u16, u16>,
        token: Token,
    ) -> Result<(Self, DeviceHello), DaemonError> {
        Self::connect_over(Wire::tcp(addr), identity, device, ports, token)
    }

    /// The same over a connection made some other way, such as a tunnel through a cable.
    pub fn connect_over(
        wire: std::io::Result<Wire>,
        identity: &Identity,
        device: Fingerprint,
        ports: HashMap<u16, u16>,
        token: Token,
    ) -> Result<(Self, DeviceHello), DaemonError> {
        let (link, _) = open_over(wire, identity, Expect::Known(device), PURPOSE_STREAM)?;
        let writer = link.clone();
        let reader = link.clone();
        let (mux, hello_rx) = Mux::start(
            move |bytes| writer.write_all(bytes),
            move |stop, on_data| reader.read_loop(stop, on_data),
            ports,
            token,
        );
        let bridge = Self { link, mux };
        match hello_rx.recv_timeout(Duration::from_secs(10)) {
            Ok(hello) => Ok((bridge, hello)),
            Err(_) => Err(DaemonError::other(
                "The Nib app on the device didn't answer. Open it and try again",
            )),
        }
    }

    pub fn is_alive(&self) -> bool {
        self.mux.is_alive()
    }

    /// Tells whether the link is behind.
    pub fn congestion(&self) -> Congestion {
        self.mux.congestion()
    }

    pub fn stop(&mut self) {
        // The link goes first: closing it wakes the thread that waits on it, which the others
        // are waited for with.
        self.link.close();
        self.mux.stop();
    }
}

impl Drop for WifiBridge {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Finds out which device answers on a connection, by the certificate it presents. Nothing else
/// is exchanged: the connection is closed as soon as the handshake is done, and the device
/// treats that as a visitor that left. Whether the device is trusted is for the caller to say.
pub fn identify(
    wire: std::io::Result<Wire>,
    identity: &Identity,
) -> Result<Fingerprint, DaemonError> {
    let (config, seen) =
        client_config(identity, Expect::Pairing).map_err(|e| DaemonError::other(e.to_string()))?;
    let conn = ClientConnection::new(Arc::new(config), server_name())
        .map_err(|e| DaemonError::other(e.to_string()))?;
    let link = wire
        .and_then(|w| TlsLink::connect_over(w, conn))
        .map_err(|e| DaemonError::other(format!("Couldn't open a secure connection: {e}")))?;
    link.close();
    let fingerprint = *lock(&seen);
    fingerprint.ok_or_else(|| DaemonError::other("The device presented no certificate"))
}

/// Tells a paired device to forget this computer, so both sides stop trusting each other. The
/// device only honours it from a computer it trusts, and only for that computer.
pub fn forget(
    addr: SocketAddr,
    identity: &Identity,
    device: Fingerprint,
) -> Result<(), DaemonError> {
    match open(addr, identity, Expect::Known(device), PURPOSE_FORGET) {
        Ok((link, _)) => {
            link.close();
            Ok(())
        }
        // It didn't know this computer, which is what was wanted.
        Err(DaemonError::Unpaired) => Ok(()),
        Err(e) => Err(e),
    }
}

/// Asks a device whether it still trusts this computer. `Ok(false)` is its own answer that it
/// does not, for instance because it forgot this computer while it was away.
pub fn probe(
    addr: SocketAddr,
    identity: &Identity,
    device: Fingerprint,
) -> Result<bool, DaemonError> {
    match open(addr, identity, Expect::Known(device), PURPOSE_PROBE) {
        Ok((link, _)) => {
            link.close();
            Ok(true)
        }
        Err(DaemonError::Unpaired) => Ok(false),
        Err(e) => Err(e),
    }
}

/// Pairs with the device at `addr`, which has to be waiting in its pairing window. `my_name` is
/// how this computer asks to be listed on the device. `confirm`
/// receives the six digits and returns whether the user saw the same ones on the device; it runs
/// while the connection waits, so it may block on the user. The device is only trusted when
/// both sides confirm.
pub fn pair(
    addr: SocketAddr,
    identity: &Identity,
    my_name: &str,
    confirm: impl FnOnce(&str) -> bool,
) -> Result<PairedDevice, PairingFailure> {
    let (link, seen) = match open(addr, identity, Expect::Pairing, PURPOSE_PAIR) {
        Ok(opened) => opened,
        Err(DaemonError::Unpaired) => {
            return Err(DaemonError::other("The device is not waiting to be paired").into())
        }
        Err(e) => return Err(e.into()),
    };
    let tablet = lock(&seen).ok_or_else(|| DaemonError::other("The device sent no certificate"))?;
    let outcome = link.with_stream(PAIRING_TIMEOUT, |s| -> Result<Option<String>, PairError> {
        let code = pairing::pc_exchange(s, &identity.fingerprint(), &tablet)?;
        let accepted = pairing::exchange_confirmation(s, confirm(&code))?;
        if !accepted {
            return Ok(None);
        }
        pairing::send_name(s, my_name)?;
        Ok(Some(pairing::receive_name(s)?))
    });
    link.close();
    match outcome? {
        Some(name) => Ok(PairedDevice {
            fingerprint: tablet,
            name,
        }),
        None => Err(PairingFailure::NotConfirmed),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tls::test_server::server_config;
    use super::*;
    use crate::daemon::mux::{Decoder, Frame};
    use rustls::{ServerConnection, StreamOwned};
    use std::io::Read;
    use std::net::{TcpListener, TcpStream};
    use std::thread::{self, JoinHandle};

    type TabletStream = StreamOwned<ServerConnection, TcpStream>;

    /// A stand-in for the tablet: accepts one connection and runs `script` on it.
    fn tablet(
        identity: &Identity,
        accepts: Option<Fingerprint>,
        script: impl FnOnce(&mut TabletStream) + Send + 'static,
    ) -> (SocketAddr, JoinHandle<()>) {
        let (config, _) = server_config(identity, accepts);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            let conn = ServerConnection::new(Arc::new(config)).unwrap();
            script(&mut StreamOwned::new(conn, tcp));
        });
        (addr, handle)
    }

    /// Reads what the connection is for and answers as a device that agrees.
    fn purpose<S: Read + Write>(tls: &mut StreamOwned<ServerConnection, S>) -> u8 {
        purpose_answered(tls, ACCEPTED)
    }

    /// Reads what the connection is for and answers with `status`.
    fn purpose_answered<S: Read + Write>(
        tls: &mut StreamOwned<ServerConnection, S>,
        status: u8,
    ) -> u8 {
        let mut byte = [0u8; 1];
        tls.read_exact(&mut byte).unwrap();
        tls.write_all(&[status]).unwrap();
        tls.flush().unwrap();
        byte[0]
    }

    const HELLO: &[u8] = b"name=Test tablet\ntablet=1\nwidth=2560\nheight=1600\n";

    #[test]
    fn a_paired_device_streams_in_both_directions() {
        let pc = Identity::generate("pc").unwrap();
        let device = Identity::generate("tablet").unwrap();
        let device_fp = device.fingerprint();
        let local = TcpListener::bind("127.0.0.1:0").unwrap();
        let local_port = local.local_addr().unwrap().port();

        let (addr, tablet_thread) = tablet(&device, None, |tls| {
            assert_eq!(purpose(tls), PURPOSE_STREAM);
            tls.write_all(&Frame::Hello(HELLO.to_vec()).encode())
                .unwrap();
            tls.write_all(
                &Frame::Open {
                    channel: 1,
                    port: 6000,
                }
                .encode(),
            )
            .unwrap();
            tls.write_all(
                &Frame::Data {
                    channel: 1,
                    payload: b"ping".to_vec(),
                }
                .encode(),
            )
            .unwrap();
            // The PC's reply comes back as a data frame.
            let mut decoder = Decoder::default();
            let mut buf = [0u8; 4096];
            loop {
                let n = tls.read(&mut buf).unwrap();
                for frame in decoder.push(&buf[..n]).unwrap() {
                    if let Frame::Data {
                        channel: 1,
                        payload,
                    } = frame
                    {
                        assert_eq!(payload, b"pong");
                        return;
                    }
                }
            }
        });

        let token = Token::generate().unwrap();
        let (mut bridge, hello) = WifiBridge::connect(
            addr,
            &pc,
            device_fp,
            HashMap::from([(6000, local_port)]),
            token.clone(),
        )
        .unwrap();
        assert_eq!(hello.name, "Test tablet");
        assert_eq!((hello.width, hello.height), (2560, 1600));
        let (mut peer, _) = local.accept().unwrap();
        // What the link dials a local port with starts with the stream's token.
        let mut presented = [0u8; crate::daemon::auth::TOKEN_LEN];
        peer.read_exact(&mut presented).unwrap();
        assert!(token.matches(&presented));
        let mut got = [0u8; 4];
        peer.read_exact(&mut got).unwrap();
        assert_eq!(&got, b"ping");
        assert!(bridge.is_alive());
        peer.write_all(b"pong").unwrap();
        tablet_thread.join().unwrap();
        // The device is gone now: the bridge notices instead of reporting a live link.
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while bridge.is_alive() && std::time::Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
        assert!(!bridge.is_alive());
        bridge.stop();
    }

    /// A stand-in for a device behind a cable: the other end of a pair of connected sockets.
    fn tunnel_to_tablet(
        identity: &Identity,
        script: impl FnOnce(&mut StreamOwned<ServerConnection, std::os::unix::net::UnixStream>)
            + Send
            + 'static,
    ) -> (Wire, JoinHandle<()>) {
        let (near, far) = std::os::unix::net::UnixStream::pair().unwrap();
        let (config, _) = server_config(identity, None);
        let handle = thread::spawn(move || {
            let conn = ServerConnection::new(Arc::new(config)).unwrap();
            script(&mut StreamOwned::new(conn, far));
        });
        (Wire::Tunnel(near), handle)
    }

    #[test]
    fn a_device_behind_a_tunnel_is_identified_by_its_certificate() {
        let pc = Identity::generate("pc").unwrap();
        let device = Identity::generate("tablet").unwrap();
        let (wire, tablet_thread) = tunnel_to_tablet(&device, |tls| {
            let mut byte = [0u8; 1];
            // Only the handshake happens; then the computer leaves.
            let _ = tls.read(&mut byte);
        });
        let fingerprint = identify(Ok(wire), &pc).unwrap();
        tablet_thread.join().unwrap();
        assert_eq!(fingerprint, device.fingerprint());
    }

    #[test]
    fn a_device_behind_a_tunnel_streams_like_one_on_the_network() {
        let pc = Identity::generate("pc").unwrap();
        let device = Identity::generate("tablet").unwrap();
        let (wire, tablet_thread) = tunnel_to_tablet(&device, |tls| {
            assert_eq!(purpose(tls), PURPOSE_STREAM);
            tls.write_all(&Frame::Hello(HELLO.to_vec()).encode())
                .unwrap();
            tls.flush().unwrap();
            // Stays until the computer closes the link.
            let mut buf = [0u8; 64];
            while tls.read(&mut buf).map(|n| n > 0).unwrap_or(false) {}
        });
        let (mut bridge, hello) = WifiBridge::connect_over(
            Ok(wire),
            &pc,
            device.fingerprint(),
            HashMap::new(),
            Token::generate().unwrap(),
        )
        .unwrap();
        assert_eq!((hello.width, hello.height), (2560, 1600));
        assert!(bridge.is_alive());
        bridge.stop();
        tablet_thread.join().unwrap();
    }

    #[test]
    fn a_tunnel_that_could_not_be_made_is_an_error() {
        let pc = Identity::generate("pc").unwrap();
        let refused = Err(std::io::Error::from(std::io::ErrorKind::ConnectionRefused));
        let result = WifiBridge::connect_over(
            refused,
            &pc,
            pc.fingerprint(),
            HashMap::new(),
            Token::generate().unwrap(),
        );
        assert!(result.is_err());
    }

    #[test]
    fn a_device_with_another_certificate_is_not_streamed_to() {
        let pc = Identity::generate("pc").unwrap();
        let expected = Identity::generate("tablet").unwrap();
        let impostor = Identity::generate("tablet").unwrap();
        let (addr, _t) = tablet(&impostor, None, |_| {});
        let result = WifiBridge::connect(
            addr,
            &pc,
            expected.fingerprint(),
            HashMap::new(),
            Token::generate().unwrap(),
        );
        assert!(result.is_err());
    }

    #[test]
    fn pairing_trusts_the_device_when_both_sides_confirm() {
        let pc = Identity::generate("pc").unwrap();
        let device = Identity::generate("tablet").unwrap();
        let (pc_fp, device_fp) = (pc.fingerprint(), device.fingerprint());
        let (code_tx, code_rx) = std::sync::mpsc::channel();
        let (addr, tablet_thread) = tablet(&device, None, move |tls| {
            assert_eq!(purpose(tls), PURPOSE_PAIR);
            let code = pairing::tablet::exchange(tls, &pc_fp, &device_fp).unwrap();
            assert!(pairing::exchange_confirmation(tls, true).unwrap());
            pairing::send_name(tls, "Living room tablet").unwrap();
            assert_eq!(pairing::receive_name(tls).unwrap(), "Study PC");
            code_tx.send(code).unwrap();
        });
        let paired = pair(addr, &pc, "Study PC", |code| {
            assert_eq!(code.len(), 6);
            true
        })
        .unwrap();
        tablet_thread.join().unwrap();
        assert_eq!(paired.fingerprint, device.fingerprint());
        assert_eq!(paired.name, "Living room tablet");
        assert_eq!(code_rx.recv().unwrap().len(), 6);
    }

    #[test]
    fn both_screens_show_the_same_code() {
        let pc = Identity::generate("pc").unwrap();
        let device = Identity::generate("tablet").unwrap();
        let (pc_fp, device_fp) = (pc.fingerprint(), device.fingerprint());
        let (code_tx, code_rx) = std::sync::mpsc::channel();
        let (addr, tablet_thread) = tablet(&device, None, move |tls| {
            purpose(tls);
            let code = pairing::tablet::exchange(tls, &pc_fp, &device_fp).unwrap();
            code_tx.send(code).unwrap();
            let _ = pairing::exchange_confirmation(tls, false);
        });
        let mut shown = String::new();
        let _ = pair(addr, &pc, "pc", |code| {
            shown = code.to_string();
            false
        });
        tablet_thread.join().unwrap();
        assert_eq!(shown, code_rx.recv().unwrap());
    }

    #[test]
    fn pairing_fails_when_the_pc_user_says_the_codes_differ() {
        let pc = Identity::generate("pc").unwrap();
        let device = Identity::generate("tablet").unwrap();
        let (pc_fp, device_fp) = (pc.fingerprint(), device.fingerprint());
        let (addr, tablet_thread) = tablet(&device, None, move |tls| {
            purpose(tls);
            pairing::tablet::exchange(tls, &pc_fp, &device_fp).unwrap();
            let _ = pairing::exchange_confirmation(tls, true);
        });
        let result = pair(addr, &pc, "pc", |_| false);
        tablet_thread.join().unwrap();
        assert!(matches!(result, Err(PairingFailure::NotConfirmed)));
    }

    #[test]
    fn pairing_fails_when_the_tablet_user_says_the_codes_differ() {
        let pc = Identity::generate("pc").unwrap();
        let device = Identity::generate("tablet").unwrap();
        let (pc_fp, device_fp) = (pc.fingerprint(), device.fingerprint());
        let (addr, tablet_thread) = tablet(&device, None, move |tls| {
            purpose(tls);
            pairing::tablet::exchange(tls, &pc_fp, &device_fp).unwrap();
            let _ = pairing::exchange_confirmation(tls, false);
        });
        let result = pair(addr, &pc, "pc", |_| true);
        tablet_thread.join().unwrap();
        assert!(matches!(result, Err(PairingFailure::NotConfirmed)));
    }

    #[test]
    fn a_name_is_never_requested_before_both_confirm() {
        // A tablet that sends a name without waiting for the confirmation is a protocol error,
        // not a way to get a name accepted.
        let pc = Identity::generate("pc").unwrap();
        let device = Identity::generate("tablet").unwrap();
        let (pc_fp, device_fp) = (pc.fingerprint(), device.fingerprint());
        let (addr, tablet_thread) = tablet(&device, None, move |tls| {
            purpose(tls);
            pairing::tablet::exchange(tls, &pc_fp, &device_fp).unwrap();
            let _ = pairing::send_name(tls, "early");
        });
        let result = pair(addr, &pc, "pc", |_| true);
        tablet_thread.join().unwrap();
        assert!(result.is_err());
    }

    #[test]
    fn a_device_that_refuses_this_computer_is_reported_as_unpaired() {
        let pc = Identity::generate("pc").unwrap();
        let device = Identity::generate("tablet").unwrap();
        let (addr, tablet_thread) = tablet(&device, None, |tls| {
            assert_eq!(purpose_answered(tls, 0), PURPOSE_STREAM);
        });
        let result = WifiBridge::connect(
            addr,
            &pc,
            device.fingerprint(),
            HashMap::new(),
            Token::generate().unwrap(),
        );
        tablet_thread.join().unwrap();
        assert!(
            matches!(result, Err(DaemonError::Unpaired)),
            "{:?}",
            result.err()
        );
    }

    #[test]
    fn a_device_that_is_in_use_is_not_taken_for_one_that_forgot_us() {
        let pc = Identity::generate("pc").unwrap();
        let device = Identity::generate("tablet").unwrap();
        let (addr, tablet_thread) = tablet(&device, None, |tls| {
            purpose_answered(tls, BUSY);
        });
        let result = WifiBridge::connect(
            addr,
            &pc,
            device.fingerprint(),
            HashMap::new(),
            Token::generate().unwrap(),
        );
        tablet_thread.join().unwrap();
        assert!(
            matches!(&result, Err(DaemonError::Other(m)) if m.contains("already connected")),
            "{:?}",
            result.err()
        );
    }

    #[test]
    fn probing_says_whether_the_device_still_trusts_this_computer() {
        let pc = Identity::generate("pc").unwrap();
        let device = Identity::generate("tablet").unwrap();
        const REFUSED: u8 = 0;
        for (status, trusted) in [(ACCEPTED, true), (REFUSED, false)] {
            let (addr, tablet_thread) = tablet(&device, None, move |tls| {
                assert_eq!(purpose_answered(tls, status), PURPOSE_PROBE);
            });
            let answer = probe(addr, &pc, device.fingerprint()).unwrap();
            tablet_thread.join().unwrap();
            assert_eq!(answer, trusted);
        }
    }

    #[test]
    fn probing_a_device_that_cannot_be_reached_is_an_error_not_an_answer() {
        let pc = Identity::generate("pc").unwrap();
        let device = Identity::generate("tablet").unwrap();
        let impostor = Identity::generate("tablet").unwrap();
        let (addr, _t) = tablet(&impostor, None, |_| {});
        assert!(probe(addr, &pc, device.fingerprint()).is_err());
    }

    #[test]
    fn pairing_with_a_device_whose_window_is_closed_fails_clearly() {
        let pc = Identity::generate("pc").unwrap();
        let device = Identity::generate("tablet").unwrap();
        let (addr, tablet_thread) = tablet(&device, None, |tls| {
            assert_eq!(purpose_answered(tls, 0), PURPOSE_PAIR);
        });
        let result = pair(addr, &pc, "pc", |_| true);
        tablet_thread.join().unwrap();
        assert!(matches!(result, Err(PairingFailure::Daemon(_))));
    }

    #[test]
    fn forgetting_a_computer_the_device_never_knew_is_not_an_error() {
        let pc = Identity::generate("pc").unwrap();
        let device = Identity::generate("tablet").unwrap();
        let (addr, tablet_thread) = tablet(&device, None, |tls| {
            purpose_answered(tls, 0);
        });
        assert!(forget(addr, &pc, device.fingerprint()).is_ok());
        tablet_thread.join().unwrap();
    }

    #[test]
    fn forgetting_tells_the_device_why_it_was_called() {
        let pc = Identity::generate("pc").unwrap();
        let device = Identity::generate("tablet").unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let (addr, tablet_thread) = tablet(&device, None, move |tls| {
            tx.send(purpose(tls)).unwrap();
        });
        forget(addr, &pc, device.fingerprint()).unwrap();
        tablet_thread.join().unwrap();
        assert_eq!(rx.recv().unwrap(), PURPOSE_FORGET);
    }

    #[test]
    fn forgetting_does_not_reach_an_impostor() {
        let pc = Identity::generate("pc").unwrap();
        let device = Identity::generate("tablet").unwrap();
        let impostor = Identity::generate("tablet").unwrap();
        let (addr, _t) = tablet(&impostor, None, |_| {});
        assert!(forget(addr, &pc, device.fingerprint()).is_err());
    }
}

/// The computer's side here, against the device's side in `nib-core`, over a real socket.
#[cfg(test)]
mod against_the_device_side {
    use super::*;
    use crate::daemon::auth::TOKEN_LEN;
    use crate::daemon::wifi::trust::TrustStore;
    use nib_core::mux::{DeviceMux, Greeting};
    use nib_core::wifi::device::{DeviceServer, Link, Listener};
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;

    /// A display that agrees to every pairing and greets over the first link it is given.
    struct Display {
        mux: Mutex<Option<DeviceMux>>,
        busy: AtomicBool,
    }

    impl Listener for Display {
        fn confirm_pairing(&self, _code: &str, _within: Duration) -> bool {
            true
        }
        fn pairing_ended(&self, _paired: Option<&str>) {}
        fn stream(&self, link: Arc<Link>, _computer: Fingerprint) -> Result<(), Arc<Link>> {
            let greeting = Greeting {
                name: "The display".into(),
                is_tablet: false,
                width: 1920,
                height: 1080,
                id: None,
            };
            let (writer, reader) = (link.clone(), link);
            *lock(&self.mux) = Some(DeviceMux::start(
                move |bytes| writer.write_all(bytes),
                move |stop, on_data| reader.read_loop(stop, on_data),
                &greeting,
            ));
            self.busy.store(true, Ordering::SeqCst);
            Ok(())
        }
        fn busy(&self) -> bool {
            self.busy.load(Ordering::SeqCst)
        }
        fn paired_changed(&self) {}
    }

    #[test]
    fn a_computer_pairs_with_a_display_streams_to_it_and_forgets_it() {
        let dir = std::env::temp_dir().join(format!("nib-display-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let computer = Identity::generate("computer").unwrap();
        let device = Identity::generate("display").unwrap();
        let display = Arc::new(Display {
            mux: Mutex::new(None),
            busy: AtomicBool::new(false),
        });
        let trust = Arc::new(Mutex::new(TrustStore::load(dir.join("trust")).unwrap()));
        let server =
            DeviceServer::start(&device, trust, "The display".into(), display.clone()).unwrap();
        let addr: SocketAddr = ([127, 0, 0, 1], server.port()).into();

        // Not paired yet: the device refuses, and its window is closed.
        assert!(!probe(addr, &computer, device.fingerprint()).unwrap());
        assert!(pair(addr, &computer, "The computer", |_| true).is_err());

        // Paired through the window, and the name each end gave is what the other has.
        server.open_pairing_window();
        let paired = pair(addr, &computer, "The computer", |_| true).unwrap();
        assert_eq!(paired.fingerprint, device.fingerprint());
        assert_eq!(paired.name, "The display");
        assert!(probe(addr, &computer, device.fingerprint()).unwrap());

        // Streaming: the device's greeting arrives, and a channel it opens reaches the computer's
        // server, which gets the token first.
        let video = TcpListener::bind("127.0.0.1:0").unwrap();
        let ports = HashMap::from([(6000, video.local_addr().unwrap().port())]);
        let token = Token::from_bytes([3; TOKEN_LEN]);
        let (mut bridge, hello) =
            WifiBridge::connect(addr, &computer, device.fingerprint(), ports, token).unwrap();
        assert_eq!((hello.width, hello.height), (1920, 1080));
        let mut channel = lock(&display.mux).as_ref().unwrap().open(6000).unwrap();
        let (mut accepted, _) = video.accept().unwrap();
        accepted
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut presented = [0u8; TOKEN_LEN];
        accepted.read_exact(&mut presented).unwrap();
        assert_eq!(presented, [3; TOKEN_LEN]);
        accepted.write_all(b"a frame").unwrap();
        let mut got = [0u8; 7];
        channel.set_read_timeout(Some(Duration::from_secs(5)));
        channel.read_exact(&mut got).unwrap();
        assert_eq!(&got, b"a frame");
        // A second computer is told the display is busy.
        assert!(WifiBridge::connect(
            addr,
            &computer,
            device.fingerprint(),
            HashMap::new(),
            Token::from_bytes([4; TOKEN_LEN])
        )
        .is_err());
        drop(channel);
        lock(&display.mux).take();
        bridge.stop();

        // Forgetting: the device no longer trusts the computer.
        forget(addr, &computer, device.fingerprint()).unwrap();
        assert!(!probe(addr, &computer, device.fingerprint()).unwrap());
    }
}
