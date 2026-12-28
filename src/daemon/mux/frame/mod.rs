//! What the computer and the device say to each other on the link: the frames, how they are
//! written and read back, and the device's greeting.

mod decoder;
mod device_hello;
pub use decoder::Decoder;
pub use device_hello::DeviceHello;
/// The most one frame may carry; a stream that claims more is corrupt.
pub const MAX_PAYLOAD: usize = 1 << 20;

/// What one end tells the other, in order, on the single pipe all connections share.
#[derive(Debug, PartialEq, Eq)]
pub enum Frame {
    /// Device to host, once: what the host needs to know about the device (`key=value` lines).
    Hello(Vec<u8>),
    /// Device to host: a connection was accepted on one of the app's ports.
    Open { channel: u32, port: u16 },
    /// Bytes for a connection, either way.
    Data { channel: u32, payload: Vec<u8> },
    /// A connection ended, either way.
    Close { channel: u32 },
}

pub const HEADER: usize = 9;

/// The kind byte of a data frame on the wire.
pub(super) const KIND_DATA: u8 = 3;

impl Frame {
    /// The bytes that carry this frame on the wire.
    pub fn encode(&self) -> Vec<u8> {
        let (kind, channel, payload): (u8, u32, Vec<u8>) = match self {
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
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let wire: Vec<u8> = frames.iter().flat_map(Frame::encode).collect();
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
        let hello =
            DeviceHello::parse(b"name=Redmi Pad 2 Pro\ntablet=1\nwidth=2560\nheight=1600\n");
        assert_eq!(
            hello,
            Some(DeviceHello {
                name: "Redmi Pad 2 Pro".into(),
                is_tablet: true,
                width: 2560,
                height: 1600,
                id: None,
                cameras: Default::default(),
            })
        );
        assert_eq!(DeviceHello::parse(b"name=Phone\n"), None);
    }

    #[test]
    fn hello_carries_the_cameras_that_read_and_none_for_an_app_that_says_nothing() {
        use crate::daemon::camera::Facing;
        let hello = DeviceHello::parse(
            b"width=1\nheight=2\ncamera.front=1920x1080@30,1280x720@30\ncamera.back=junk\n",
        )
        .unwrap();
        assert!(hello.cameras.has(Facing::Front));
        assert!(!hello.cameras.has(Facing::Back));
        let older = DeviceHello::parse(b"width=1\nheight=2\n").unwrap();
        assert!(older.cameras.is_empty());
    }

    #[test]
    fn hello_carries_the_device_id_only_if_well_formed() {
        let with = |id: &str| {
            DeviceHello::parse(format!("name=P\nwidth=1\nheight=2\nid={id}\n").as_bytes())
                .unwrap()
                .id
        };
        assert_eq!(with("0123456789ABCDEF"), Some("0123456789abcdef".into()));
        assert_eq!(with("0123"), None);
        assert_eq!(with("zzzzzzzzzzzzzzzz"), None);
        assert_eq!(with(""), None);
    }

    mod from_anywhere {
        use super::*;
        use proptest::prelude::*;

        fn any_frame() -> impl Strategy<Value = Frame> {
            prop_oneof![
                proptest::collection::vec(any::<u8>(), 0..64).prop_map(Frame::Hello),
                (any::<u32>(), any::<u16>())
                    .prop_map(|(channel, port)| Frame::Open { channel, port }),
                (any::<u32>(), proptest::collection::vec(any::<u8>(), 0..256))
                    .prop_map(|(channel, payload)| Frame::Data { channel, payload }),
                any::<u32>().prop_map(|channel| Frame::Close { channel }),
            ]
        }

        proptest! {
            /// Whatever arrives, however it is cut, reading it never panics and never keeps more
            /// than a frame's worth waiting.
            #[test]
            fn bytes_that_make_no_sense_are_refused_not_fatal(
                chunks in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..64), 0..16)
            ) {
                let mut decoder = Decoder::default();
                for chunk in chunks {
                    if decoder.push(&chunk).is_none() {
                        break;
                    }
                }
            }

            /// What is written is what is read, whatever the pieces it arrives in.
            #[test]
            fn frames_come_out_as_they_went_in(
                frames in proptest::collection::vec(any_frame(), 0..8),
                cuts in proptest::collection::vec(1usize..40, 1..20),
            ) {
                let wire: Vec<u8> = frames.iter().flat_map(Frame::encode).collect();
                let mut decoder = Decoder::default();
                let mut got = Vec::new();
                let mut at = 0;
                for cut in cuts.iter().cycle() {
                    if at >= wire.len() {
                        break;
                    }
                    let end = (at + cut).min(wire.len());
                    got.extend(decoder.push(&wire[at..end]).expect("well formed"));
                    at = end;
                }
                prop_assert_eq!(got, frames);
            }

            /// A device id that is not exactly the start of a fingerprint is left out.
            #[test]
            fn only_a_well_formed_id_is_kept(id in "[0-9a-fA-Fg ]{0,20}") {
                let greeting = format!("width=1200\nheight=2000\nid={id}\n");
                let hello = DeviceHello::parse(greeting.as_bytes()).expect("size is there");
                let well_formed = id.trim().len() == 16
                    && id.trim().bytes().all(|b| b.is_ascii_hexdigit());
                prop_assert_eq!(hello.id.is_some(), well_formed);
            }

            /// A greeting is read without panicking, and the device id is only kept if it is
            /// exactly what a Wi-Fi fingerprint's start looks like.
            #[test]
            fn any_greeting_is_read_or_refused(bytes in proptest::collection::vec(any::<u8>(), 0..256)) {
                if let Some(hello) = DeviceHello::parse(&bytes) {
                    if let Some(id) = hello.id {
                        prop_assert_eq!(id.len(), 16);
                        prop_assert!(id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
                    }
                }
            }
        }
    }
}
