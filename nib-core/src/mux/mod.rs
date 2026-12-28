//! The multiplexer shared by every transport that reaches the Nib app over a single link.
//!
//! The app listens on loopback ports of its own and every connection it accepts becomes a
//! channel on the link; this side dials the matching local port for each one. The video and
//! input servers therefore work the same whatever carries the bytes.
//! Both the USB accessory pipe and the Wi-Fi TLS stream feed a [`Mux`].
//!
//! [`Mux`] is the computer's end. [`DeviceMux`] is the device's, for a program that is the display.
//!
//! [`frame`] is what goes over the link and [`congestion`] is how far behind it is.

mod congestion;
mod device;
mod frame;

pub use congestion::{Congestion, SharedCongestion};
pub use device::{Channel, DeviceMux, Greeting};
pub use frame::{Decoder, DeviceHello, Frame, HEADER};

use crate::auth::Token;
use crate::sync::lock;
use congestion::Backlog;
use frame::KIND_DATA;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

#[cfg(test)]
use congestion::MAX_QUEUED;

/// Largest transfer handed to the link in one go.
pub const CHUNK: usize = 16 * 1024;
/// Connections the app may have open at once: video, input, sound, microphone, camera and
/// clipboard, with room for the microphone and the camera each trying again while they are off
/// and for a reconnect. A device that opens more is misbehaving and would otherwise cost a thread
/// each.
pub const MAX_CHANNELS: usize = 12;

type Channels = Arc<Mutex<HashMap<u32, TcpStream>>>;

/// A running multiplexer: the threads that move bytes between the link and the local ports.
pub struct Mux {
    stop: Arc<AtomicBool>,
    channels: Channels,
    threads: Vec<JoinHandle<()>>,
    backlog: Arc<Backlog>,
}

/// What the thread reading the link works with: the connections to the local ports, and
/// everything it needs to open, feed and close them.
struct Reader {
    stop: Arc<AtomicBool>,
    channels: Channels,
    backlog: Arc<Backlog>,
    to_link: Sender<Vec<u8>>,
    hello: Sender<DeviceHello>,
    ports: HashMap<u16, u16>,
    token: Token,
    /// The threads copying a local port to the link, one per connection.
    copiers: Vec<JoinHandle<()>>,
}

impl Reader {
    fn handle(&mut self, frame: Frame) {
        match frame {
            Frame::Hello(payload) => {
                if let Some(hello) = DeviceHello::parse(&payload) {
                    let _ = self.hello.send(hello);
                }
            }
            Frame::Open { channel, port } => self.open(channel, port),
            Frame::Data { channel, payload } => self.deliver(channel, &payload),
            Frame::Close { channel } => {
                if let Some(stream) = lock(&self.channels).remove(&channel) {
                    let _ = stream.shutdown(Shutdown::Both);
                }
            }
        }
    }

    fn refuse(&self, channel: u32) {
        let _ = self.to_link.send(Frame::Close { channel }.encode());
    }

    /// Connects the device's new connection to the local port it asks for, or refuses it.
    fn open(&mut self, channel: u32, port: u16) {
        {
            let open = lock(&self.channels);
            if open.contains_key(&channel) {
                return;
            }
            if open.len() >= MAX_CHANNELS {
                tracing::warn!("Too many open connections; refusing one");
                drop(open);
                return self.refuse(channel);
            }
        }
        let target = self.ports.get(&port).copied();
        let stream = target.and_then(|p| TcpStream::connect(("127.0.0.1", p)).ok());
        let Some(mut stream) = stream else {
            return self.refuse(channel);
        };
        let _ = stream.set_nodelay(true);
        if self.token.present(&mut stream).is_err() {
            return self.refuse(channel);
        }
        let Ok(input) = stream.try_clone() else {
            return;
        };
        lock(&self.channels).insert(channel, stream);
        self.copiers.push(self.copy_to_link(channel, input));
    }

