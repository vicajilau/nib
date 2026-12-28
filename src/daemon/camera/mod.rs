//! The tablet as a camera: a webcam the user can pick in a video call, fed with what the
//! device's camera sees.
//!
//! The camera is a PipeWire node of class `Video/Source` and role `Camera`, which programs list
//! next to the real ones, with no driver and no special permission. It exists only while the
//! camera is switched on. The pictures come from the app over a local TCP port the system picks,
//! which the link carries, like the microphone's: the app connects, and the computer answers
//! with what it wants of the camera when the camera is on, or closes the connection when it is
//! not. The app only records while the connection stays open.
//!
//! [`protocol`] is what the two say, [`pipeline`] makes the picture and publishes it, and [`lag`]
//! tells from the frames when the link cannot carry what the camera sends, which makes the
//! computer ask for less.

mod lag;
mod pipeline;

use crate::daemon::auth::{verify_then, Token};
use crate::daemon::bitrate::Bitrate;
use crate::daemon::sync::lock;
use crate::daemon::DaemonError;
use lag::LagMeter;
use nib_core::camera_protocol as protocol;
use pipeline::{Decoding, Output, Publisher};
use protocol::{Config, Decoder, FromDevice, ToDevice};
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub use protocol::{Cameras, Facing};

/// The least and the most the camera's video is coded at, in kbit/s. At 720p and 30 fps below
/// the least it is a blur, and the most is more than a call needs.
pub const MIN_KBPS: u32 = 500;
pub const MAX_KBPS: u32 = 4_000;
/// How soon the device may be asked for a key frame again.
const KEY_FRAME_EVERY: Duration = Duration::from_secs(1);

/// How long the camera is left in place, showing black, after its stream ended, in case the same
/// device comes back. A call that is using it then goes on with it instead of losing it: a cable
/// pulled out and put back, or a stream started again, is not the end of the camera.
const KEEP_FOR: Duration = Duration::from_secs(60);

/// A camera whose stream ended, waiting for its device to come back.
struct Kept {
    key: String,
    publisher: Arc<Publisher>,
    /// Tells this wait from a later one for the same camera, so that an old timer does not remove
    /// a newer wait.
    generation: u64,
}

static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// Leaves the camera in place for [`KEEP_FOR`], then removes it unless it was taken back.
fn keep(key: String, publisher: Arc<Publisher>) {
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    *lock(&KEPT) = Some(Kept {
        key,
        publisher,
        generation,
    });
    thread::spawn(move || {
        thread::sleep(KEEP_FOR);
        let mut kept = lock(&KEPT);
        if kept.as_ref().is_some_and(|k| k.generation == generation) {
            *kept = None;
            tracing::info!("Camera removed: its device did not come back");
        }
    });
}

/// The camera left in place for the device with this key, if there is one.
fn take_kept(key: &str) -> Option<Arc<Publisher>> {
    let mut kept = lock(&KEPT);
    if kept.as_ref().is_some_and(|k| k.key == key) {
        kept.take().map(|k| k.publisher)
    } else {
        None
    }
}

/// Removes the camera left in place for the device with this key, if there is one.
fn forget(key: &str) {
    let mut kept = lock(&KEPT);
    if kept.as_ref().is_some_and(|k| k.key == key) {
        *kept = None;
    }
}

/// The name of the camera node for the device with this key.
pub fn node_name(key: &str) -> String {
    format!("{}-camera", crate::daemon::audio::node_name(key))
}

/// What the camera is asked to be, as the user chose it and the device allows.
struct Setup {
    /// What the camera is left in place under when the stream ends, if it is to be.
    key: Option<String>,
    facing: Facing,
    config: Config,
    publisher: Arc<Publisher>,
}

#[derive(Default)]
struct Shared {
    /// Whether the camera exists.
    on: AtomicBool,
    setup: Mutex<Option<Setup>>,
    /// The app's connection, which what it films is read from.
    client: Mutex<Option<TcpStream>>,
}

