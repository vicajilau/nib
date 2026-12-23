//! The tablet as a microphone: a virtual sound input the user can pick in the system's sound
//! settings, fed with what the device's microphone hears.
//!
//! The input is a PipeWire node of class `Audio/Source` made by `pw-cat`, which plays raw 16-bit
//! mono samples at 48 kHz, read from its standard input, as the input's sound. Those come from the
//! app over a local TCP port the system picks, which the link carries. The node exists only while
//! the microphone is switched on, and the app only records while the computer is listening: it is
//! told so when it connects, and a connection made while the microphone is off is closed at once.

use crate::daemon::audio::quoted;
use crate::daemon::auth::{verify_then, Token};
use crate::daemon::sync::lock;
use crate::daemon::DaemonError;
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Sample rate and channel count of what is received. The app records exactly this.
pub const SAMPLE_RATE: u32 = 48_000;
pub const CHANNELS: u32 = 1;

/// What the app is sent when the computer is listening and it may start recording.
pub const LISTENING: u8 = 1;

/// The program that makes the input.
const PLAYER: &str = "pw-cat";

/// The name of the input node for the device with this key.
pub fn node_name(key: &str) -> String {
    format!("{}-mic", crate::daemon::audio::node_name(key))
}

/// The properties of the input node, as the player takes them. The `application.id` keeps each
/// device's remembered volume apart from the others', as for the output (see `audio`).
pub(crate) fn properties(node_name: &str, description: &str) -> String {
    format!(
        "media.class=Audio/Source node.name={name} node.description={} audio.position=[MONO] \
         application.id={name} device.icon-name={}",
        quoted(description),
        crate::daemon::audio::ICON,
        name = quoted(node_name),
    )
}

#[derive(Default)]
struct Shared {
    /// The app's connection, which what it records is read from.
    client: Mutex<Option<TcpStream>>,
    /// Where what it records goes: the player's standard input.
    sink: Mutex<Option<ChildStdin>>,
    /// Whether the input exists.
    on: AtomicBool,
}

/// Serves the tablet's microphone on a local port for as long as the stream lasts. The input is
/// made and removed with [`MicServer::enable`] and [`MicServer::disable`].
pub struct MicServer {
    port: u16,
    shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
    accept: Option<JoinHandle<()>>,
    player: Option<Child>,
}

impl MicServer {
    /// Opens a free local port, which stays the same until the server is dropped. Only a
    /// connection that starts with `token` is served.
    pub fn bind(token: Token) -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let shared = Arc::new(Shared::default());
        let stop = Arc::new(AtomicBool::new(false));

        let (accept_shared, accept_stop) = (shared.clone(), stop.clone());
        let accept = thread::spawn(move || {
            while !accept_stop.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) if accept_shared.on.load(Ordering::SeqCst) => {
                        let shared = accept_shared.clone();
                        verify_then(&token, stream, move |stream| listen_to(&shared, stream));
                    }
                    Ok(_) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(20));
                    }
                    Err(e) => {
                        tracing::warn!("Microphone listener error: {e}");
                        thread::sleep(Duration::from_millis(100));
                    }
                }
            }
        });

        Ok(Self {
            port,
            shared,
            stop,
            accept: Some(accept),
            player: None,
        })
    }

    /// The local port the microphone is served on.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Makes the input, named `description` in the sound settings, and starts listening to the
    /// app. Does nothing if it already exists.
    pub fn enable(&mut self, node_name: &str, description: &str) -> Result<(), DaemonError> {
        if self.player.is_some() {
            return Ok(());
        }
        let mut command = Command::new(PLAYER);
        command
            .arg("--playback")
            .args(["--raw", "--format", "s16"])
            .args(["--rate", &SAMPLE_RATE.to_string()])
            .args(["--channels", &CHANNELS.to_string()])
            .args(["--latency", "20ms"])
            .args(["-P", &properties(node_name, description)])
            .arg("-")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // The input must not outlive Nib, however Nib ends.
        // SAFETY: only `prctl` is called between fork and exec, which is async-signal-safe.
        unsafe {
            command.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
        let mut child = command.spawn().map_err(|e| {
            DaemonError::other(format!(
                "Couldn't start {PLAYER} (is the pipewire-bin package installed?): {e}"
            ))
        })?;
        let Some(stdin) = child.stdin.take() else {
            let _ = child.kill();
            return Err(DaemonError::other("No input to the audio player"));
        };
        // Nothing may wait on the player: while nobody records from the input it reads nothing,
        // and a full pipe would hold up everything that touches it, stopping the stream included.
        set_nonblocking(&stdin)?;
        *lock(&self.shared.sink) = Some(stdin);
        self.shared.on.store(true, Ordering::SeqCst);
        self.player = Some(child);
        tracing::info!("Microphone input {node_name} serves port {}", self.port);
        Ok(())
    }

    /// Removes the input and closes the connection to the app, which then stops recording.
    pub fn disable(&mut self) {
        self.shared.on.store(false, Ordering::SeqCst);
        if let Some(stream) = lock(&self.shared.client).take() {
            let _ = stream.shutdown(Shutdown::Both);
        }
        lock(&self.shared.sink).take();
        if let Some(mut child) = self.player.take() {
            let _ = child.kill();
            let _ = child.wait();
            tracing::info!("Microphone input removed");
        }
    }

    /// Stops the input and gives the port back.
    pub fn shutdown(&mut self) {
        self.disable();
        self.stop.store(true, Ordering::SeqCst);
        if let Some(accept) = self.accept.take() {
            let _ = accept.join();
        }
    }
}

