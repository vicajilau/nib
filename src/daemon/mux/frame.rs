//! What the computer and the device say to each other on the link: the frames, how they are
//! written and read back, and the device's greeting.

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
}
