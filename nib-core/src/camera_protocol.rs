//! What the computer and the device say to each other on the camera's connection, and what the
//! device says about its cameras when the link opens.
//!
//! Both ends write messages of one shape, a kind byte and the length of the payload (four bytes,
//! little endian) followed by the payload. What a kind means depends on the direction.
//!
//! The computer says what it wants (which camera, at what size) and later how much the link can
//! carry; the device says what it got, the frames and which way up they are. Preferences are the
//! computer's; the facts about the device's body are the device's.

use std::fmt;

/// The most a message may carry; a stream that claims more is corrupt. A key frame of a 1080p
/// picture is a fraction of this.
pub const MAX_PAYLOAD: usize = 1 << 20;
/// The size of a message's header.
pub const HEADER: usize = 5;

/// Most modes read for one camera: more is a device that is misbehaving.
const MAX_MODES: usize = 32;

/// Which of the device's cameras.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Facing {
    /// The one on the screen's side, the one a video call is made with.
    #[default]
    Front,
    /// The one on the other side.
    Back,
}

impl Facing {
    /// The name it has in the hello and in the settings.
    pub fn name(self) -> &'static str {
        match self {
            Facing::Front => "front",
            Facing::Back => "back",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "front" => Some(Facing::Front),
            "back" => Some(Facing::Back),
            _ => None,
        }
    }

    pub fn other(self) -> Self {
        match self {
            Facing::Front => Facing::Back,
            Facing::Back => Facing::Front,
        }
    }
}

/// One way a camera can deliver: the size of the picture and how many a second.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mode {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

impl Mode {
    /// Whether the picture is 16:9, as the one the computer publishes: anything else is shown
    /// with bars. A little slack covers sizes like 1920x1080 cut to 1920x1088 or 1280x720 to 768.
    fn is_widescreen(&self) -> bool {
        let (w, h) = (u64::from(self.width), u64::from(self.height));
        (w * 9).abs_diff(h * 16) * 50 <= h * 16
    }

    /// Reads `1280x720@30`, or nothing if it is not that or its numbers make no sense.
    fn parse(text: &str) -> Option<Self> {
        let (size, fps) = text.trim().split_once('@')?;
        let (width, height) = size.split_once('x')?;
        let mode = Mode {
            width: width.parse().ok()?,
            height: height.parse().ok()?,
            fps: fps.parse().ok()?,
        };
        let sane = (16..=8192).contains(&mode.width)
            && (16..=8192).contains(&mode.height)
            && (1..=120).contains(&mode.fps);
        sane.then_some(mode)
    }
}

impl fmt::Display for Mode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}x{}@{}", self.width, self.height, self.fps)
    }
}

/// What the picture is asked to be, when the device can: 720p at 30 fps is what video calls
/// expect, and every device codes it in hardware.
const TARGET: Mode = Mode {
    width: 1280,
    height: 720,
    fps: 30,
};
/// A camera that can only do less than this a second is not offered unless it has nothing else.
const SMOOTH_FPS: u32 = 24;

/// The cameras a device says it has, with what each can deliver. Empty for a device that does
/// not say, such as an older app: then it cannot be used as a camera.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cameras {
    front: Vec<Mode>,
    back: Vec<Mode>,
}

