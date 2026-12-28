//! The channels a stream carries besides the video and the input: the device as a speaker, as a
//! microphone, as a camera and as a shared clipboard. Each has a local port the link carries to the device,
//! chosen on the computer's side, and a server that lives for as long as the stream does.

use super::audio::{self, AudioServer};
use super::auth::Token;
use super::camera::{self, CameraServer, Cameras, Facing};
use super::clipboard::{self, Bridge, Clip, ClipboardServer};
use super::mic::{self, MicServer};
use super::{device_details, DaemonError};
use ashpd::desktop::remote_desktop::RemoteDesktop;
use ashpd::desktop::Session;
use std::collections::HashMap;
use std::sync::mpsc::Receiver;
use std::sync::Arc;

mod wanted;
pub(super) use wanted::Wanted;

/// The port the app plays the computer's sound from. Unlike the video and the input it has no
/// counterpart that is chosen ahead: the computer's side is a free port the system picks for each
/// stream.
const DEVICE_AUDIO_PORT: u16 = 6002;

/// The port the app sends what its microphone records to, chosen on the computer's side the same way.
const DEVICE_MIC_PORT: u16 = 6003;

/// The port the app shares its clipboard on, chosen on the computer's side the same way.
const DEVICE_CLIPBOARD_PORT: u16 = 6004;

/// The port the app sends what its camera films to, chosen on the computer's side the same way.
pub(super) const DEVICE_CAMERA_PORT: u16 = 6005;

#[derive(Default)]
pub(super) struct Channels {
    /// The device as a speaker.
    audio: Option<AudioServer>,
    /// What the device's sound output is called: its key and the name it shows.
    audio_names: Option<(String, String)>,
    /// The device as a microphone.
    mic: Option<MicServer>,
    /// What the device's sound input is called: its name and the name it shows.
    mic_names: Option<(String, String)>,
    /// The device as a camera.
    camera: Option<CameraServer>,
    /// What the device's camera is called: its node and the name it shows.
    camera_names: Option<(String, String)>,
    /// The cameras the device says it has.
    cameras: Cameras,
    /// The clipboard, when the user asked for it.
    clipboard_server: Option<ClipboardServer>,
    clipboard_received: Option<Receiver<Clip>>,
    clipboard_bridge: Option<Bridge>,
    speaker_failed: bool,
    mic_failed: bool,
    camera_failed: bool,
    clipboard_failed: bool,
}

impl Channels {
    /// Opens a port for each channel and adds it to `ports`, which says which local port serves
    /// each of the device's. Without a port for one the stream goes on, only without that channel.
    pub fn bind(
        token: &Token,
        serial_key: &str,
        clipboard: bool,
        ports: &mut HashMap<u16, u16>,
    ) -> Self {
        let mut channels = Self::default();
        let name = device_details(serial_key).0;
        match AudioServer::bind(token.clone()) {
            Ok(audio) => {
                ports.insert(DEVICE_AUDIO_PORT, audio.port());
                channels.audio_names = Some((
                    audio::node_name(serial_key),
                    audio::description(&name, serial_key),
                ));
                channels.audio = Some(audio);
            }
            Err(e) => tracing::warn!("No port for the device's speaker: {e}"),
        }
        match MicServer::bind(token.clone()) {
            Ok(mic) => {
                ports.insert(DEVICE_MIC_PORT, mic.port());
                channels.mic_names = Some((
                    mic::node_name(serial_key),
                    audio::description(&name, serial_key),
                ));
                channels.mic = Some(mic);
            }
            Err(e) => tracing::warn!("No port for the device's microphone: {e}"),
        }
        match CameraServer::bind(token.clone()) {
            Ok(camera) => {
                ports.insert(DEVICE_CAMERA_PORT, camera.port());
                channels.camera_names = Some((
                    camera::node_name(serial_key),
                    audio::description(&name, serial_key),
                ));
                channels.camera = Some(camera);
            }
            Err(e) => tracing::warn!("No port for the device's camera: {e}"),
        }
        if clipboard {
            match ClipboardServer::bind(token.clone()) {
                Ok((server, received)) => {
                    ports.insert(DEVICE_CLIPBOARD_PORT, server.port());
                    channels.clipboard_server = Some(server);
                    channels.clipboard_received = Some(received);
                }
                Err(e) => tracing::warn!("No port for the clipboard: {e}"),
            }
        }
        channels
    }

    /// Notes the cameras the device says it has, which is what a camera can be made from.
    pub fn set_cameras(&mut self, cameras: Cameras) {
        self.cameras = cameras;
    }