    /// Starts the thread that sends what a local port says to the device, until either side
    /// hangs up.
    fn copy_to_link(&self, channel: u32, mut input: TcpStream) -> JoinHandle<()> {
        let tx = self.to_link.clone();
        let table = self.channels.clone();
        let backlog = self.backlog.clone();
        let stop = self.stop.clone();
        thread::spawn(move || {
            let mut buf = vec![0u8; CHUNK - HEADER];
            loop {
                // Not reading is what slows the sender down: the local port fills up and its
                // writes wait.
                backlog.wait_for_room(&stop);
                let Ok(n) = input.read(&mut buf) else {
                    break;
                };
                if n == 0 {
                    break;
                }
                let data = Frame::Data {
                    channel,
                    payload: buf[..n].to_vec(),
                }
                .encode();
                backlog.add(data.len());
                if tx.send(data).is_err() {
                    return;
                }
            }
            if lock(&table).remove(&channel).is_some() {
                let _ = tx.send(Frame::Close { channel }.encode());
            }
        })
    }

    /// Hands what the device sent to the local port its connection is attached to.
    fn deliver(&self, channel: u32, payload: &[u8]) {
        let stream = lock(&self.channels)
            .get(&channel)
            .and_then(|s| s.try_clone().ok());
        if let Some(mut stream) = stream {
            if stream.write_all(payload).is_err() {
                lock(&self.channels).remove(&channel);
                self.refuse(channel);
            }
        }
    }

    /// The link is gone: closes every connection and waits for the threads copying them.
    fn finish(self) {
        self.stop.store(true, Ordering::Relaxed);
        for (_, stream) in lock(&self.channels).drain() {
            let _ = stream.shutdown(Shutdown::Both);
        }
        drop(self.to_link);
        for handle in self.copiers {
            let _ = handle.join();
        }
    }
}

impl Mux {
    /// Starts moving bytes. `write` sends bytes down the link; `read_loop` feeds every piece
    /// that arrives to the callback until the flag is set or the link ends. `ports` maps each of
    /// the app's ports to the local one that serves it; anything else is refused. The receiver
    /// yields the device's hello when it arrives. Every connection to a local port starts with
    /// `token`, which is what tells those servers the connection is this one's and not another
    /// program's.
    pub fn start<W, R>(
        write: W,
        read_loop: R,
        ports: HashMap<u16, u16>,
        token: Token,
    ) -> (Self, Receiver<DeviceHello>)
    where
        W: Fn(&[u8]) -> std::io::Result<()> + Send + 'static,
        R: FnOnce(&AtomicBool, &mut dyn FnMut(&[u8])) -> std::io::Result<()> + Send + 'static,
    {
        let stop = Arc::new(AtomicBool::new(false));
        let channels: Channels = Arc::default();
        let (to_link, frames_rx) = mpsc::channel::<Vec<u8>>();
        let (hello_tx, hello_rx) = mpsc::channel::<DeviceHello>();
        let backlog = Arc::new(Backlog::default());

        let writer = spawn_writer(write, frames_rx, stop.clone(), backlog.clone());

        let mut reader = Reader {
            stop: stop.clone(),
            channels: channels.clone(),
            backlog: backlog.clone(),
            to_link,
            hello: hello_tx,
            ports,
            token,
            copiers: Vec::new(),
        };
        let reading = thread::spawn(move || {
            let mut decoder = Decoder::default();
            let stop = reader.stop.clone();
            let result = read_loop(&stop, &mut |bytes| {
                let Some(frames) = decoder.push(bytes) else {
                    tracing::error!("Malformed data from the device; closing the link");
                    stop.store(true, Ordering::Relaxed);
                    return;
                };
                for frame in frames {
                    reader.handle(frame);
                }
            });
            if let Err(e) = result {
                tracing::info!("Link closed: {e}");
            }
            reader.finish();
        });

        (
            Mux {
                stop,
                channels,
                threads: vec![writer, reading],
                backlog,
            },
            hello_rx,
        )
    }

    /// Tells whether the link is behind.
    pub fn congestion(&self) -> Congestion {
        Congestion::of(self.backlog.clone())
    }

    /// How many bytes of data are waiting for the link.
    #[cfg(test)]
    fn queued(&self) -> usize {
        *lock(&self.backlog.queued)
    }

    /// Whether the link is still up.
    pub fn is_alive(&self) -> bool {
        !self.stop.load(Ordering::Relaxed)
    }

