//! The multiplexer shared by every transport that reaches the Nib app over a single link.
//!
//! The app listens on loopback ports of its own and every connection it accepts becomes a
//! channel on the link; this side dials the matching local port for each one. The video and
//! input servers therefore work the same whatever carries the bytes.
//! Both the USB accessory pipe and the Wi-Fi TLS stream feed a [`Mux`].

use crate::daemon::auth::Token;
use crate::daemon::sync::lock;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

/// Largest transfer handed to the link in one go.
pub const CHUNK: usize = 16 * 1024;
pub const MAX_PAYLOAD: usize = 1 << 20;
/// Connections the app may have open at once: video, input and sound, with room for a reconnect. A
/// device that opens more is misbehaving and would otherwise cost a thread each.
pub const MAX_CHANNELS: usize = 8;

/// Most bytes of data waiting for the link before the connections feeding it are made to wait.
/// Without a limit a link slower than the video (a busy Wi-Fi) lets the backlog, and with it the
/// delay, grow without end.
pub const MAX_QUEUED: usize = 512 * 1024;

/// How much is waiting to be written to the link, and a way to wait for it to shrink.
///
/// Only data is counted. Control frames (`Close`) are never held back: the thread reading the
/// link sends them, and if it waited on a full queue while the device waited on us, neither
/// would ever move again.
#[derive(Default)]
struct Backlog {
    queued: Mutex<usize>,
    drained: Condvar,
}

impl Backlog {
    fn add(&self, bytes: usize) {
        *lock(&self.queued) += bytes;
    }

    fn remove(&self, bytes: usize) {
        let mut queued = lock(&self.queued);
        *queued = queued.saturating_sub(bytes);
        self.drained.notify_all();
    }

