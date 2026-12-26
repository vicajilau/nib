use super::Frame;
use super::HEADER;
use super::MAX_PAYLOAD;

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