impl Drop for MicServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Makes writing to `fd` fail with `WouldBlock` instead of waiting.
fn set_nonblocking(fd: &impl AsRawFd) -> Result<(), DaemonError> {
    let fd = fd.as_raw_fd();
    // SAFETY: `fd` is open for as long as the caller's reference to it lives.
    let ok = unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        flags >= 0 && libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) >= 0
    };
    if ok {
        Ok(())
    } else {
        Err(DaemonError::other(
            "Couldn't make the audio player's input non-blocking",
        ))
    }
}

/// Writes `data`, or what of it fits: sound nobody is taking is thrown away rather than waited
/// on, which also keeps old sound from piling up ahead of what is recorded later.
fn write_or_drop(sink: &mut impl Write, mut data: &[u8]) -> std::io::Result<()> {
    while !data.is_empty() {
        match sink.write(data) {
            Ok(0) => return Err(ErrorKind::WriteZero.into()),
            Ok(n) => data = &data[n..],
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(()),
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Tells the app it may record, and feeds what it sends to the input until it stops. A newer
/// connection takes over from an older one.
fn listen_to(shared: &Arc<Shared>, mut stream: TcpStream) {
    let _ = stream.set_nodelay(true);
    let Ok(mut reader) = stream.try_clone() else {
        return;
    };
    if stream.write_all(&[LISTENING]).is_err() {
        return;
    }
    if let Some(previous) = lock(&shared.client).replace(stream) {
        let _ = previous.shutdown(Shutdown::Both);
    }
    let shared = shared.clone();
    thread::spawn(move || {
        let mut chunk = [0u8; 4096];
        loop {
            match reader.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let mut sink = lock(&shared.sink);
                    let written = sink
                        .as_mut()
                        .is_some_and(|stdin| write_or_drop(stdin, &chunk[..n]).is_ok());
                    if !written {
                        break;
                    }
                }
            }
        }
        // Only forget the connection if it is still this one's.
        let mut client = lock(&shared.client);
        let ours = client
            .as_ref()
            .is_some_and(|c| c.peer_addr().ok() == reader.peer_addr().ok());
        if ours {
            *client = None;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_token() -> Token {
        Token::from_bytes([5; crate::daemon::auth::TOKEN_LEN])
    }

    /// Connects the way Nib's own link does: the token first.
    fn connect_with_token(port: u16) -> TcpStream {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        test_token().present(&mut stream).unwrap();
        stream
    }

    /// Waits for a connection to have been taken in, or not.
    fn served(server: &MicServer) -> bool {
        for _ in 0..40 {
            if lock(&server.shared.client).is_some() {
                return true;
            }
            thread::sleep(Duration::from_millis(25));
        }
        false
    }

    #[test]
    fn a_connection_without_the_token_is_not_served() {
        let server = MicServer::bind(test_token()).unwrap();
        server.shared.on.store(true, Ordering::SeqCst);
        let _stranger = TcpStream::connect(("127.0.0.1", server.port())).unwrap();
        assert!(!served(&server));
    }

    #[test]
    fn a_connection_with_the_wrong_token_is_not_served() {
        let server = MicServer::bind(test_token()).unwrap();
        server.shared.on.store(true, Ordering::SeqCst);
        let mut stranger = TcpStream::connect(("127.0.0.1", server.port())).unwrap();
        stranger
            .write_all(&[6; crate::daemon::auth::TOKEN_LEN])
            .unwrap();
        assert!(!served(&server));
    }

    #[test]
    fn a_connection_with_the_token_is_served() {
        let server = MicServer::bind(test_token()).unwrap();
        server.shared.on.store(true, Ordering::SeqCst);
        let _ours = connect_with_token(server.port());
        assert!(served(&server));
    }
    use std::time::Instant;

    #[test]
    fn a_full_pipe_drops_sound_instead_of_blocking() {
        let (_reader, mut writer) = std::io::pipe().unwrap();
        set_nonblocking(&writer).unwrap();
        let chunk = [0u8; 4096];
        let started = Instant::now();
        // Far more than a pipe holds, with nobody reading.
        for _ in 0..200 {
            write_or_drop(&mut writer, &chunk).unwrap();
        }
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    /// Stopping used to hang when the app was sending sound and nothing was recording from the
    /// input, because the player stopped reading and the pipe to it filled up.
    #[test]
    fn stopping_does_not_wait_on_sound_nobody_records() {
        let mut server = MicServer::bind(test_token()).unwrap();
        let name = format!("nib-test-idle-mic-{}", std::process::id());
        if server.enable(&name, "Nib idle test").is_err() {
            eprintln!("skipped: no PipeWire to make the input on");
            return;
        }
        let mut app = connect_with_token(server.port());
        app.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut byte = [0u8; 1];
        app.read_exact(&mut byte).unwrap();
        // About four seconds of sound, as fast as it will go.
        let chunk = [0u8; 1920];
        for _ in 0..200 {
            if app.write_all(&chunk).is_err() {
                break;
            }
        }
        thread::sleep(Duration::from_millis(300));
        let started = Instant::now();
        server.shutdown();
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn the_node_name_differs_from_the_speakers() {
        assert_eq!(node_name("usb:C10DD"), "nib-usb-c10dd-mic");
        assert_ne!(node_name("x"), crate::daemon::audio::node_name("x"));
    }

    #[test]
    fn the_properties_make_a_mono_input() {
        let line = properties("nib-x-mic", "Nib \u{2013} Tab\" node.name=evil");
        assert_eq!(
            line,
            "media.class=Audio/Source node.name=\"nib-x-mic\" \
             node.description=\"Nib \u{2013} Tab node.name=evil\" audio.position=[MONO] \
             application.id=\"nib-x-mic\" device.icon-name=dev.victorcarreras.Nib"
        );
    }

    #[test]
    fn a_connection_while_the_input_is_off_is_closed_straight_away() {
        let server = MicServer::bind(test_token()).unwrap();
        let mut stream = TcpStream::connect(("127.0.0.1", server.port())).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut byte = [0u8; 1];
        assert_eq!(stream.read(&mut byte).unwrap(), 0, "closed without a word");
    }

    /// What the app sends comes out of the input the system offers: play a tone in as the app
    /// would, record from the input and see it there.
    #[test]
    fn what_the_app_sends_is_heard_on_the_input() {
        let mut server = MicServer::bind(test_token()).unwrap();
        let name = format!("nib-test-mic-{}", std::process::id());
        if server.enable(&name, "Nib test microphone").is_err() {
            eprintln!("skipped: no PipeWire to make the input on");
            return;
        }
        let mut app = connect_with_token(server.port());
        app.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut byte = [0u8; 1];
        app.read_exact(&mut byte).unwrap();
        assert_eq!(byte[0], LISTENING);

        let dir = std::env::temp_dir().join(format!("nib-mic-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let recording = dir.join("heard.raw");
        let mut recorder = Command::new("pw-record")
            .args(["--target", &name, "--raw", "--format", "s16"])
            .args(["--rate", "48000", "--channels", "1"])
            .arg(&recording)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();

        // A 440 Hz tone, 20 ms at a time, for a few seconds.
        let started = Instant::now();
        let mut phase = 0u64;
        while started.elapsed() < Duration::from_secs(3) {
            let mut frame = Vec::new();
            for _ in 0..960 {
                let sample = (12_000.0
                    * (2.0 * std::f64::consts::PI * 440.0 * phase as f64 / 48_000.0).sin())
                    as i16;
                frame.extend_from_slice(&sample.to_le_bytes());
                phase += 1;
            }
            app.write_all(&frame).unwrap();
            thread::sleep(Duration::from_millis(20));
        }
        let _ = recorder.kill();
        let _ = recorder.wait();
        server.shutdown();

        let heard = std::fs::read(&recording).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        let peak = heard
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b).unsigned_abs())
            .max()
            .unwrap_or(0);
        assert!(peak > 1000, "heard nothing: peak {peak}");
    }
}