    /// Closes every connection and joins the threads. Returns whether it was still running.
    pub fn stop(&mut self) -> bool {
        self.stop.store(true, Ordering::Relaxed);
        // Wake the connections waiting for room on the link so they notice at once.
        self.backlog.drained.notify_all();
        for (_, stream) in lock(&self.channels).drain() {
            let _ = stream.shutdown(Shutdown::Both);
        }
        let was_running = !self.threads.is_empty();
        for handle in self.threads.drain(..) {
            let _ = handle.join();
        }
        was_running
    }
}

impl Drop for Mux {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Starts the thread that writes the frames to the link, one at a time, and frees the room each
/// data frame took in the backlog once it is written.
fn spawn_writer<W>(
    write: W,
    frames: Receiver<Vec<u8>>,
    stop: Arc<AtomicBool>,
    backlog: Arc<Backlog>,
) -> JoinHandle<()>
where
    W: Fn(&[u8]) -> std::io::Result<()> + Send + 'static,
{
    thread::spawn(move || {
        for bytes in frames {
            let result = write(&bytes);
            if bytes.first() == Some(&KIND_DATA) {
                backlog.remove(bytes.len());
            }
            if result.is_err() {
                stop.store(true, Ordering::Relaxed);
                break;
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_token() -> Token {
        Token::from_bytes([9; crate::auth::TOKEN_LEN])
    }

    /// Takes the connection the multiplexer dialled, checking it starts with the token.
    fn accept_peer(listener: &TcpListener) -> TcpStream {
        let (mut peer, _) = listener.accept().unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut token = [0u8; crate::auth::TOKEN_LEN];
        peer.read_exact(&mut token).unwrap();
        assert_eq!(&token, test_token().as_bytes());
        peer
    }

    use std::net::TcpListener;
    use std::time::Duration;

    /// Runs a multiplexer whose link is the given frames in, and whatever it writes out.
    fn run(frames: Vec<Frame>, ports: HashMap<u16, u16>) -> (Mux, Receiver<Vec<u8>>) {
        let (out_tx, out_rx) = mpsc::channel::<Vec<u8>>();
        let (mux, _hello) = Mux::start(
            move |bytes: &[u8]| out_tx.send(bytes.to_vec()).map_err(std::io::Error::other),
            move |stop, on_data| {
                for frame in &frames {
                    on_data(&frame.encode());
                }
                while !stop.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(5));
                }
                Ok(())
            },
            ports,
            test_token(),
        );
        (mux, out_rx)
    }

    fn frames_written(rx: &Receiver<Vec<u8>>, count: usize) -> Vec<Frame> {
        let mut decoder = Decoder::default();
        let mut got = Vec::new();
        while got.len() < count {
            let bytes = rx
                .recv_timeout(Duration::from_secs(2))
                .expect("a frame was written");
            got.extend(decoder.push(&bytes).unwrap());
        }
        got
    }

    #[test]
    fn a_port_that_is_not_mapped_is_refused() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let local = listener.local_addr().unwrap().port();
        let (mut mux, rx) = run(
            vec![
                Frame::Open {
                    channel: 1,
                    port: 7777,
                },
                Frame::Open {
                    channel: 2,
                    port: 6000,
                },
            ],
            HashMap::from([(6000, local)]),
        );
        // The unknown port is closed straight away; the known one is dialled.
        assert_eq!(frames_written(&rx, 1), vec![Frame::Close { channel: 1 }]);
        assert!(listener.accept().is_ok());
        mux.stop();
    }

    #[test]
    fn more_connections_than_the_limit_are_refused() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let local = listener.local_addr().unwrap().port();
        let opens = (0..=MAX_CHANNELS as u32)
            .map(|channel| Frame::Open {
                channel,
                port: 6000,
            })
            .collect();
        let (mut mux, rx) = run(opens, HashMap::from([(6000, local)]));
        let mut held = Vec::new();
        for _ in 0..MAX_CHANNELS {
            held.push(listener.accept().unwrap());
        }
        assert_eq!(
            frames_written(&rx, 1),
            vec![Frame::Close {
                channel: MAX_CHANNELS as u32
            }]
        );
        mux.stop();
    }

    #[test]
    fn opening_a_channel_twice_does_not_replace_the_first() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let local = listener.local_addr().unwrap().port();
        let open = || Frame::Open {
            channel: 5,
            port: 6000,
        };
        let (mut mux, _rx) = run(vec![open(), open()], HashMap::from([(6000, local)]));
        let _first = listener.accept().unwrap();
        listener.set_nonblocking(true).unwrap();
        thread::sleep(Duration::from_millis(200));
        assert!(listener.accept().is_err(), "a second connection was made");
        mux.stop();
    }

