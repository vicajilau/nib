//! The tablet as a speaker: a virtual sound output the user can pick in the system's sound
//! settings, whose audio is sent to the device to be played there.
//!
//! The output is a PipeWire node of class `Audio/Sink` made by `pw-record`, which writes what
//! is played into it to its standard output as raw 16-bit stereo samples at 48 kHz. That is
//! served on a local TCP port the system picks, which the link carries to the app. The node
//! exists only while it is switched on. Nothing is chosen for the user: the output shows up
//! next to the others and the default one stays as it was.
//!
//! A helper program is used because the capture element GStreamer offers for this blocks until
//! something is already playing into the output, which would stall starting the stream.

use crate::daemon::auth::{verify_then, Token};
use crate::daemon::sync::lock;
use crate::daemon::DaemonError;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Sample rate and channel count of what is sent. The app plays exactly this.
pub const SAMPLE_RATE: u32 = 48_000;
pub const CHANNELS: u32 = 2;

/// The icon the sound settings show next to the output and the microphone: Nib's own.
pub const ICON: &str = "dev.victorcarreras.Nib";

/// The program that makes the output.
const RECORDER: &str = "pw-record";

/// How long a client may take to accept what is sent before it is dropped. Sound that waits
/// longer would only make the tablet lag behind what is on screen.
const WRITE_TIMEOUT: Duration = Duration::from_millis(250);

/// The name of the output node for the device with this key, made of letters, digits and dashes
/// whatever the key looks like. Two devices never share one, since their keys differ.
pub fn node_name(key: &str) -> String {
    let tail: String = key
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .take(48)
        .collect();
    match tail.trim_matches('-') {
        "" => "nib-device".to_string(),
        tail => format!("nib-{tail}"),
    }
}

/// What the sound settings show for the output: the device's name and the end of its key, so
/// that two devices of the same model can be told apart there. The device list shows the key.
pub fn description(device_name: &str, key: &str) -> String {
    let mut tail: Vec<char> = key
        .chars()
        .rev()
        .filter(char::is_ascii_alphanumeric)
        .take(4)
        .collect();
    tail.reverse();
    let tail: String = tail.into_iter().collect();
    if tail.is_empty() {
        format!("Nib \u{2013} {device_name}")
    } else {
        format!("Nib \u{2013} {device_name} ({tail})")
    }
}

/// `text` as a quoted value in the recorder's property list: nothing in it can end the quotes
/// or add a property.
pub(crate) fn quoted(text: &str) -> String {
    let inner: String = text
        .chars()
        .filter(|c| !c.is_control() && *c != '"' && *c != '\\')
        .collect();
    format!("\"{inner}\"")
}

/// The properties of the output node, as the recorder takes them.
///
/// The `application.id` is what the sound system files a remembered volume under, ahead of the
/// application's name, which here is always the recorder's. Without it every device's output
/// would share one volume, and lowering a tablet's would lower every tablet's, for good.
fn properties(node_name: &str, description: &str) -> String {
    format!(
        "media.class=Audio/Sink node.name={name} node.description={} node.virtual=true \
         application.id={name} device.icon-name={ICON}",
        quoted(description),
        name = quoted(node_name),
    )
}

#[derive(Default)]
struct Shared {
    /// The one connection the sound goes to: the app's.
    client: Mutex<Option<TcpStream>>,
    /// Whether the output exists. Connections made while it doesn't are closed straight away,
    /// so the app tries again later instead of waiting on silence.
    on: AtomicBool,
}

/// Serves the tablet's speaker on a local port for as long as the stream lasts. The output
/// itself is made and removed with [`AudioServer::enable`] and [`AudioServer::disable`].
pub struct AudioServer {
    port: u16,
    shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
    accept: Option<JoinHandle<()>>,
    recorder: Option<Child>,
}