impl Cameras {
    /// Reads the cameras from the hello's `camera.front` and `camera.back` entries, each a list
    /// like `1920x1080@30,1280x720@30`. What does not read is left out.
    pub fn from_hello(value: impl Fn(&str) -> Option<String>) -> Self {
        let read = |key: &str| -> Vec<Mode> {
            value(key)
                .map(|list| {
                    list.split(',')
                        .filter_map(Mode::parse)
                        .take(MAX_MODES)
                        .collect()
                })
                .unwrap_or_default()
        };
        Self {
            front: read("camera.front"),
            back: read("camera.back"),
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn new(front: Vec<Mode>, back: Vec<Mode>) -> Self {
        Self { front, back }
    }

    pub fn modes(&self, facing: Facing) -> &[Mode] {
        match facing {
            Facing::Front => &self.front,
            Facing::Back => &self.back,
        }
    }

    pub fn has(&self, facing: Facing) -> bool {
        !self.modes(facing).is_empty()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn is_empty(&self) -> bool {
        self.front.is_empty() && self.back.is_empty()
    }

    /// The camera to use when `wanted` is asked for: that one if the device has it, the other
    /// if not (a tablet with one camera still works), and nothing if it has none.
    pub fn resolve(&self, wanted: Facing) -> Option<Facing> {
        [wanted, wanted.other()]
            .into_iter()
            .find(|facing| self.has(*facing))
    }

    /// The mode a camera is asked to deliver: the one closest to 720p at 30 fps, preferring
    /// those that are 16:9 (the others would show bars) and those that are smooth. `None` if the camera offers none.
    pub fn choose(&self, facing: Facing) -> Option<Mode> {
        let modes = self.modes(facing);
        let smooth = modes.iter().any(|m| m.fps >= SMOOTH_FPS);
        modes
            .iter()
            .filter(|m| !smooth || m.fps >= SMOOTH_FPS)
            .min_by_key(|m| {
                (
                    !m.is_widescreen(),
                    m.height.abs_diff(TARGET.height),
                    m.width.abs_diff(TARGET.width),
                    m.fps.abs_diff(TARGET.fps),
                )
            })
            .copied()
    }
}

/// What the computer asks the device for when it connects: which camera, what it is to deliver
/// and the most it may send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    pub facing: Facing,
    pub mode: Mode,
    pub kbps: u32,
}

impl Config {
    fn encode(&self) -> Vec<u8> {
        format!(
            "facing={}\nwidth={}\nheight={}\nfps={}\nkbps={}\n",
            self.facing.name(),
            self.mode.width,
            self.mode.height,
            self.mode.fps,
            self.kbps
        )
        .into_bytes()
    }
}

/// What the computer says to the device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToDevice {
    /// First, once: what to record.
    Config(Config),
    /// The most the video may be coded at from now on, in kbit/s.
    Bitrate(u32),
    /// The next frame must be a key frame: the picture could not be rebuilt.
    KeyFrame,
}

const TO_CONFIG: u8 = 1;
const TO_BITRATE: u8 = 2;
const TO_KEY_FRAME: u8 = 3;

impl ToDevice {
    pub fn encode(&self) -> Vec<u8> {
        let (kind, payload) = match self {
            ToDevice::Config(config) => (TO_CONFIG, config.encode()),
            ToDevice::Bitrate(kbps) => (TO_BITRATE, kbps.to_le_bytes().to_vec()),
            ToDevice::KeyFrame => (TO_KEY_FRAME, Vec::new()),
        };
        message(kind, &payload)
    }
}

/// What the device says to the computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FromDevice {
    /// First, once: what the camera actually delivers, which can be less than was asked.
    Started(Mode),
    /// One coded frame, as an access unit in Annex B form with its parameter sets when it is a
    /// key frame. `micros` is when it was taken, on the device's own clock.
    Frame {
        micros: u64,
        key: bool,
        data: Vec<u8>,
    },
    /// How many degrees clockwise the picture must be turned for it to be upright: 0, 90, 180
    /// or 270. Sent at the start and each time the device is turned.
    Rotation(u16),
}

const FROM_STARTED: u8 = 1;
const FROM_FRAME: u8 = 2;
const FROM_ROTATION: u8 = 3;

impl FromDevice {
    /// What the device sends. The computer never sends these; the encoding is for the tests,
    /// where something plays the part of a device.
    #[cfg(any(test, feature = "test-support"))]
    pub fn encode(&self) -> Vec<u8> {
        match self {
            FromDevice::Started(mode) => message(FROM_STARTED, mode.to_string().as_bytes()),
            FromDevice::Frame { micros, key, data } => {
                let mut payload = Vec::with_capacity(9 + data.len());
                payload.extend_from_slice(&micros.to_le_bytes());
                payload.push(u8::from(*key));
                payload.extend_from_slice(data);
                message(FROM_FRAME, &payload)
            }
            FromDevice::Rotation(degrees) => message(FROM_ROTATION, &degrees.to_le_bytes()),
        }
    }

    fn decode(kind: u8, payload: &[u8]) -> Option<Option<Self>> {
        Some(match kind {
            FROM_STARTED => Some(FromDevice::Started(Mode::parse(
                std::str::from_utf8(payload).ok()?,
            )?)),
            FROM_FRAME => {
                let (micros, rest) = payload.split_first_chunk::<8>()?;
                let (key, data) = rest.split_first()?;
                Some(FromDevice::Frame {
                    micros: u64::from_le_bytes(*micros),
                    key: *key != 0,
                    data: data.to_vec(),
                })
            }
            FROM_ROTATION => {
                let degrees = u16::from_le_bytes(*payload.first_chunk::<2>()?);
                // Anything that is not a quarter turn is not a rotation this side can make.
                (degrees % 90 == 0 && degrees < 360).then_some(FromDevice::Rotation(degrees))
            }
            // A kind from a newer app: nothing to do with it, and nothing wrong either.
            _ => None,
        })
    }
}

fn message(kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER + payload.len());
    out.push(kind);
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload);
    out
}

/// Cuts what the device sends into messages, however the bytes arrive.
#[derive(Default)]
pub struct Decoder {
    pending: Vec<u8>,
}