impl Shared {
    fn close_client(&self) {
        if let Some(stream) = lock(&self.client).take() {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

/// Serves the tablet's camera on a local port for as long as the stream lasts. The camera is
/// made and removed with [`CameraServer::enable`] and [`CameraServer::disable`].
pub struct CameraServer {
    port: u16,
    shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
    accept: Option<JoinHandle<()>>,
}

impl CameraServer {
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
                        verify_then(&token, stream, move |stream| serve(&shared, stream));
                    }
                    // Off: closed without a word, which is how the app knows to wait.
                    Ok(_) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(20));
                    }
                    Err(e) => {
                        tracing::warn!("Camera listener error: {e}");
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
        })
    }

    /// The local port the camera is served on.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Makes the camera, named `description` in the programs that list cameras, from the device's
    /// camera that faces `facing`, or the other one if it has only that. If the camera exists
    /// already it is only changed to the camera asked for, which the app is made to connect
    /// again for. Returns the camera it will be.
    pub fn enable(
        &mut self,
        node_name: &str,
        description: &str,
        facing: Facing,
        cameras: &Cameras,
    ) -> Result<Facing, DaemonError> {
        self.enable_to(
            Some(node_name),
            || Output::PipeWire {
                node_name: node_name.to_string(),
                description: description.to_string(),
            },
            facing,
            cameras,
        )
    }

    /// `key` names the camera for [`keep`]: a camera that has one is left in place when the
    /// server shuts down, and one that was left in place is taken back instead of made again.
    fn enable_to(
        &mut self,
        key: Option<&str>,
        output: impl FnOnce() -> Output,
        facing: Facing,
        cameras: &Cameras,
    ) -> Result<Facing, DaemonError> {
        let facing = cameras.resolve(facing).ok_or_else(|| {
            DaemonError::other("The device doesn't say it has a camera; is its app up to date?")
        })?;
        let mode = cameras
            .choose(facing)
            .ok_or_else(|| DaemonError::other("The device's camera offers no way to film"))?;
        let config = Config {
            facing,
            mode,
            kbps: MAX_KBPS,
        };
        let mut setup = lock(&self.shared.setup);
        if let Some(existing) = setup.as_mut() {
            let changed = existing.facing != facing;
            existing.facing = facing;
            existing.config = config;
            drop(setup);
            if changed {
                self.shared.close_client();
            }
            return Ok(facing);
        }
        if pipeline::decoder().is_none() {
            return Err(DaemonError::other(
                "There is no H.264 decoder to read the camera with (install gstreamer1.0-libav, \
                 or OpenH264 on Fedora)",
            ));
        }
        let publisher = match key.and_then(take_kept) {
            Some(kept) => kept,
            None => Publisher::start(output())?,
        };
        *setup = Some(Setup {
            key: key.map(str::to_string),
            facing,
            config,
            publisher,
        });
        drop(setup);
        self.shared.on.store(true, Ordering::SeqCst);
        tracing::info!(
            "Camera {} ({}) serves port {}",
            facing.name(),
            mode,
            self.port
        );
        Ok(facing)
    }

    /// Removes the camera and closes the connection to the app, which then stops filming.
    pub fn disable(&mut self) {
        self.remove(false);
    }

    /// Takes the camera away, at once or, if `keep_a_while`, after [`KEEP_FOR`] unless the
    /// device comes back before.
    fn remove(&mut self, keep_a_while: bool) {
        self.shared.on.store(false, Ordering::SeqCst);
        self.shared.close_client();
        let Some(setup) = lock(&self.shared.setup).take() else {
            return;
        };
        match setup.key {
            Some(key) if keep_a_while => {
                tracing::info!("Camera left in place for a minute, in case its device comes back");
                keep(key, setup.publisher);
            }
            Some(key) => {
                forget(&key);
                tracing::info!("Camera removed");
            }
            None => tracing::info!("Camera removed"),
        }
    }

    /// Gives the port back. With `keep_a_while` the camera stays, showing black, for a device
    /// that comes back: that is for a stream that ended on its own. One the user stopped takes
    /// its camera with it.
    pub fn shutdown(&mut self, keep_a_while: bool) {
        self.remove(keep_a_while);
        self.stop.store(true, Ordering::SeqCst);
        if let Some(accept) = self.accept.take() {
            let _ = accept.join();
        }
    }
}

impl Drop for CameraServer {
    fn drop(&mut self) {
        self.shutdown(false);
    }
}

/// Tells the app what to film and reads what it films until the connection ends. A newer
/// connection takes over from an older one.
fn serve(shared: &Arc<Shared>, mut stream: TcpStream) {
    let _ = stream.set_nodelay(true);
    let Some((config, publisher)) = lock(&shared.setup)
        .as_ref()
        .map(|setup| (setup.config, setup.publisher.clone()))
    else {
        return;
    };
    let mut decoding = match Decoding::start(publisher) {
        Ok(decoding) => decoding,
        Err(e) => {
            tracing::warn!("{e}");
            return;
        }
    };
    let (Ok(mut reader), Ok(mut writer)) = (stream.try_clone(), stream.try_clone()) else {
        return;
    };
    if stream
        .write_all(&ToDevice::Config(config).encode())
        .is_err()
    {
        return;
    }
    if let Some(previous) = lock(&shared.client).replace(stream) {
        let _ = previous.shutdown(Shutdown::Both);
    }

    let mut messages = Decoder::default();
    let mut lag = LagMeter::new();
    let mut bitrate = Bitrate::between(MIN_KBPS, config.kbps.clamp(MIN_KBPS, MAX_KBPS));
    let mut asked_for_key = None::<Instant>;
    let mut chunk = [0u8; 16 * 1024];
    'connection: loop {
        let n = match reader.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        let Some(read) = messages.push(&chunk[..n]) else {
            tracing::warn!("Malformed data from the device's camera; closing it");
            break;
        };
        for message in read {
            match message {
                FromDevice::Started(mode) => tracing::info!("The device films at {mode}"),
                FromDevice::Rotation(degrees) => decoding.set_rotation(degrees),
                FromDevice::Frame { micros, key, data } => {
                    let now = Instant::now();
                    lag.frame(micros, now);
                    let wants_key = decoding.push(key, &data);
                    let due = asked_for_key.is_none_or(|at| at.elapsed() >= KEY_FRAME_EVERY);
                    if wants_key && due {
                        asked_for_key = Some(now);
                        if writer.write_all(&ToDevice::KeyFrame.encode()).is_err() {
                            break 'connection;
                        }
                    }
                }
            }
        }
        if let Some(kbps) = bitrate.update(lag.is_behind(), Instant::now()) {
            tracing::info!("The camera's video is now asked for at {kbps} kbit/s");
            if writer.write_all(&ToDevice::Bitrate(kbps).encode()).is_err() {
                break;
            }
        }
        if decoding.has_failed() {
            tracing::warn!("The camera's video could not be decoded; starting it again");
            break;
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
}

#[cfg(test)]
mod tests;