impl AudioServer {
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
                        verify_then(&token, stream, move |stream| {
                            let _ = stream.set_nodelay(true);
                            let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));
                            *lock(&shared.client) = Some(stream);
                        });
                    }
                    Ok(_) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(20));
                    }
                    Err(e) => {
                        tracing::warn!("Audio listener error: {e}");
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
            recorder: None,
        })
    }

    /// The local port the sound is served on.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Makes the output, named `description` in the sound settings, and starts sending what is
    /// played into it. Does nothing if it already exists.
    pub fn enable(&mut self, node_name: &str, description: &str) -> Result<(), DaemonError> {
        if self.recorder.is_some() {
            return Ok(());
        }
        let mut command = Command::new(RECORDER);
        command
            .args(["--raw", "--format", "s16"])
            .args(["--rate", &SAMPLE_RATE.to_string()])
            .args(["--channels", &CHANNELS.to_string()])
            .args(["--latency", "20ms"])
            .args(["-P", &properties(node_name, description)])
            .arg("-")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        // The output must not outlive Nib, however Nib ends.
        // SAFETY: only `prctl` is called between fork and exec, which is async-signal-safe.
        unsafe {
            command.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
        let mut child = command.spawn().map_err(|e| {
            DaemonError::other(format!(
                "Couldn't start {RECORDER} (is the pipewire-bin package installed?): {e}"
            ))
        })?;
        let Some(mut output) = child.stdout.take() else {
            let _ = child.kill();
            return Err(DaemonError::other("No output from the audio recorder"));
        };

        self.shared.on.store(true, Ordering::SeqCst);
        let shared = self.shared.clone();
        thread::spawn(move || {
            // 20 ms of sound at a time.
            let mut chunk = vec![0u8; (SAMPLE_RATE * CHANNELS * 2 / 50) as usize];
            loop {
                match output.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let mut client = lock(&shared.client);
                        if let Some(stream) = client.as_mut() {
                            if stream.write_all(&chunk[..n]).is_err() {
                                *client = None;
                            }
                        }
                    }
                }
            }
        });
        self.recorder = Some(child);
        tracing::info!("Audio output {node_name} serves port {}", self.port);
        Ok(())
    }

    /// Removes the output and closes the connection to the app, which then waits for it to
    /// come back.
    pub fn disable(&mut self) {
        self.shared.on.store(false, Ordering::SeqCst);
        if let Some(mut child) = self.recorder.take() {
            let _ = child.kill();
            let _ = child.wait();
            tracing::info!("Audio output removed");
        }
        if let Some(stream) = lock(&self.shared.client).take() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
    }

    /// Stops the output and gives the port back.
    pub fn shutdown(&mut self) {
        self.disable();
        self.stop.store(true, Ordering::SeqCst);
        if let Some(accept) = self.accept.take() {
            let _ = accept.join();
        }
    }
}

impl Drop for AudioServer {
    fn drop(&mut self) {
        self.shutdown();
    }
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
    fn served(server: &AudioServer) -> bool {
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
        let server = AudioServer::bind(test_token()).unwrap();
        server.shared.on.store(true, Ordering::SeqCst);
        let _stranger = TcpStream::connect(("127.0.0.1", server.port())).unwrap();
        assert!(!served(&server));
    }

    #[test]
    fn a_connection_with_the_wrong_token_is_not_served() {
        let server = AudioServer::bind(test_token()).unwrap();
        server.shared.on.store(true, Ordering::SeqCst);
        let mut stranger = TcpStream::connect(("127.0.0.1", server.port())).unwrap();
        stranger
            .write_all(&[6; crate::daemon::auth::TOKEN_LEN])
            .unwrap();
        assert!(!served(&server));
    }

    #[test]
    fn a_connection_with_the_token_is_served() {
        let server = AudioServer::bind(test_token()).unwrap();
        server.shared.on.store(true, Ordering::SeqCst);
        let _ours = connect_with_token(server.port());
        assert!(served(&server));
    }
    use gstreamer::prelude::*;
    use std::time::Instant;

    #[test]
    fn the_node_name_is_safe_whatever_the_key_looks_like() {
        assert_eq!(node_name("usb:C10DD0800E5C"), "nib-usb-c10dd0800e5c");
        assert_eq!(node_name("  ../Tab \"A\"; rm  "), "nib-tab--a---rm");
        assert_eq!(node_name("\u{5c0f}\u{7c73}"), "nib-device");
        assert_eq!(node_name(&"a".repeat(200)).len(), "nib-".len() + 48);
    }

    #[test]
    fn the_description_names_the_device() {
        assert_eq!(
            description("Redmi Pad 2 Pro", "usb:c10dd0800e5c"),
            "Nib \u{2013} Redmi Pad 2 Pro (0e5c)"
        );
        assert_eq!(description("Tab", ""), "Nib \u{2013} Tab");
    }

