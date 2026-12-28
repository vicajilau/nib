//! The device's side of connecting: listening for computers, telling them whether they may go on,
//! and pairing with a new one.
//!
//! A computer that connects does the TLS handshake and then sends one byte that says what it is
//! for (see `docs/protocol.md`). The device answers with one byte too: 1 to go on, 0 if it refuses,
//! 2 if it is busy. A computer is trusted when its certificate fingerprint is in the trust store; a
//! new one is trusted only through the pairing window, which the user opens, which admits one
//! attempt, and which ends in a code that both screens show and the user compares.
//!
//! This is what the Android app does in Kotlin and the iPhone in Swift, written once more for a
//! computer that is the display.

use super::identity::{Fingerprint, Identity};
use super::link::{TlsLink, Wire};
use super::pairing::{self, PairError};
use super::tls;
use super::trust::{TrustStore, TrustedDevice, CAP_POINTER};
use crate::sync::lock;
use rustls::ServerConnection;
use std::io::{self, Read};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub const PURPOSE_STREAM: u8 = 1;
pub const PURPOSE_PAIR: u8 = 2;
pub const PURPOSE_FORGET: u8 = 3;
pub const PURPOSE_PROBE: u8 = 4;

pub const REFUSED: u8 = 0;
pub const ACCEPTED: u8 = 1;
pub const BUSY: u8 = 2;

/// How long a pairing window stays open.
pub const WINDOW: Duration = Duration::from_secs(120);
/// How long the whole of a pairing may take, from the first byte to the names.
const PAIRING_TIMEOUT: Duration = Duration::from_secs(150);
/// How long the user has to say whether the codes match, which is what a pairing mostly waits on.
const DECISION_TIMEOUT: Duration = Duration::from_secs(140);
/// How many connections may be between the first byte and what it asks for at once, so that a
/// peer that stalls cannot tie the device up.
const MAX_PENDING: usize = 4;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

/// A link to a computer that is paired and asked to stream, ready for the multiplexer.
pub type Link = TlsLink<ServerConnection>;

/// What the program that is the display decides and is told.
pub trait Listener: Send + Sync + 'static {
    /// A computer is pairing: whether the user says this code matches the one it shows. It runs on
    /// the connection's own thread and may wait for the user, for up to the time given.
    fn confirm_pairing(&self, code: &str, within: Duration) -> bool;

    /// A pairing attempt ended, with the name the computer gave when it succeeded.
    fn pairing_ended(&self, paired: Option<&str>);

    /// A paired computer asks to stream. Return it to refuse for being busy, or keep it.
    fn stream(&self, link: Arc<Link>, computer: Fingerprint) -> Result<(), Arc<Link>>;

    /// Whether a computer is already streaming, so that another is told it is busy.
    fn busy(&self) -> bool;

    /// The trusted list changed without the user doing it here: a computer forgot this device.
    fn paired_changed(&self);
}

/// The one pairing attempt that a window admits.
#[derive(Default)]
struct Window {
    open: AtomicBool,
    opened: Mutex<Option<Instant>>,
}

impl Window {
    fn open(&self) {
        *lock(&self.opened) = Some(Instant::now());
        self.open.store(true, Ordering::SeqCst);
    }

    fn close(&self) {
        self.open.store(false, Ordering::SeqCst);
    }

    fn is_open(&self) -> bool {
        let fresh = lock(&self.opened).is_some_and(|at| at.elapsed() < WINDOW);
        if !fresh {
            self.close();
        }
        fresh && self.open.load(Ordering::SeqCst)
    }