impl Decoder {
    /// Adds what arrived and returns the messages it completes, or `None` if the stream is
    /// corrupt, which ends the connection. A message that is well formed but means nothing to
    /// this side is skipped; one whose payload is wrong for its kind is corrupt.
    pub fn push(&mut self, bytes: &[u8]) -> Option<Vec<FromDevice>> {
        self.pending.extend_from_slice(bytes);
        let mut out = Vec::new();
        let mut at = 0;
        while self.pending.len() - at >= HEADER {
            let kind = self.pending[at];
            let len =
                u32::from_le_bytes(self.pending[at + 1..at + HEADER].try_into().ok()?) as usize;
            if len > MAX_PAYLOAD {
                return None;
            }
            if self.pending.len() - at < HEADER + len {
                break;
            }
            let payload = &self.pending[at + HEADER..at + HEADER + len];
            if let Some(decoded) = FromDevice::decode(kind, payload)? {
                out.push(decoded);
            }
            at += HEADER + len;
        }
        self.pending.drain(..at);
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(width: u32, height: u32, fps: u32) -> Mode {
        Mode { width, height, fps }
    }

    fn hello(front: &str, back: &str) -> Cameras {
        Cameras::from_hello(|key| match key {
            "camera.front" => Some(front.to_string()),
            "camera.back" => Some(back.to_string()),
            _ => None,
        })
    }

    #[test]
    fn the_cameras_are_read_from_the_hello() {
        let cameras = hello("1920x1080@30,1280x720@30", "4000x3000@30");
        assert_eq!(
            cameras.modes(Facing::Front),
            [mode(1920, 1080, 30), mode(1280, 720, 30)]
        );
        assert_eq!(cameras.modes(Facing::Back), [mode(4000, 3000, 30)]);
        assert!(cameras.has(Facing::Back));
    }

    #[test]
    fn what_does_not_read_is_left_out_and_nothing_means_no_camera() {
        let cameras = hello("junk,1280x720@30,0x0@0,1280x720,99999x720@30", "");
        assert_eq!(cameras.modes(Facing::Front), [mode(1280, 720, 30)]);
        assert!(!cameras.has(Facing::Back));
        assert!(Cameras::from_hello(|_| None).is_empty());
    }

    #[test]
    fn a_device_cannot_make_the_list_grow_without_end() {
        let list = vec!["640x480@30"; 500].join(",");
        assert_eq!(hello(&list, "").modes(Facing::Front).len(), MAX_MODES);
    }

    #[test]
    fn the_camera_asked_for_is_used_or_the_other_one() {
        let both = hello("1280x720@30", "1280x720@30");
        assert_eq!(both.resolve(Facing::Back), Some(Facing::Back));
        let only_back = hello("", "1280x720@30");
        assert_eq!(only_back.resolve(Facing::Front), Some(Facing::Back));
        assert_eq!(hello("", "").resolve(Facing::Front), None);
    }

    #[test]
    fn the_mode_closest_to_720p_at_30_is_chosen() {
        let cameras = hello("3840x2160@30,1920x1080@30,1280x720@30,640x480@30", "");
        assert_eq!(cameras.choose(Facing::Front), Some(mode(1280, 720, 30)));
        // No 720p: the nearest in height, not the biggest.
        let cameras = hello("3840x2160@30,1920x1080@30,1600x900@30", "");
        assert_eq!(cameras.choose(Facing::Front), Some(mode(1600, 900, 30)));
        let cameras = hello("1920x1440@30,1280x960@30,640x480@30", "");
        assert_eq!(cameras.choose(Facing::Front), Some(mode(1280, 960, 30)));
    }

    #[test]
    fn a_16_by_9_mode_wins_over_a_4_by_3_one_that_is_closer_in_height() {
        // The 4:3 one would be shown with bars at the sides.
        let cameras = hello("1920x1080@30,1280x960@30,1440x1080@30", "");
        assert_eq!(cameras.choose(Facing::Front), Some(mode(1920, 1080, 30)));
        // A cut 1080p, as some encoders ask for, still counts as 16:9.
        let cameras = hello("1920x1088@30,1280x960@30", "");
        assert_eq!(cameras.choose(Facing::Front), Some(mode(1920, 1088, 30)));
    }

    #[test]
    fn a_smooth_mode_wins_over_a_slow_one_that_fits_better() {
        let cameras = hello("1280x720@15,1920x1080@30", "");
        assert_eq!(cameras.choose(Facing::Front), Some(mode(1920, 1080, 30)));
        // With nothing smooth to offer, the slow one is better than nothing.
        let cameras = hello("1280x720@15", "");
        assert_eq!(cameras.choose(Facing::Front), Some(mode(1280, 720, 15)));
        assert_eq!(hello("", "").choose(Facing::Front), None);
    }

    #[test]
    fn a_4_by_3_mode_does_not_beat_the_16_by_9_one_of_the_same_height() {
        let cameras = hello("960x720@30,1280x720@30", "");
        assert_eq!(cameras.choose(Facing::Front), Some(mode(1280, 720, 30)));
    }

    #[test]
    fn what_the_computer_says_is_a_kind_and_a_length() {
        let config = Config {
            facing: Facing::Back,
            mode: mode(1280, 720, 30),
            kbps: 3000,
        };
        let bytes = ToDevice::Config(config).encode();
        assert_eq!(bytes[0], TO_CONFIG);
        let len = u32::from_le_bytes(bytes[1..5].try_into().unwrap()) as usize;
        assert_eq!(len, bytes.len() - HEADER);
        assert_eq!(
            std::str::from_utf8(&bytes[HEADER..]).unwrap(),
            "facing=back\nwidth=1280\nheight=720\nfps=30\nkbps=3000\n"
        );
        assert_eq!(
            ToDevice::Bitrate(2500).encode(),
            [TO_BITRATE, 4, 0, 0, 0, 0xC4, 0x09, 0, 0]
        );
        assert_eq!(ToDevice::KeyFrame.encode(), [TO_KEY_FRAME, 0, 0, 0, 0]);
    }

    fn sample() -> Vec<FromDevice> {
        vec![
            FromDevice::Started(mode(1280, 720, 30)),
            FromDevice::Rotation(90),
            FromDevice::Frame {
                micros: 1_234_567,
                key: true,
                data: vec![0, 0, 0, 1, 0x67, 1, 2, 3],
            },
            FromDevice::Frame {
                micros: 1_267_900,
                key: false,
                data: vec![0, 0, 0, 1, 0x41],
            },
        ]
    }

    #[test]
    fn messages_survive_being_split_anywhere() {
        let wire: Vec<u8> = sample().iter().flat_map(FromDevice::encode).collect();
        for cut in 0..wire.len() {
            let mut decoder = Decoder::default();
            let mut got = decoder.push(&wire[..cut]).unwrap();
            got.extend(decoder.push(&wire[cut..]).unwrap());
            assert_eq!(got, sample(), "split at {cut}");
        }
    }

    #[test]
    fn a_kind_from_a_newer_app_is_skipped() {
        let mut wire = message(99, b"something new");
        wire.extend(FromDevice::Rotation(180).encode());
        let got = Decoder::default().push(&wire).unwrap();
        assert_eq!(got, [FromDevice::Rotation(180)]);
    }

    #[test]
    fn a_turn_that_is_not_a_quarter_turn_means_nothing_and_is_skipped() {
        for degrees in [45, 360, 450] {
            let got = Decoder::default()
                .push(&FromDevice::Rotation(degrees).encode())
                .unwrap();
            assert_eq!(got, [], "{degrees}");
        }
    }

    #[test]
    fn a_corrupt_stream_is_refused() {
        // Longer than any message may be.
        let mut huge = vec![FROM_FRAME];
        huge.extend_from_slice(&(MAX_PAYLOAD as u32 + 1).to_le_bytes());
        assert!(Decoder::default().push(&huge).is_none());
        // A frame too short to hold its own header.
        assert!(Decoder::default()
            .push(&message(FROM_FRAME, &[1, 2, 3]))
            .is_none());
        // A rotation too short to hold its number.
        assert!(Decoder::default()
            .push(&message(FROM_ROTATION, &[90]))
            .is_none());
        // A start that is not a mode.
        assert!(Decoder::default()
            .push(&message(FROM_STARTED, b"big"))
            .is_none());
    }

    mod from_anywhere {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            /// Whatever arrives, however it is cut, reading it never panics and never keeps
            /// more than a message's worth waiting.
            #[test]
            fn bytes_that_make_no_sense_are_refused_not_fatal(
                chunks in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..64), 0..16)
            ) {
                let mut decoder = Decoder::default();
                for chunk in chunks {
                    if decoder.push(&chunk).is_none() {
                        break;
                    }
                    prop_assert!(decoder.pending.len() <= HEADER + MAX_PAYLOAD);
                }
            }

            /// A hello's camera list is read without panicking, and every mode that is kept is
            /// one that makes sense.
            #[test]
            fn any_camera_list_is_read_or_dropped(list in "[0-9x@, a-z]{0,120}") {
                let cameras = Cameras::from_hello(|key| (key == "camera.front").then(|| list.clone()));
                for m in cameras.modes(Facing::Front) {
                    prop_assert!((16..=8192).contains(&m.width) && (16..=8192).contains(&m.height));
                    prop_assert!((1..=120).contains(&m.fps));
                }
            }
        }
    }
}