    #[test]
    fn two_devices_of_one_model_get_different_descriptions() {
        assert_ne!(
            description("Redmi Pad 2 Pro", "usb:c10dd0800e5c"),
            description("Redmi Pad 2 Pro", "usb:a1b2c3d4f6a7")
        );
    }

    #[test]
    fn a_device_name_cannot_add_properties_or_end_the_quotes() {
        let name = "Tab\" node.name=evil \\ x\n";
        let line = properties("nib-x", &description(name, "usb:abcd"));
        assert_eq!(
            line,
            "media.class=Audio/Sink node.name=\"nib-x\" \
             node.description=\"Nib \u{2013} Tab node.name=evil  x (abcd)\" node.virtual=true \
             application.id=\"nib-x\" device.icon-name=dev.victorcarreras.Nib"
        );
        assert_eq!(line.matches('"').count(), 6);
    }

    #[test]
    fn each_device_has_an_application_id_of_its_own_to_keep_its_volume_apart() {
        let id = |line: &str| {
            line.split_whitespace()
                .find(|part| part.starts_with("application.id="))
                .map(str::to_string)
        };
        let a = properties(&node_name("usb:c10dd0800e5c"), "Nib \u{2013} A");
        let b = properties(&node_name("usb:a1b2c3d4f6a7"), "Nib \u{2013} B");
        assert!(id(&a).is_some());
        assert_ne!(id(&a), id(&b), "two devices share a remembered volume");
        // The microphone is another thing from the same device's speaker.
        let mic = crate::daemon::mic::properties(
            &crate::daemon::mic::node_name("usb:c10dd0800e5c"),
            "Nib \u{2013} A",
        );
        assert_ne!(id(&a), id(&mic));
    }

    #[test]
    fn every_server_gets_a_port_of_its_own() {
        let a = AudioServer::bind(test_token()).unwrap();
        let b = AudioServer::bind(test_token()).unwrap();
        assert_ne!(a.port(), b.port());
        assert_ne!(a.port(), 0);
    }

    #[test]
    fn a_connection_while_the_output_is_off_is_closed_straight_away() {
        let server = AudioServer::bind(test_token()).unwrap();
        let mut socket = TcpStream::connect(("127.0.0.1", server.port())).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut byte = [0u8; 1];
        assert!(matches!(socket.read(&mut byte), Ok(0) | Err(_)));
    }

    /// Plays a tone into the output and reads it back from the port. Needs a running PipeWire,
    /// `pw-record` and GStreamer's PipeWire plugin, so it is skipped where there is none.
    #[test]
    fn what_is_played_into_the_output_comes_out_of_the_port() {
        if gstreamer::init().is_err() || gstreamer::ElementFactory::find("pipewiresink").is_none() {
            eprintln!("skipped: GStreamer's PipeWire plugin is missing");
            return;
        }
        let mut server = AudioServer::bind(test_token()).unwrap();
        let name = format!("nib-test-{}", std::process::id());
        if server.enable(&name, "Nib test").is_err() {
            eprintln!("skipped: {RECORDER} is missing");
            return;
        }
        thread::sleep(Duration::from_millis(800));
        let ended = server
            .recorder
            .as_mut()
            .and_then(|c| c.try_wait().ok())
            .flatten()
            .is_some();
        if ended {
            eprintln!("skipped: there is no PipeWire to make the output in");
            return;
        }

        let mut socket = connect_with_token(server.port());
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        thread::sleep(Duration::from_millis(100));

        let tone = gstreamer::parse::launch(&format!(
            "audiotestsrc freq=440 wave=sine ! audioconvert ! \
             audio/x-raw,format=S16LE,rate=48000,channels=2 ! pipewiresink target-object={name}"
        ))
        .unwrap();
        tone.set_state(gstreamer::State::Playing).unwrap();

        let deadline = Instant::now() + Duration::from_secs(10);
        let mut heard = Vec::new();
        let mut buffer = [0u8; 4096];
        while heard.len() < 48_000 * 4 && Instant::now() < deadline {
            match socket.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(n) => heard.extend_from_slice(&buffer[..n]),
            }
        }
        let _ = tone.set_state(gstreamer::State::Null);
        server.disable();

        let peak = heard
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b).unsigned_abs())
            .max()
            .unwrap_or(0);
        assert!(heard.len() >= 48_000, "only {} bytes arrived", heard.len());
        assert!(peak > 1000, "the sound arrived silent (peak {peak})");
    }
}