    #[test]
    fn data_from_a_local_port_travels_back_on_its_channel() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let local = listener.local_addr().unwrap().port();
        let (mut mux, rx) = run(
            vec![Frame::Open {
                channel: 3,
                port: 6000,
            }],
            HashMap::from([(6000, local)]),
        );
        let mut peer = accept_peer(&listener);
        peer.write_all(b"hello").unwrap();
        assert_eq!(
            frames_written(&rx, 1),
            vec![Frame::Data {
                channel: 3,
                payload: b"hello".to_vec()
            }]
        );
        mux.stop();
    }
    /// A multiplexer whose link can be fed after it has started, and that reports the hello.
    struct Live {
        mux: Mux,
        to_mux: mpsc::Sender<Vec<u8>>,
        written: Receiver<Vec<u8>>,
        hello: Receiver<DeviceHello>,
    }

    impl Live {
        fn start(ports: HashMap<u16, u16>) -> Self {
            let (out_tx, written) = mpsc::channel::<Vec<u8>>();
            let (to_mux, incoming) = mpsc::channel::<Vec<u8>>();
            let (mux, hello) = Mux::start(
                move |bytes: &[u8]| out_tx.send(bytes.to_vec()).map_err(std::io::Error::other),
                move |stop, on_data| {
                    while !stop.load(Ordering::Relaxed) {
                        match incoming.recv_timeout(Duration::from_millis(5)) {
                            Ok(bytes) => on_data(&bytes),
                            Err(mpsc::RecvTimeoutError::Timeout) => {}
                            // The device end of the link went away.
                            Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        }
                    }
                    Ok(())
                },
                ports,
                test_token(),
            );
            Live {
                mux,
                to_mux,
                written,
                hello,
            }
        }

        fn send(&self, frame: Frame) {
            self.to_mux.send(frame.encode()).unwrap();
        }
    }

    /// Opens `channel` towards a fresh local listener and returns the accepted local end.
    fn open_channel(live: &Live, listener: &TcpListener, channel: u32) -> TcpStream {
        live.send(Frame::Open {
            channel,
            port: 6000,
        });
        accept_peer(listener)
    }

    fn listener() -> (TcpListener, HashMap<u16, u16>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let local = listener.local_addr().unwrap().port();
        (listener, HashMap::from([(6000, local)]))
    }

    #[test]
    fn data_from_the_device_reaches_the_local_port() {
        let (listener, ports) = listener();
        let mut live = Live::start(ports);
        let mut peer = open_channel(&live, &listener, 1);
        live.send(Frame::Data {
            channel: 1,
            payload: b"touch".to_vec(),
        });
        let mut got = [0u8; 5];
        peer.read_exact(&mut got).unwrap();
        assert_eq!(&got, b"touch");
        live.mux.stop();
    }

    #[test]
    fn channels_do_not_mix_their_data() {
        let (listener, ports) = listener();
        let mut live = Live::start(ports);
        let mut first = open_channel(&live, &listener, 1);
        let mut second = open_channel(&live, &listener, 2);
        live.send(Frame::Data {
            channel: 2,
            payload: b"two".to_vec(),
        });
        live.send(Frame::Data {
            channel: 1,
            payload: b"one".to_vec(),
        });
        let mut got = [0u8; 3];
        first.read_exact(&mut got).unwrap();
        assert_eq!(&got, b"one");
        second.read_exact(&mut got).unwrap();
        assert_eq!(&got, b"two");
        live.mux.stop();
    }

    #[test]
    fn the_device_closing_a_channel_closes_the_local_connection() {
        let (listener, ports) = listener();
        let mut live = Live::start(ports);
        let mut peer = open_channel(&live, &listener, 1);
        live.send(Frame::Close { channel: 1 });
        let mut buf = [0u8; 1];
        assert_eq!(peer.read(&mut buf).unwrap(), 0, "expected end of stream");
        live.mux.stop();
    }

    #[test]
    fn the_local_port_hanging_up_tells_the_device() {
        let (listener, ports) = listener();
        let mut live = Live::start(ports);
        let peer = open_channel(&live, &listener, 4);
        drop(peer);
        assert_eq!(
            frames_written(&live.written, 1),
            vec![Frame::Close { channel: 4 }]
        );
        live.mux.stop();
    }

    #[test]
    fn a_large_write_arrives_whole_and_in_order() {
        let (listener, ports) = listener();
        let mut live = Live::start(ports);
        let mut peer = open_channel(&live, &listener, 1);
        let data: Vec<u8> = (0..CHUNK * 5).map(|i| (i % 251) as u8).collect();
        peer.write_all(&data).unwrap();
        let mut got = Vec::new();
        let mut decoder = Decoder::default();
        while got.len() < data.len() {
            let bytes = live
                .written
                .recv_timeout(Duration::from_secs(2))
                .expect("more data");
            for frame in decoder.push(&bytes).unwrap() {
                match frame {
                    Frame::Data {
                        channel: 1,
                        payload,
                    } => {
                        assert!(payload.len() <= CHUNK - HEADER);
                        got.extend(payload);
                    }
                    other => panic!("unexpected frame {other:?}"),
                }
            }
        }
        assert_eq!(got, data);
        live.mux.stop();
    }

    #[test]
    fn the_hello_reaches_the_receiver_even_when_split() {
        let (_listener, ports) = listener();
        let mut live = Live::start(ports);
        let wire = Frame::Hello(b"name=Pad\ntablet=1\nwidth=1200\nheight=1920\n".to_vec()).encode();
        let (a, b) = wire.split_at(wire.len() / 2);
        live.to_mux.send(a.to_vec()).unwrap();
        live.to_mux.send(b.to_vec()).unwrap();
        let hello = live.hello.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(hello.name, "Pad");
        assert!(hello.is_tablet);
        assert_eq!((hello.width, hello.height), (1200, 1920));
        live.mux.stop();
    }

    #[test]
    fn corrupt_data_takes_the_link_down_and_closes_the_connections() {
        let (listener, ports) = listener();
        let live = Live::start(ports);
        let mut peer = open_channel(&live, &listener, 1);
        // A frame kind that does not exist.
        live.to_mux.send(vec![99, 0, 0, 0, 0, 0, 0, 0, 0]).unwrap();
        let mut buf = [0u8; 1];
        assert_eq!(peer.read(&mut buf).unwrap(), 0);
        assert!(!live.mux.is_alive());
    }

    #[test]
    fn the_link_ending_closes_every_local_connection() {
        let (listener, ports) = listener();
        let live = Live::start(ports);
        let mut first = open_channel(&live, &listener, 1);
        let mut second = open_channel(&live, &listener, 2);
        let Live { mux, to_mux, .. } = live;
        drop(to_mux);
        let mut buf = [0u8; 1];
        assert_eq!(first.read(&mut buf).unwrap(), 0);
        assert_eq!(second.read(&mut buf).unwrap(), 0);
        assert!(!mux.is_alive());
    }

    #[test]
    fn a_failing_link_write_stops_the_multiplexer() {
        let (mut mux, _hello) = Mux::start(
            |_: &[u8]| Err(std::io::Error::other("link down")),
            |stop, on_data| {
                // An unmapped port makes the multiplexer answer with a Close, which cannot be
                // written.
                on_data(
                    &Frame::Open {
                        channel: 1,
                        port: 7777,
                    }
                    .encode(),
                );
                while !stop.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(5));
                }
                Ok(())
            },
            HashMap::new(),
            test_token(),
        );
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while mux.is_alive() && std::time::Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(!mux.is_alive(), "the link stayed up after a failed write");
        mux.stop();
    }
    /// A link that takes `gate` before every write, so the test decides how fast it is.
    fn slow_link(
        ports: HashMap<u16, u16>,
    ) -> (Mux, mpsc::Sender<()>, Arc<std::sync::atomic::AtomicUsize>) {
        let (gate, gate_rx) = mpsc::channel::<()>();
        let written = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = written.clone();
        let gate_rx = Mutex::new(gate_rx);
        let (mux, _hello) = Mux::start(
            move |bytes: &[u8]| {
                // Waits for a token, or for the test to end (the sender is dropped).
                let _ = lock(&gate_rx).recv();
                counted.fetch_add(bytes.len(), Ordering::SeqCst);
                Ok(())
            },
            |stop, on_data| {
                on_data(
                    &Frame::Open {
                        channel: 1,
                        port: 6000,
                    }
                    .encode(),
                );
                while !stop.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(5));
                }
                Ok(())
            },
            ports,
            test_token(),
        );
        (mux, gate, written)
    }

    #[test]
    fn a_slow_link_does_not_let_the_backlog_grow_without_limit() {
        let (listener, ports) = listener();
        let (mut mux, gate, _written) = slow_link(ports);
        let mut peer = accept_peer(&listener);
        peer.set_write_timeout(Some(Duration::from_millis(200)))
            .unwrap();
        // Keep sending for as long as the multiplexer takes it. The link writes nothing, so
        // once the limit is reached it stops reading and the local socket fills up and refuses.
        let chunk = vec![7u8; CHUNK];
        let mut refused = false;
        for _ in 0..4096 {
            if peer.write_all(&chunk).is_err() {
                refused = true;
                break;
            }
        }
        assert!(
            refused,
            "the multiplexer kept taking data from a stalled link"
        );
        assert!(
            mux.queued() < MAX_QUEUED + CHUNK,
            "queued {} bytes",
            mux.queued()
        );
        drop(gate);
        mux.stop();
    }

    #[test]
    fn the_backlog_drains_when_the_link_catches_up() {
        let (listener, ports) = listener();
        let (mut mux, gate, written) = slow_link(ports);
        let mut peer = accept_peer(&listener);
        peer.write_all(&vec![1u8; CHUNK * 4]).unwrap();
        for _ in 0..16 {
            gate.send(()).unwrap();
        }
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while written.load(Ordering::SeqCst) < CHUNK * 4 && std::time::Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(written.load(Ordering::SeqCst) >= CHUNK * 4);
        assert_eq!(mux.queued(), 0);
        drop(gate);
        mux.stop();
    }

    #[test]
    fn a_close_still_goes_out_while_the_backlog_is_full() {
        let (listener, ports) = listener();
        let (mut mux, gate, written) = slow_link(ports);
        let mut peer = accept_peer(&listener);
        peer.set_write_timeout(Some(Duration::from_millis(200)))
            .unwrap();
        let chunk = vec![7u8; CHUNK];
        while peer.write_all(&chunk).is_ok() {}
        // The local port hangs up; the Close must reach the writer's queue even though the
        // data queue is full, which a blocking send would not allow.
        let before = written.load(Ordering::SeqCst);
        drop(peer);
        for _ in 0..4096 {
            let _ = gate.send(());
        }
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while written.load(Ordering::SeqCst) == before && std::time::Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(written.load(Ordering::SeqCst) > before);
        drop(gate);
        mux.stop();
    }
    #[test]
    fn the_link_is_reported_behind_when_data_piles_up_and_not_after() {
        let (listener, ports) = listener();
        let (mut mux, gate, _written) = slow_link(ports);
        let congestion = mux.congestion();
        assert!(!congestion.is_congested());
        let mut peer = accept_peer(&listener);
        peer.set_write_timeout(Some(Duration::from_millis(200)))
            .unwrap();
        let chunk = vec![7u8; CHUNK];
        while peer.write_all(&chunk).is_ok() {}
        assert!(congestion.is_congested(), "queued {}", mux.queued());
        // Let the link catch up.
        for _ in 0..4096 {
            let _ = gate.send(());
        }
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while congestion.is_congested() && std::time::Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(!congestion.is_congested());
        drop(gate);
        mux.stop();
    }
}
