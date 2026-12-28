//! The device's end of the link: the one that says hello, opens the connections and serves them.
//!
//! [`Mux`](super::Mux) is the computer's end. It reads the device's Hello and Open frames and dials
//! local ports for them. This is the other side of the same frames, for a program that is the
//! display: it writes the Hello, opens a [`Channel`] for each port it wants a connection to, and the
//! computer dials its own server for each one. A channel is read and written like a socket; there
//! are no local ports on this side.

use super::congestion::Backlog;
use super::frame::{Decoder, Frame, KIND_DATA};
use super::{spawn_writer, CHUNK, HEADER, MAX_CHANNELS};
use crate::sync::lock;
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// How many pieces of a connection's data may wait for the program reading it. The reading of the
/// link waits for room, as the computer's end waits on a local port that is not read, and it is the
/// computer's end that then slows down.
const QUEUED_PIECES: usize = 256;

/// What the device tells the computer about itself when the link opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Greeting {
    pub name: String,
    pub is_tablet: bool,
    pub width: u32,
    pub height: u32,
    /// The start of the device's certificate fingerprint, as it announces it on the network.
    pub id: Option<String>,
}

impl Greeting {
    /// The `key=value` lines of the Hello frame.
    pub fn to_payload(&self) -> Vec<u8> {
        let mut text = format!(
            "name={}\ntablet={}\nwidth={}\nheight={}\n",
            // A line break in a name would be read as another entry.
            self.name.replace(['\n', '\r'], " "),
            u8::from(self.is_tablet),
            self.width,
            self.height
        );
        if let Some(id) = &self.id {
            text.push_str(&format!("id={id}\n"));
        }
        text.into_bytes()
    }
}

/// What the channels and the thread reading the link share.
struct Shared {
    channels: Mutex<HashMap<u32, SyncSender<Vec<u8>>>>,
    /// Where the frames to write wait. Taken away when the link ends, which is what lets the
    /// thread writing them finish: the channels hold the rest of this, so it cannot end with it.
    to_link: Mutex<Option<Sender<Vec<u8>>>>,
    backlog: Arc<Backlog>,
    stop: Arc<AtomicBool>,
    next: AtomicU32,
}

/// A running device end: the threads that move frames between the link and the channels.
pub struct DeviceMux {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl DeviceMux {
    /// Starts moving frames, after sending the Hello. `write` and `read_loop` are the link, as for
    /// [`Mux::start`](super::Mux::start).
    pub fn start<W, R>(write: W, read_loop: R, greeting: &Greeting) -> Self
    where
        W: Fn(&[u8]) -> io::Result<()> + Send + 'static,
        R: FnOnce(&AtomicBool, &mut dyn FnMut(&[u8])) -> io::Result<()> + Send + 'static,
    {
        let stop = Arc::new(AtomicBool::new(false));
        let backlog = Arc::new(Backlog::default());
        let (to_link, frames) = mpsc::channel::<Vec<u8>>();
        let _ = to_link.send(Frame::Hello(greeting.to_payload()).encode());
        let writer = spawn_writer(write, frames, stop.clone(), backlog.clone());

        let shared = Arc::new(Shared {
            channels: Mutex::default(),
            to_link: Mutex::new(Some(to_link)),
            backlog,
            stop,
            next: AtomicU32::new(1),
        });
        let reading = {
            let shared = shared.clone();
            thread::spawn(move || {
                let mut decoder = Decoder::default();
                let stop = shared.stop.clone();
                let result = read_loop(&stop, &mut |bytes| {
                    let Some(frames) = decoder.push(bytes) else {
                        tracing::error!("Malformed data from the computer; closing the link");
                        stop.store(true, Ordering::Relaxed);
                        return;
                    };
                    for frame in frames {
                        shared.handle(frame);
                    }
                });
                if let Err(e) = result {
                    tracing::info!("Link closed: {e}");
                }
                shared.finish();
            })
        };
        Self {
            shared,
            threads: vec![writer, reading],
        }
    }