    /// Waits until less than [`MAX_QUEUED`] is waiting, or `stop` is set.
    fn wait_for_room(&self, stop: &AtomicBool) {
        let mut queued = lock(&self.queued);
        while *queued >= MAX_QUEUED && !stop.load(Ordering::Relaxed) {
            queued = self
                .drained
                .wait_timeout(queued, std::time::Duration::from_millis(50))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
}

/// How much waiting for the link counts as the link being behind: the video should drop frames
/// from here, well before the limit makes the local ports stop being read.
const CONGESTED_AT: usize = MAX_QUEUED / 2;

/// Whether the link is behind, for whoever produces data that is worth nothing late.
#[derive(Clone)]
pub struct Congestion(Arc<Backlog>);

impl Congestion {
    pub fn is_congested(&self) -> bool {
        *lock(&self.0.queued) >= CONGESTED_AT
    }
}

/// The congestion of whichever link the stream has now. The video keeps running while the link
/// is replaced by a new one, so what it asks about the link has to follow the change. With no
/// link there is nothing waiting for it, so it is not behind.
#[derive(Clone, Default)]
pub struct SharedCongestion(Arc<std::sync::Mutex<Option<Congestion>>>);

impl SharedCongestion {
    /// Follows a new link, or none.
    pub fn follow(&self, link: Option<Congestion>) {
        *lock(&self.0) = link;
    }

    pub fn is_congested(&self) -> bool {
        lock(&self.0).as_ref().is_some_and(Congestion::is_congested)
    }
}

/// What one end tells the other, in order, on the single pipe all connections share.
#[derive(Debug, PartialEq, Eq)]
pub enum Frame {
    /// Device to host, once: what the host needs to know about the device (`key=value` lines).
    Hello(Vec<u8>),
    /// Device to host: a connection was accepted on one of the app's ports.
    Open {
        channel: u32,
        port: u16,
    },
    Data {
        channel: u32,
        payload: Vec<u8>,
    },
    Close {
        channel: u32,
    },
}

pub const HEADER: usize = 9;

/// The kind byte of a data frame on the wire.
const KIND_DATA: u8 = 3;

pub fn encode(frame: &Frame) -> Vec<u8> {
    let (kind, channel, payload): (u8, u32, Vec<u8>) = match frame {
        Frame::Hello(p) => (1, 0, p.clone()),
        Frame::Open { channel, port } => (2, *channel, port.to_le_bytes().to_vec()),
        Frame::Data { channel, payload } => (KIND_DATA, *channel, payload.clone()),
        Frame::Close { channel } => (4, *channel, Vec::new()),
    };
    let mut out = Vec::with_capacity(HEADER + payload.len());
    out.push(kind);
    out.extend_from_slice(&channel.to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(&payload);
    out
}

/// Reassembles frames from the arbitrary pieces a USB transfer delivers.
#[derive(Default)]
pub struct Decoder {
    pending: Vec<u8>,
}

impl Decoder {
    /// Adds received bytes and returns every frame now complete, or `None` if the stream is
    /// malformed.
    pub fn push(&mut self, bytes: &[u8]) -> Option<Vec<Frame>> {
        self.pending.extend_from_slice(bytes);
        let mut frames = Vec::new();
        let mut at = 0;
        while self.pending.len() - at >= HEADER {
            let header = &self.pending[at..at + HEADER];
            let channel = u32::from_le_bytes(header[1..5].try_into().ok()?);
            let len = u32::from_le_bytes(header[5..9].try_into().ok()?) as usize;
            if len > MAX_PAYLOAD {
                return None;
            }
            if self.pending.len() - at < HEADER + len {
                break;
            }
            let payload = self.pending[at + HEADER..at + HEADER + len].to_vec();
            frames.push(match header[0] {
                1 => Frame::Hello(payload),
                2 => Frame::Open {
                    channel,
                    port: u16::from_le_bytes(payload.get(..2)?.try_into().ok()?),
                },
                3 => Frame::Data { channel, payload },
                4 => Frame::Close { channel },
                _ => return None,
            });
            at += HEADER + len;
        }
        self.pending.drain(..at);
        Some(frames)
    }
}

/// What the app reports about its device when the pipe opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceHello {
    pub name: String,
    pub is_tablet: bool,
    pub width: u32,
    pub height: u32,
    /// The start of the device's Wi-Fi fingerprint, the same `id` it announces on the network,
    /// so the computer can tell that a cable and a Wi-Fi entry are one device. Only for grouping
    /// entries: it is never what makes a device trusted. Absent from older apps.
    pub id: Option<String>,
}

pub fn parse_hello(payload: &[u8]) -> Option<DeviceHello> {
    let text = String::from_utf8_lossy(payload);
    let value = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
            .map(str::trim)
    };
    let (width, height) = (
        value("width")?.parse().ok()?,
        value("height")?.parse().ok()?,
    );
    Some(DeviceHello {
        name: value("name").unwrap_or_default().to_string(),
        is_tablet: value("tablet") == Some("1"),
        width,
        height,
        id: value("id")
            .filter(|id| id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()))
            .map(str::to_ascii_lowercase),
    })
}

// --- the multiplexer ----------------------------------------------------------------------

type Channels = Arc<Mutex<HashMap<u32, TcpStream>>>;

/// A running multiplexer: the threads that move bytes between the link and the local ports.
pub struct Mux {
    stop: Arc<AtomicBool>,
    channels: Channels,
    threads: Vec<JoinHandle<()>>,
    backlog: Arc<Backlog>,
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
        let (frames_tx, frames_rx) = mpsc::channel::<Vec<u8>>();
        let (hello_tx, hello_rx) = mpsc::channel::<DeviceHello>();
        let backlog = Arc::new(Backlog::default());
        let mut threads = Vec::new();

        let writer_stop = stop.clone();
        let writer_backlog = backlog.clone();
        threads.push(thread::spawn(move || {
            for bytes in frames_rx {
                let result = write(&bytes);
                if bytes.first() == Some(&KIND_DATA) {
                    writer_backlog.remove(bytes.len());
                }
                if result.is_err() {
                    writer_stop.store(true, Ordering::Relaxed);
                    break;
                }
            }
        }));