    /// Uses the window up: true for the first to ask while it is open.
    fn take(&self) -> bool {
        self.is_open()
            && self
                .open
                .compare_exchange(true, false, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
    }
}

struct Shared {
    config: Arc<rustls::ServerConfig>,
    identity_fingerprint: Fingerprint,
    trust: Arc<Mutex<TrustStore>>,
    name: String,
    listener: Arc<dyn Listener>,
    window: Window,
    pending: AtomicUsize,
    stop: AtomicBool,
}

/// Listens for computers on a port of its own.
pub struct DeviceServer {
    shared: Arc<Shared>,
    port: u16,
    accepting: Option<JoinHandle<()>>,
}

impl DeviceServer {
    /// Starts listening on every address, on a port the system picks. `name` is what the device
    /// calls itself when a computer pairs with it.
    pub fn start(
        identity: &Identity,
        trust: Arc<Mutex<TrustStore>>,
        name: String,
        listener: Arc<dyn Listener>,
    ) -> io::Result<Self> {
        let socket = TcpListener::bind(("0.0.0.0", 0))?;
        socket.set_nonblocking(true)?;
        let port = socket.local_addr()?.port();
        let (config, _) = tls::server_config(identity, None);
        let shared = Arc::new(Shared {
            config: Arc::new(config),
            identity_fingerprint: identity.fingerprint(),
            trust,
            name,
            listener,
            window: Window::default(),
            pending: AtomicUsize::new(0),
            stop: AtomicBool::new(false),
        });
        let accepting = {
            let shared = shared.clone();
            thread::spawn(move || accept_loop(&socket, &shared))
        };
        Ok(Self {
            shared,
            port,
            accepting: Some(accepting),
        })
    }

    /// The port computers connect to, which is what the device announces on the network.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Lets one new computer pair during the next two minutes.
    pub fn open_pairing_window(&self) {
        self.shared.window.open();
    }

    pub fn close_pairing_window(&self) {
        self.shared.window.close();
    }

    pub fn pairing_window_is_open(&self) -> bool {
        self.shared.window.is_open()
    }