    /// Asks the computer for a connection to its server for `port`. If the computer has none for
    /// that port it closes the channel, which then reads as an end of file.
    pub fn open(&self, port: u16) -> io::Result<Channel> {
        let shared = &self.shared;
        if shared.stop.load(Ordering::Relaxed) {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "the link is closed",
            ));
        }
        let (tx, rx) = mpsc::sync_channel(QUEUED_PIECES);
        let id = {
            let mut channels = lock(&shared.channels);
            if channels.len() >= MAX_CHANNELS {
                return Err(io::Error::other("too many connections are open"));
            }
            let id = shared.next.fetch_add(1, Ordering::Relaxed);
            channels.insert(id, tx);
            id
        };
        if shared
            .send(Frame::Open { channel: id, port }.encode())
            .is_err()
        {
            lock(&shared.channels).remove(&id);
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "the link is closed",
            ));
        }
        Ok(Channel {
            id,
            rx,
            pending: Vec::new(),
            taken: 0,
            timeout: None,
            shared: shared.clone(),
        })
    }

    /// Whether the link is still up.
    pub fn is_alive(&self) -> bool {
        !self.shared.stop.load(Ordering::Relaxed)
    }

    /// How far behind the link is.
    pub fn congestion(&self) -> super::Congestion {
        super::Congestion::of(self.shared.backlog.clone())
    }

    /// Ends every connection and joins the threads. Returns whether it was still running.
    pub fn stop(&mut self) -> bool {
        self.shared.stop.store(true, Ordering::Relaxed);
        self.shared.backlog.drained.notify_all();
        self.shared.close_all();
        let was_running = !self.threads.is_empty();
        for handle in self.threads.drain(..) {
            let _ = handle.join();
        }
        was_running
    }
}

impl Drop for DeviceMux {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Shared {
    /// Queues bytes for the link; fails once the link has ended.
    fn send(&self, bytes: Vec<u8>) -> Result<(), ()> {
        match lock(&self.to_link).as_ref() {
            Some(tx) => tx.send(bytes).map_err(|_| ()),
            None => Err(()),
        }
    }

    fn handle(&self, frame: Frame) {
        match frame {
            // Only the device greets and opens; a computer that sends either is ignored.
            Frame::Hello(_) | Frame::Open { .. } => {}
            Frame::Data { channel, payload } => self.deliver(channel, payload),
            // The sender is dropped, so the channel reads what was already queued and then ends.
            Frame::Close { channel } => {
                lock(&self.channels).remove(&channel);
            }
        }
    }

    /// Hands what the computer sent to the channel it is for, waiting if the program reading it
    /// is behind. Data for a channel that is not open is dropped.
    fn deliver(&self, channel: u32, payload: Vec<u8>) {
        let Some(tx) = lock(&self.channels).get(&channel).cloned() else {
            return;
        };
        let mut piece = payload;
        loop {
            match tx.try_send(piece) {
                Ok(()) => return,
                Err(TrySendError::Disconnected(_)) => {
                    lock(&self.channels).remove(&channel);
                    return;
                }
                Err(TrySendError::Full(back)) => {
                    if self.stop.load(Ordering::Relaxed) {
                        return;
                    }
                    piece = back;
                    thread::sleep(Duration::from_millis(2));
                }
            }
        }
    }

    fn close_all(&self) {
        lock(&self.channels).clear();
        lock(&self.to_link).take();
    }

    /// The link is gone: every channel ends.
    fn finish(&self) {
        self.stop.store(true, Ordering::Relaxed);
        self.backlog.drained.notify_all();
        self.close_all();
    }
}

/// One connection to a server of the computer, read and written like a socket. Dropping it closes
/// the connection.
pub struct Channel {
    id: u32,
    rx: Receiver<Vec<u8>>,
    /// The piece being read, and how much of it has been.
    pending: Vec<u8>,
    taken: usize,
    timeout: Option<Duration>,
    shared: Arc<Shared>,
}

impl Channel {
    /// How long a read waits for data before it fails with `TimedOut`; `None` waits for ever.
    pub fn set_read_timeout(&mut self, timeout: Option<Duration>) {
        self.timeout = timeout;
    }
}

impl Read for Channel {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.taken == self.pending.len() {
            let next = match self.timeout {
                None => self.rx.recv().map_err(|_| ()),
                Some(wait) => match self.rx.recv_timeout(wait) {
                    Ok(piece) => Ok(piece),
                    Err(RecvTimeoutError::Timeout) => {
                        return Err(io::Error::new(io::ErrorKind::TimedOut, "no data arrived"))
                    }
                    Err(RecvTimeoutError::Disconnected) => Err(()),
                },
            };
            match next {
                Ok(piece) => {
                    self.pending = piece;
                    self.taken = 0;
                }
                // Closed by the computer, or the link ended: the end of the data.
                Err(()) => return Ok(0),
            }
        }
        let n = buf.len().min(self.pending.len() - self.taken);
        buf[..n].copy_from_slice(&self.pending[self.taken..self.taken + n]);
        self.taken += n;
        Ok(n)
    }
}