        let reader_stop = stop.clone();
        let reader_channels = channels.clone();
        let reader_backlog = backlog.clone();
        threads.push(thread::spawn(move || {
            let mut decoder = Decoder::default();
            let mut readers: Vec<JoinHandle<()>> = Vec::new();
            let result = read_loop(&reader_stop, &mut |bytes| {
                let Some(frames) = decoder.push(bytes) else {
                    tracing::error!("Malformed data from the device; closing the link");
                    reader_stop.store(true, Ordering::Relaxed);
                    return;
                };
                for frame in frames {
                    match frame {
                        Frame::Hello(payload) => {
                            if let Some(hello) = parse_hello(&payload) {
                                let _ = hello_tx.send(hello);
                            }
                        }
                        Frame::Open { channel, port } => {
                            {
                                let open = lock(&reader_channels);
                                if open.contains_key(&channel) {
                                    continue;
                                }
                                if open.len() >= MAX_CHANNELS {
                                    tracing::warn!("Too many open connections; refusing one");
                                    let _ = frames_tx.send(encode(&Frame::Close { channel }));
                                    continue;
                                }
                            }
                            let target = ports.get(&port).copied();
                            let stream =
                                target.and_then(|p| TcpStream::connect(("127.0.0.1", p)).ok());
                            let Some(stream) = stream else {
                                let _ = frames_tx.send(encode(&Frame::Close { channel }));
                                continue;
                            };
                            let mut stream = stream;
                            let _ = stream.set_nodelay(true);
                            if token.present(&mut stream).is_err() {
                                let _ = frames_tx.send(encode(&Frame::Close { channel }));
                                continue;
                            }
                            let Ok(mut input) = stream.try_clone() else {
                                continue;
                            };
                            lock(&reader_channels).insert(channel, stream);
                            let tx = frames_tx.clone();
                            let table = reader_channels.clone();
                            let backlog = reader_backlog.clone();
                            let stop = reader_stop.clone();
                            readers.push(thread::spawn(move || {
                                let mut buf = vec![0u8; CHUNK - HEADER];
                                loop {
                                    // Not reading is what slows the sender down: the local port
                                    // fills up and its writes wait.
                                    backlog.wait_for_room(&stop);
                                    let Ok(n) = input.read(&mut buf) else {
                                        break;
                                    };
                                    if n == 0 {
                                        break;
                                    }
                                    let data = encode(&Frame::Data {
                                        channel,
                                        payload: buf[..n].to_vec(),
                                    });
                                    backlog.add(data.len());
                                    if tx.send(data).is_err() {
                                        return;
                                    }
                                }
                                if lock(&table).remove(&channel).is_some() {
                                    let _ = tx.send(encode(&Frame::Close { channel }));
                                }
                            }));
                        }
                        Frame::Data { channel, payload } => {
                            let stream = lock(&reader_channels)
                                .get(&channel)
                                .and_then(|s| s.try_clone().ok());
                            if let Some(mut stream) = stream {
                                if stream.write_all(&payload).is_err() {
                                    lock(&reader_channels).remove(&channel);
                                    let _ = frames_tx.send(encode(&Frame::Close { channel }));
                                }
                            }
                        }
                        Frame::Close { channel } => {
                            if let Some(stream) = lock(&reader_channels).remove(&channel) {
                                let _ = stream.shutdown(Shutdown::Both);
                            }
                        }
                    }
                }
            });
            if let Err(e) = result {
                tracing::info!("Link closed: {e}");
            }
            reader_stop.store(true, Ordering::Relaxed);
            for (_, stream) in lock(&reader_channels).drain() {
                let _ = stream.shutdown(Shutdown::Both);
            }
            drop(frames_tx);
            for handle in readers {
                let _ = handle.join();
            }
        }));