    /// Whether the clipboard has a port, which is what the display session is asked for.
    pub fn has_clipboard(&self) -> bool {
        self.clipboard_server.is_some()
    }

    /// Turns on what the user asked for from the start. What can't be made is remembered, so
    /// the user can be told.
    pub fn start(&mut self, wanted: &Wanted) {
        if wanted.speaker {
            if let Err(e) = self.set_speaker(true) {
                tracing::warn!("The device can't be a speaker: {e}");
                self.speaker_failed = true;
            }
        }
        if wanted.microphone {
            if let Err(e) = self.set_microphone(true) {
                tracing::warn!("The device can't be a microphone: {e}");
                self.mic_failed = true;
            }
        }
        if let Some(facing) = wanted.camera {
            if let Err(e) = self.set_camera(Some(facing)) {
                tracing::warn!("The device can't be a camera: {e}");
                self.camera_failed = true;
            }
        }
    }

    /// Makes the device a speaker for the computer's sound, or stops it being one. The device
    /// shows up among the sound outputs while it is.
    pub fn set_speaker(&mut self, on: bool) -> Result<(), DaemonError> {
        let (Some(audio), Some((node, description))) = (&mut self.audio, &self.audio_names) else {
            return if on {
                Err(DaemonError::other("No port for the sound"))
            } else {
                Ok(())
            };
        };
        if on {
            audio.enable(node, description)
        } else {
            audio.disable();
            Ok(())
        }
    }

    /// Makes the device a microphone for the computer, or stops it being one. The device shows
    /// up among the sound inputs while it is, and only records while it is.
    pub fn set_microphone(&mut self, on: bool) -> Result<(), DaemonError> {
        let (Some(mic), Some((node, description))) = (&mut self.mic, &self.mic_names) else {
            return if on {
                Err(DaemonError::other("No port for the microphone"))
            } else {
                Ok(())
            };
        };
        if on {
            mic.enable(node, description)
        } else {
            mic.disable();
            Ok(())
        }
    }

    /// Makes the device a camera for the computer, from the camera that faces `facing` or the
    /// other if it has only that, or stops it being one with `None`. The device shows up among
    /// the cameras while it is, and only films while it is.
    pub fn set_camera(&mut self, facing: Option<Facing>) -> Result<(), DaemonError> {
        let (Some(camera), Some((node, description))) = (&mut self.camera, &self.camera_names)
        else {
            return if facing.is_some() {
                Err(DaemonError::other("No port for the camera"))
            } else {
                Ok(())
            };
        };
        match facing {
            Some(facing) => camera
                .enable(node, description, facing, &self.cameras)
                .map(|_| ()),
            None => {
                camera.disable();
                Ok(())
            }
        }
    }

    /// Starts sharing the clipboard if it was asked for and the portal granted it; otherwise the
    /// port is given back and the stream goes on without.
    pub async fn start_clipboard(
        &mut self,
        session: Arc<Session<RemoteDesktop>>,
        granted: bool,
        device: String,
    ) {
        let (Some(server), Some(received)) = (
            self.clipboard_server.as_ref(),
            self.clipboard_received.take(),
        ) else {
            return;
        };
        if granted {
            match Bridge::start(session, server.outgoing(), received, paste_notice(device)).await {
                Ok(bridge) => {
                    self.clipboard_bridge = Some(bridge);
                    return;
                }
                Err(e) => tracing::warn!("The clipboard can't be shared: {e}"),
            }
        }
        self.clipboard_server = None;
        self.clipboard_failed = true;
    }

    /// Whether the speaker was asked for at the start and could not be made.
    pub fn speaker_failed(&self) -> bool {
        self.speaker_failed
    }

    /// Whether the microphone was asked for at the start and could not be made.
    pub fn mic_failed(&self) -> bool {
        self.mic_failed
    }

    /// Whether the camera was asked for at the start and could not be made.
    pub fn camera_failed(&self) -> bool {
        self.camera_failed
    }

    /// Whether the clipboard was asked for at the start and could not be shared.
    pub fn clipboard_failed(&self) -> bool {
        self.clipboard_failed
    }

    /// Stops the sound, the microphone, the camera and the clipboard, and gives their ports back.
    /// With `expecting_return` the camera stays a while, showing black, for a device that comes
    /// back, so a call that is using it does not lose it.
    pub fn stop(&mut self, expecting_return: bool) {
        if let Some(mut audio) = self.audio.take() {
            audio.shutdown();
        }
        if let Some(mut bridge) = self.clipboard_bridge.take() {
            bridge.stop();
        }
        if let Some(mut server) = self.clipboard_server.take() {
            server.shutdown();
        }
        if let Some(mut mic) = self.mic.take() {
            mic.shutdown();
        }
        if let Some(mut camera) = self.camera.take() {
            camera.shutdown(expecting_return);
        }
    }
}