impl Write for Channel {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if !lock(&self.shared.channels).contains_key(&self.id) {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "the connection is closed",
            ));
        }
        let mut sent = 0;
        for piece in buf.chunks(CHUNK - HEADER) {
            if self.shared.stop.load(Ordering::Relaxed) {
                return Err(io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "the link is closed",
                ));
            }
            // Waiting here is what slows the writer down when the link is behind.
            self.shared.backlog.wait_for_room(&self.shared.stop);
            let data = Frame::Data {
                channel: self.id,
                payload: piece.to_vec(),
            }
            .encode();
            debug_assert_eq!(data[0], KIND_DATA);
            self.shared.backlog.add(data.len());
            if self.shared.send(data).is_err() {
                return Err(io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "the link is closed",
                ));
            }
            sent += piece.len();
        }
        Ok(sent)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Channel {
    fn drop(&mut self) {
        // Only if the computer has not closed it already, which would make this a second Close.
        if lock(&self.shared.channels).remove(&self.id).is_some() {
            let _ = self.shared.send(Frame::Close { channel: self.id }.encode());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Mux;
    use super::*;
    use crate::auth::{Token, TOKEN_LEN};
    use std::net::{TcpListener, TcpStream};

    const TOKEN: [u8; TOKEN_LEN] = [7; TOKEN_LEN];

    /// A device end and a computer end joined by two in-memory pipes, and a server on the computer
    /// for port 6000.
    struct Pair {
        device: DeviceMux,
        computer: Mux,
        hello: Receiver<crate::mux::DeviceHello>,
        server: TcpListener,
    }

    fn greeting() -> Greeting {
        Greeting {
            name: "Test display".into(),
            is_tablet: false,
            width: 1920,
            height: 1080,
            id: Some("0123456789abcdef".into()),
        }
    }

    fn pair() -> Pair {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let (to_computer, from_device) = mpsc::channel::<Vec<u8>>();
        let (to_device, from_computer) = mpsc::channel::<Vec<u8>>();

        let reads_from = |rx: Receiver<Vec<u8>>| {
            move |stop: &AtomicBool, on_data: &mut dyn FnMut(&[u8])| {
                while !stop.load(Ordering::Relaxed) {
                    match rx.recv_timeout(Duration::from_millis(10)) {
                        Ok(bytes) => on_data(&bytes),
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
                Ok(())
            }
        };
        let (computer, hello) = Mux::start(
            move |bytes: &[u8]| to_device.send(bytes.to_vec()).map_err(io::Error::other),
            reads_from(from_device),
            HashMap::from([(6000, port)]),
            Token::from_bytes(TOKEN),
        );
        let device = DeviceMux::start(
            move |bytes: &[u8]| to_computer.send(bytes.to_vec()).map_err(io::Error::other),
            reads_from(from_computer),
            &greeting(),
        );
        Pair {
            device,
            computer,
            hello,
            server,
        }
    }

    /// The connection the computer made for a channel, after its token.
    fn accepted(server: &TcpListener) -> TcpStream {
        let (mut peer, _) = server.accept().unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut token = [0u8; TOKEN_LEN];
        peer.read_exact(&mut token).unwrap();
        assert_eq!(token, TOKEN);
        peer
    }

    #[test]
    fn the_computer_reads_the_greeting_the_device_wrote() {
        let mut p = pair();
        let hello = p.hello.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(hello.name, "Test display");
        assert!(!hello.is_tablet);
        assert_eq!((hello.width, hello.height), (1920, 1080));
        assert_eq!(hello.id.as_deref(), Some("0123456789abcdef"));
        p.device.stop();
        p.computer.stop();
    }

    #[test]
    fn a_name_cannot_smuggle_in_another_entry() {
        let payload = Greeting {
            name: "A\nwidth=1".into(),
            ..greeting()
        }
        .to_payload();
        let hello = crate::mux::DeviceHello::parse(&payload).unwrap();
        assert_eq!((hello.width, hello.height), (1920, 1080));
    }

    #[test]
    fn what_a_server_says_is_read_and_what_is_written_reaches_it() {
        let mut p = pair();
        let mut channel = p.device.open(6000).unwrap();
        let mut peer = accepted(&p.server);

        peer.write_all(b"from the computer").unwrap();
        let mut got = [0u8; 17];
        channel.set_read_timeout(Some(Duration::from_secs(2)));
        channel.read_exact(&mut got).unwrap();
        assert_eq!(&got, b"from the computer");

        channel.write_all(b"from the device").unwrap();
        let mut back = [0u8; 15];
        peer.read_exact(&mut back).unwrap();
        assert_eq!(&back, b"from the device");
        p.device.stop();
        p.computer.stop();
    }

    #[test]
    fn a_lot_of_data_arrives_whole_and_in_order() {
        let mut p = pair();
        let mut channel = p.device.open(6000).unwrap();
        let mut peer = accepted(&p.server);
        peer.set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();

        let data: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        let sent = data.clone();
        let writer = thread::spawn(move || {
            channel.write_all(&sent).unwrap();
            channel
        });
        let mut got = vec![0u8; data.len()];
        peer.read_exact(&mut got).unwrap();
        assert_eq!(got, data);
        let mut channel = writer.join().unwrap();

        let echoed = data.clone();
        let echo = thread::spawn(move || peer.write_all(&echoed).map(|_| peer));
        let mut back = vec![0u8; data.len()];
        channel.set_read_timeout(Some(Duration::from_secs(10)));
        channel.read_exact(&mut back).unwrap();
        assert_eq!(back, data);
        echo.join().unwrap().unwrap();
        p.device.stop();
        p.computer.stop();
    }

    #[test]
    fn a_server_that_hangs_up_ends_the_channel() {
        let mut p = pair();
        let mut channel = p.device.open(6000).unwrap();
        let peer = accepted(&p.server);
        drop(peer);
        channel.set_read_timeout(Some(Duration::from_secs(2)));
        let mut buf = [0u8; 8];
        assert_eq!(channel.read(&mut buf).unwrap(), 0);
        assert!(channel.write_all(b"x").is_err());
        p.device.stop();
        p.computer.stop();
    }

    #[test]
    fn dropping_a_channel_closes_the_computers_connection() {
        let mut p = pair();
        let channel = p.device.open(6000).unwrap();
        let mut peer = accepted(&p.server);
        drop(channel);
        let mut buf = [0u8; 8];
        assert_eq!(peer.read(&mut buf).unwrap(), 0);
        p.device.stop();
        p.computer.stop();
    }

    #[test]
    fn a_port_the_computer_does_not_serve_ends_the_channel() {
        let mut p = pair();
        let mut channel = p.device.open(7777).unwrap();
        channel.set_read_timeout(Some(Duration::from_secs(2)));
        let mut buf = [0u8; 8];
        assert_eq!(channel.read(&mut buf).unwrap(), 0);
        p.device.stop();
        p.computer.stop();
    }

    #[test]
    fn a_read_that_waits_too_long_times_out() {
        let mut p = pair();
        let mut channel = p.device.open(6000).unwrap();
        let _peer = accepted(&p.server);
        channel.set_read_timeout(Some(Duration::from_millis(50)));
        let mut buf = [0u8; 8];
        let error = channel.read(&mut buf).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        p.device.stop();
        p.computer.stop();
    }

    #[test]
    fn the_connections_end_with_the_link() {
        let mut p = pair();
        let mut channel = p.device.open(6000).unwrap();
        let _peer = accepted(&p.server);
        p.computer.stop();
        channel.set_read_timeout(Some(Duration::from_secs(2)));
        let mut buf = [0u8; 8];
        // The computer's end shutting down closes its connections, and that is told to the device.
        assert_eq!(channel.read(&mut buf).unwrap(), 0);
        p.device.stop();
        assert!(p.device.open(6000).is_err());
    }

    #[test]
    fn no_more_than_the_limit_can_be_open_at_once() {
        let mut p = pair();
        let held: Vec<_> = (0..MAX_CHANNELS)
            .map(|_| p.device.open(6000).unwrap())
            .collect();
        assert!(p.device.open(6000).is_err());
        drop(held);
        p.device.stop();
        p.computer.stop();
    }
}