        (
            Mux {
                stop,
                channels,
                threads,
                backlog,
            },
            hello_rx,
        )
    }

    /// Tells whether the link is behind.
    pub fn congestion(&self) -> Congestion {
        Congestion(self.backlog.clone())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shared_congestion_follows_the_link_it_is_given() {
        let behind = Arc::new(Backlog::default());
        behind.add(MAX_QUEUED);
        let shared = SharedCongestion::default();
        // No link, nothing waiting for it.
        assert!(!shared.is_congested());
        shared.follow(Some(Congestion(behind.clone())));
        assert!(shared.is_congested());
        // The next link starts clear, whatever the old one was holding.
        shared.follow(Some(Congestion(Arc::new(Backlog::default()))));
        assert!(!shared.is_congested());
        shared.follow(Some(Congestion(behind)));
        shared.follow(None);
        assert!(!shared.is_congested());
    }

    fn test_token() -> Token {
        Token::from_bytes([9; crate::daemon::auth::TOKEN_LEN])
    }

    /// Takes the connection the multiplexer dialled, checking it starts with the token.
    fn accept_peer(listener: &TcpListener) -> TcpStream {
        let (mut peer, _) = listener.accept().unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut token = [0u8; crate::daemon::auth::TOKEN_LEN];
        peer.read_exact(&mut token).unwrap();
        assert_eq!(&token, test_token().as_bytes());
        peer
    }

    #[test]
    fn frames_survive_being_split_anywhere() {
        let frames = vec![
            Frame::Hello(b"width=2560\nheight=1600\n".to_vec()),
            Frame::Open {
                channel: 7,
                port: 6000,
            },
            Frame::Data {
                channel: 7,
                payload: vec![1, 2, 3, 4, 5],
            },
            Frame::Close { channel: 7 },
        ];
        let wire: Vec<u8> = frames.iter().flat_map(encode).collect();
        for cut in 0..wire.len() {
            let mut decoder = Decoder::default();
            let mut got = decoder.push(&wire[..cut]).unwrap();
            got.extend(decoder.push(&wire[cut..]).unwrap());
            assert_eq!(got, frames, "split at {cut}");
        }
    }

    #[test]
    fn a_corrupt_stream_is_rejected() {
        let mut decoder = Decoder::default();
        assert!(decoder.push(&[9, 0, 0, 0, 0, 0, 0, 0, 0]).is_none());
        let mut huge = vec![3, 0, 0, 0, 0];
        huge.extend_from_slice(&(MAX_PAYLOAD as u32 + 1).to_le_bytes());
        assert!(Decoder::default().push(&huge).is_none());
    }

    #[test]
    fn hello_reads_the_device_details() {
        let hello = parse_hello(b"name=Redmi Pad 2 Pro\ntablet=1\nwidth=2560\nheight=1600\n");
        assert_eq!(
            hello,
            Some(DeviceHello {
                name: "Redmi Pad 2 Pro".into(),
                is_tablet: true,
                width: 2560,
                height: 1600,
                id: None,
            })
        );
        assert_eq!(parse_hello(b"name=Phone\n"), None);
    }

    #[test]
    fn hello_carries_the_device_id_only_if_well_formed() {
        let with = |id: &str| {
            parse_hello(format!("name=P\nwidth=1\nheight=2\nid={id}\n").as_bytes())
                .unwrap()
                .id
        };
        assert_eq!(with("0123456789ABCDEF"), Some("0123456789abcdef".into()));
        assert_eq!(with("0123"), None);
        assert_eq!(with("zzzzzzzzzzzzzzzz"), None);
        assert_eq!(with(""), None);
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
                    on_data(&encode(frame));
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
            self.to_mux.send(encode(&frame)).unwrap();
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
        let wire = encode(&Frame::Hello(
            b"name=Pad\ntablet=1\nwidth=1200\nheight=1920\n".to_vec(),
        ));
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
                on_data(&encode(&Frame::Open {
                    channel: 1,
                    port: 7777,
                }));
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
                on_data(&encode(&Frame::Open {
                    channel: 1,
                    port: 6000,
                }));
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