/// What is shown when something the device copied is pasted on the computer: a notification
/// naming the device, so what is pasted never looks like it came from nowhere.
fn paste_notice(device: String) -> clipboard::PasteNotice {
    Arc::new(move || {
        let message = format!("{}: {}", crate::i18n::tr("clipboard_pasting"), device);
        glib::MainContext::default().invoke(move || {
            if let Some(app) = gio::Application::default() {
                use gio::prelude::ApplicationExt;
                let notification = gio::Notification::new("Nib");
                notification.set_body(Some(&message));
                notification.set_icon(&gio::ThemedIcon::new("edit-paste-symbolic"));
                app.send_notification(Some("clipboard-paste"), &notification);
            }
        });
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_has_no_port_cannot_be_turned_on_but_can_be_turned_off() {
        let mut channels = Channels::default();
        assert!(channels.set_speaker(true).is_err());
        assert!(channels.set_speaker(false).is_ok());
        assert!(channels.set_microphone(true).is_err());
        assert!(channels.set_microphone(false).is_ok());
        assert!(channels.set_camera(Some(Facing::Front)).is_err());
        assert!(channels.set_camera(None).is_ok());
    }

    #[test]
    fn what_was_asked_for_and_could_not_be_made_is_remembered() {
        let mut channels = Channels::default();
        channels.start(&Wanted {
            speaker: true,
            microphone: false,
            camera: None,
        });
        assert!(channels.speaker_failed());
        assert!(!channels.mic_failed());

        let mut channels = Channels::default();
        channels.start(&Wanted {
            speaker: false,
            microphone: true,
            camera: None,
        });
        assert!(!channels.speaker_failed());
        assert!(channels.mic_failed());
    }

    #[test]
    fn nothing_asked_for_is_nothing_failed() {
        let mut channels = Channels::default();
        channels.start(&Wanted {
            speaker: false,
            microphone: false,
            camera: None,
        });
        assert!(!channels.speaker_failed());
        assert!(!channels.mic_failed());
        assert!(!channels.clipboard_failed());
    }

    #[test]
    fn the_clipboard_has_a_port_only_when_asked_for() {
        let token = Token::generate().unwrap();
        let mut ports = HashMap::new();
        let mut without = Channels::bind(&token, "test-device", false, &mut ports);
        assert!(!without.has_clipboard());
        assert!(!ports.contains_key(&DEVICE_CLIPBOARD_PORT));
        without.stop(false);

        let mut ports = HashMap::new();
        let mut with = Channels::bind(&token, "test-device", true, &mut ports);
        assert!(with.has_clipboard());
        assert!(ports.contains_key(&DEVICE_CLIPBOARD_PORT));
        with.stop(false);
        assert!(!with.has_clipboard());
    }

    #[test]
    fn the_camera_has_a_port_of_its_own() {
        let token = Token::generate().unwrap();
        let mut ports = HashMap::new();
        let mut channels = Channels::bind(&token, "test-device", false, &mut ports);
        let camera = ports[&DEVICE_CAMERA_PORT];
        assert!(camera != 0);
        assert_ne!(camera, ports[&DEVICE_MIC_PORT]);
        assert_ne!(camera, ports[&DEVICE_AUDIO_PORT]);
        channels.stop(false);
    }

    #[test]
    fn a_camera_asked_for_from_a_device_that_does_not_say_it_has_one_is_remembered_as_failed() {
        let token = Token::generate().unwrap();
        let mut ports = HashMap::new();
        let mut channels = Channels::bind(&token, "test-device", false, &mut ports);
        channels.start(&Wanted {
            speaker: false,
            microphone: false,
            camera: Some(Facing::Front),
        });
        assert!(channels.camera_failed());
        channels.stop(false);
    }

    #[test]
    fn the_sound_and_the_microphone_each_get_their_own_port() {
        let token = Token::generate().unwrap();
        let mut ports = HashMap::new();
        let mut channels = Channels::bind(&token, "test-device", false, &mut ports);
        let audio = ports[&DEVICE_AUDIO_PORT];
        let mic = ports[&DEVICE_MIC_PORT];
        assert_ne!(audio, mic);
        assert!(audio != 0 && mic != 0);
        channels.stop(false);
    }
}