    /// Stops listening. Connections already made are not touched.
    pub fn stop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        self.shared.window.close();
        if let Some(handle) = self.accepting.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for DeviceServer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn accept_loop(socket: &TcpListener, shared: &Arc<Shared>) {
    while !shared.stop.load(Ordering::SeqCst) {
        match socket.accept() {
            Ok((tcp, _)) => {
                if shared.pending.fetch_add(1, Ordering::SeqCst) >= MAX_PENDING {
                    shared.pending.fetch_sub(1, Ordering::SeqCst);
                    continue;
                }
                let shared = shared.clone();
                thread::spawn(move || {
                    let mut ticket = Ticket::new(&shared);
                    if let Err(e) = handle(tcp, &shared, &mut ticket) {
                        tracing::info!("Connection ended: {e}");
                    }
                });
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(20));
            }
            Err(e) => {
                tracing::warn!("Listener error: {e}");
                thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

/// A place among the connections that have not yet said what they want. Giving it back twice is
/// harmless.
struct Ticket<'a> {
    shared: &'a Shared,
    held: bool,
}

impl<'a> Ticket<'a> {
    fn new(shared: &'a Shared) -> Self {
        Self { shared, held: true }
    }

    fn release(&mut self) {
        if std::mem::take(&mut self.held) {
            self.shared.pending.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

impl Drop for Ticket<'_> {
    fn drop(&mut self) {
        self.release();
    }
}

/// Tells the computer whether it may go on. Anything but accepted ends the connection.
fn answer(link: &Link, status: u8) -> io::Result<bool> {
    link.write_all(&[status])?;
    if status != ACCEPTED {
        link.close();
    }
    Ok(status == ACCEPTED)
}

fn handle(tcp: TcpStream, shared: &Arc<Shared>, ticket: &mut Ticket<'_>) -> io::Result<()> {
    tcp.set_nonblocking(false)?;
    let conn = ServerConnection::new(shared.config.clone()).map_err(io::Error::other)?;
    let link = Arc::new(Link::over(Wire::accepted(tcp)?, conn)?);
    let Some(computer) = link.peer_fingerprint() else {
        link.close();
        return Ok(());
    };
    let purpose = link.with_stream(HANDSHAKE_TIMEOUT, |s| {
        let mut byte = [0u8; 1];
        s.read_exact(&mut byte).map(|_| byte[0])
    })?;
    // The connection has said what it is for, so it no longer counts against the limit, however
    // long a stream or a pairing then lasts.
    ticket.release();
    let trusted = lock(&shared.trust).get(&computer).is_some();
    match purpose {
        PURPOSE_STREAM => stream(shared, link, computer, trusted),
        PURPOSE_PAIR => pair(shared, &link, computer),
        PURPOSE_FORGET => forget(shared, &link, computer, trusted),
        PURPOSE_PROBE => {
            answer(&link, if trusted { ACCEPTED } else { REFUSED })?;
            link.close();
            Ok(())
        }
        _ => {
            link.close();
            Ok(())
        }
    }
}

fn stream(
    shared: &Shared,
    link: Arc<Link>,
    computer: Fingerprint,
    trusted: bool,
) -> io::Result<()> {
    if !trusted {
        answer(&link, REFUSED)?;
        return Ok(());
    }
    if shared.listener.busy() {
        answer(&link, BUSY)?;
        return Ok(());
    }
    answer(&link, ACCEPTED)?;
    if let Err(link) = shared.listener.stream(link, computer) {
        link.close();
    }
    Ok(())
}

/// A computer we trust says it forgot us, so forget it too. It can only name itself: the
/// handshake already proved who is asking, and nobody else's entry is touched.
fn forget(shared: &Shared, link: &Link, computer: Fingerprint, trusted: bool) -> io::Result<()> {
    if trusted {
        lock(&shared.trust).remove(&computer)?;
        shared.listener.paired_changed();
        answer(link, ACCEPTED)?;
    } else {
        answer(link, REFUSED)?;
    }
    link.close();
    Ok(())
}

fn pair(shared: &Shared, link: &Link, computer: Fingerprint) -> io::Result<()> {
    // One attempt per window: whoever gets here first uses it up.
    if !shared.window.take() {
        answer(link, REFUSED)?;
        return Ok(());
    }
    answer(link, ACCEPTED)?;
    let outcome = link.with_stream(PAIRING_TIMEOUT, |s| -> Result<String, PairError> {
        let code = pairing::device_exchange(s, &computer, &shared.identity_fingerprint)?;
        let agreed = shared.listener.confirm_pairing(&code, DECISION_TIMEOUT);
        if !pairing::exchange_confirmation(s, agreed)? {
            return Err(PairError::Protocol);
        }
        pairing::send_name(s, &shared.name)?;
        pairing::receive_name(s)
    });
    link.close();
    match outcome {
        Ok(name) => {
            let added = lock(&shared.trust).add(TrustedDevice {
                fingerprint: computer,
                capabilities: CAP_POINTER,
                name: name.clone(),
            });
            match added {
                Ok(()) => shared.listener.pairing_ended(Some(&name)),
                Err(e) => {
                    shared.listener.pairing_ended(None);
                    return Err(e);
                }
            }
        }
        Err(e) => {
            shared.listener.pairing_ended(None);
            tracing::info!("Pairing ended without a pairing: {e}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wifi::tls::{client_config, server_name, Expect};
    use rustls::ClientConnection;
    use rustls::StreamOwned;
    use std::io::Write;
    use std::path::PathBuf;
    use std::sync::mpsc::{self, Receiver, Sender};

    struct Events {
        decision: Mutex<bool>,
        codes: Sender<String>,
        ended: Sender<Option<String>>,
        streamed: Sender<Fingerprint>,
        changed: Sender<()>,
        busy: AtomicBool,
    }

    impl Listener for Events {
        fn confirm_pairing(&self, code: &str, _: Duration) -> bool {
            let _ = self.codes.send(code.to_string());
            *lock(&self.decision)
        }
        fn pairing_ended(&self, paired: Option<&str>) {
            let _ = self.ended.send(paired.map(str::to_string));
        }
        fn stream(&self, link: Arc<Link>, computer: Fingerprint) -> Result<(), Arc<Link>> {
            let _ = self.streamed.send(computer);
            std::mem::forget(link);
            Ok(())
        }
        fn busy(&self) -> bool {
            self.busy.load(Ordering::SeqCst)
        }
        fn paired_changed(&self) {
            let _ = self.changed.send(());
        }
    }

    struct Rig {
        server: DeviceServer,
        device: Identity,
        trust: Arc<Mutex<TrustStore>>,
        events: Arc<Events>,
        codes: Receiver<String>,
        ended: Receiver<Option<String>>,
        streamed: Receiver<Fingerprint>,
        changed: Receiver<()>,
        _dir: PathBuf,
    }

    fn rig(tag: &str) -> Rig {
        let dir = std::env::temp_dir().join(format!("nib-device-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let device = Identity::generate("device").unwrap();
        let trust = Arc::new(Mutex::new(TrustStore::load(dir.join("trust")).unwrap()));
        let (codes_tx, codes) = mpsc::channel();
        let (ended_tx, ended) = mpsc::channel();
        let (streamed_tx, streamed) = mpsc::channel();
        let (changed_tx, changed) = mpsc::channel();
        let events = Arc::new(Events {
            decision: Mutex::new(true),
            codes: codes_tx,
            ended: ended_tx,
            streamed: streamed_tx,
            changed: changed_tx,
            busy: AtomicBool::new(false),
        });
        let server = DeviceServer::start(
            &device,
            trust.clone(),
            "Test display".into(),
            events.clone(),
        )
        .unwrap();
        Rig {
            server,
            device,
            trust,
            events,
            codes,
            ended,
            streamed,
            changed,
            _dir: dir,
        }
    }

    /// A computer connecting: TLS up, then the purpose byte sent.
    fn dial(
        rig: &Rig,
        computer: &Identity,
        purpose: u8,
    ) -> StreamOwned<ClientConnection, TcpStream> {
        let (config, _) = client_config(computer, Expect::Known(rig.device.fingerprint())).unwrap();
        let tcp = TcpStream::connect(("127.0.0.1", rig.server.port())).unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let conn = ClientConnection::new(Arc::new(config), server_name()).unwrap();
        let mut tls = StreamOwned::new(conn, tcp);
        tls.write_all(&[purpose]).unwrap();
        tls.flush().unwrap();
        tls
    }

    fn status(tls: &mut StreamOwned<ClientConnection, TcpStream>) -> u8 {
        let mut byte = [0u8; 1];
        tls.read_exact(&mut byte).unwrap();
        byte[0]
    }

    fn trust_computer(rig: &Rig, computer: &Identity) {
        lock(&rig.trust)
            .add(TrustedDevice {
                fingerprint: computer.fingerprint(),
                capabilities: CAP_POINTER,
                name: "Computer".into(),
            })
            .unwrap();
    }

    #[test]
    fn a_probe_is_answered_by_whether_the_computer_is_trusted() {
        let rig = rig("probe");
        let stranger = Identity::generate("stranger").unwrap();
        assert_eq!(status(&mut dial(&rig, &stranger, PURPOSE_PROBE)), REFUSED);
        trust_computer(&rig, &stranger);
        assert_eq!(status(&mut dial(&rig, &stranger, PURPOSE_PROBE)), ACCEPTED);
    }

    #[test]
    fn only_a_trusted_computer_may_stream_and_a_busy_device_says_so() {
        let rig = rig("stream");
        let computer = Identity::generate("computer").unwrap();
        assert_eq!(status(&mut dial(&rig, &computer, PURPOSE_STREAM)), REFUSED);
        trust_computer(&rig, &computer);
        rig.events.busy.store(true, Ordering::SeqCst);
        assert_eq!(status(&mut dial(&rig, &computer, PURPOSE_STREAM)), BUSY);
        rig.events.busy.store(false, Ordering::SeqCst);
        assert_eq!(status(&mut dial(&rig, &computer, PURPOSE_STREAM)), ACCEPTED);
        assert_eq!(
            rig.streamed.recv_timeout(Duration::from_secs(2)).unwrap(),
            computer.fingerprint()
        );
    }

    #[test]
    fn a_computer_can_only_make_the_device_forget_itself() {
        let rig = rig("forget");
        let computer = Identity::generate("computer").unwrap();
        let other = Identity::generate("other").unwrap();
        trust_computer(&rig, &computer);
        trust_computer(&rig, &other);
        assert_eq!(status(&mut dial(&rig, &computer, PURPOSE_FORGET)), ACCEPTED);
        rig.changed.recv_timeout(Duration::from_secs(2)).unwrap();
        let trust = lock(&rig.trust);
        assert!(trust.get(&computer.fingerprint()).is_none());
        assert!(trust.get(&other.fingerprint()).is_some());
        drop(trust);
        assert_eq!(status(&mut dial(&rig, &computer, PURPOSE_FORGET)), REFUSED);
    }

    #[test]
    fn nobody_pairs_while_the_window_is_closed() {
        let rig = rig("closed");
        let computer = Identity::generate("computer").unwrap();
        assert_eq!(status(&mut dial(&rig, &computer, PURPOSE_PAIR)), REFUSED);
        assert!(lock(&rig.trust).devices().is_empty());
    }

    /// What a computer does after being accepted for pairing, up to and including the names.
    fn pair_as_computer(
        tls: &mut StreamOwned<ClientConnection, TcpStream>,
        computer: &Identity,
        device: &Identity,
        agrees: bool,
    ) -> Result<(String, Option<String>), PairError> {
        let code = pairing::pc_exchange(tls, &computer.fingerprint(), &device.fingerprint())?;
        let both = pairing::exchange_confirmation(tls, agrees)?;
        if !both {
            return Ok((code, None));
        }
        let name = pairing::receive_name(tls)?;
        pairing::send_name(tls, "The computer")?;
        Ok((code, Some(name)))
    }

    #[test]
    fn a_computer_pairs_through_the_window_and_is_trusted_after() {
        let rig = rig("pair");
        let computer = Identity::generate("computer").unwrap();
        rig.server.open_pairing_window();
        let mut tls = dial(&rig, &computer, PURPOSE_PAIR);
        assert_eq!(status(&mut tls), ACCEPTED);
        let (code, name) = pair_as_computer(&mut tls, &computer, &rig.device, true).unwrap();
        assert_eq!(name.as_deref(), Some("Test display"));
        assert_eq!(
            rig.codes.recv_timeout(Duration::from_secs(2)).unwrap(),
            code
        );
        assert_eq!(
            rig.ended
                .recv_timeout(Duration::from_secs(2))
                .unwrap()
                .as_deref(),
            Some("The computer")
        );
        let trust = lock(&rig.trust);
        let paired = trust.get(&computer.fingerprint()).unwrap();
        assert_eq!(paired.name, "The computer");
        drop(trust);
        // The window admitted one attempt and is closed now.
        assert!(!rig.server.pairing_window_is_open());
        let other = Identity::generate("other").unwrap();
        assert_eq!(status(&mut dial(&rig, &other, PURPOSE_PAIR)), REFUSED);
    }

    #[test]
    fn a_user_who_says_the_codes_differ_pairs_nobody() {
        let rig = rig("reject");
        *lock(&rig.events.decision) = false;
        let computer = Identity::generate("computer").unwrap();
        rig.server.open_pairing_window();
        let mut tls = dial(&rig, &computer, PURPOSE_PAIR);
        assert_eq!(status(&mut tls), ACCEPTED);
        let (_, name) = pair_as_computer(&mut tls, &computer, &rig.device, true).unwrap();
        assert_eq!(name, None);
        assert_eq!(
            rig.ended.recv_timeout(Duration::from_secs(2)).unwrap(),
            None
        );
        assert!(lock(&rig.trust).devices().is_empty());
    }

    #[test]
    fn a_closed_window_stays_closed() {
        let rig = rig("close");
        rig.server.open_pairing_window();
        assert!(rig.server.pairing_window_is_open());
        rig.server.close_pairing_window();
        let computer = Identity::generate("computer").unwrap();
        assert_eq!(status(&mut dial(&rig, &computer, PURPOSE_PAIR)), REFUSED);
    }

    #[test]
    fn something_that_is_not_a_purpose_ends_the_connection() {
        let rig = rig("nonsense");
        let computer = Identity::generate("computer").unwrap();
        let mut tls = dial(&rig, &computer, 99);
        let mut byte = [0u8; 1];
        assert!(tls.read_exact(&mut byte).is_err());
    }

    #[test]
    fn a_stopped_server_takes_no_more_connections() {
        let mut rig = rig("stop");
        let port = rig.server.port();
        rig.server.stop();
        assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
    }
}
