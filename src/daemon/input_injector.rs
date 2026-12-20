use crate::daemon::DaemonError;
use tokio::io::AsyncReadExt;
use tokio::net::TcpListener;
use tokio::sync::{mpsc, watch};

/// Magic byte header prefix identifying a valid binary input packet ('S' = 0x53).
pub const BINARY_MAGIC_HEADER: u8 = 0x53;

/// Wire size of one binary input packet.
pub const PACKET_LEN: usize = 20;

/// Input events sent by the client. Coordinates are normalized to 0.0..1.0 of its screen.
#[derive(Debug, Clone, PartialEq)]
pub enum InputEvent {
    /// A finger touched the screen. `id` is its slot while it stays down.
    TouchDown { x: f32, y: f32, id: i32 },
    /// A finger moved.
    TouchMove { x: f32, y: f32, id: i32 },
    /// A finger lifted.
    TouchUp { id: i32 },
    /// The stylus made contact.
    StylusDown { x: f32, y: f32 },
    /// The stylus moved, in contact or hovering.
    StylusMove { x: f32, y: f32 },
    /// The stylus lifted.
    StylusUp { x: f32, y: f32 },
}

/// Parses a 20-byte binary packet starting with magic header `0x53`.
///
/// ### Packet Layout (20 Bytes Little-Endian)
/// - `[0]`: Magic Header Byte (`0x53` = 'S')
/// - `[1]`: Event type code (`u8`)
/// - `[2..4]`: Finger slot ID or flags (`u16` LE)
/// - `[4..8]`: Parameter 1 (`f32` LE - `norm_x`)
/// - `[8..12]`: Parameter 2 (`f32` LE - `norm_y`)
/// - `[12..20]`: Stylus pressure and tilt, which nothing on the host can forward yet
pub fn parse_binary_packet(bytes: &[u8; PACKET_LEN]) -> Option<InputEvent> {
    if bytes[0] != BINARY_MAGIC_HEADER {
        return None;
    }

    let event_type = bytes[1];
    let slot = u16::from_le_bytes([bytes[2], bytes[3]]) as i32;
    let param1 = f32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    let param2 = f32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    match event_type {
        0x01 => Some(InputEvent::TouchDown {
            x: param1,
            y: param2,
            id: slot,
        }),
        0x02 => Some(InputEvent::TouchMove {
            x: param1,
            y: param2,
            id: slot,
        }),
        0x03 => Some(InputEvent::TouchUp { id: slot }),
        0x04 => Some(InputEvent::StylusDown {
            x: param1,
            y: param2,
        }),
        0x05 => Some(InputEvent::StylusMove {
            x: param1,
            y: param2,
        }),
        0x06 => Some(InputEvent::StylusUp {
            x: param1,
            y: param2,
        }),
        _ => None,
    }
}

/// Drains every complete packet from the front of `buffer` into a batch of events, leaving any
/// trailing partial packet in place for the next socket read.
///
/// Scans with an index and drains once at the end. Dropping resync bytes one at a time with
/// `Vec::remove(0)` shifted the entire remaining buffer per byte, which is quadratic against a
/// desynced stream - precisely the case where the buffer is already long. Discarded bytes are
/// counted and reported once instead of one warning per byte, for the same reason.
fn drain_packets(buffer: &mut Vec<u8>) -> Vec<InputEvent> {
    let mut batch: Vec<InputEvent> = Vec::new();
    let mut offset = 0;
    let mut discarded = 0usize;

    while offset < buffer.len() {
        if buffer[offset] != BINARY_MAGIC_HEADER {
            offset += 1;
            discarded += 1;
            continue;
        }
        if buffer.len() - offset < PACKET_LEN {
            break; // Need more bytes
        }
        let mut pkt_bytes = [0u8; PACKET_LEN];
        pkt_bytes.copy_from_slice(&buffer[offset..offset + PACKET_LEN]);
        offset += PACKET_LEN;

        match parse_binary_packet(&pkt_bytes) {
            Some(event) => batch.push(event),
            None => tracing::warn!("Invalid binary packet received"),
        }
    }

    if discarded > 0 {
        tracing::warn!(
            "Discarded {} byte(s) while resyncing input stream",
            discarded
        );
    }
    buffer.drain(..offset);
    batch
}

/// Asynchronous TCP server listener accepting remote input client socket connections.
pub struct InputServer {
    stop_tx: Option<watch::Sender<bool>>,
}

impl InputServer {
    /// Starts listening for input connections on `port`, forwarding their events to `events`.
    pub fn start(
        events: mpsc::UnboundedSender<InputEvent>,
        port: u16,
    ) -> Result<Self, DaemonError> {
        let listener = std::net::TcpListener::bind(("127.0.0.1", port))?;
        listener.set_nonblocking(true)?;
        let listener = TcpListener::from_std(listener)?;
        tracing::info!("Listening for input events on 127.0.0.1:{}", port);
        let (stop_tx, mut stop_rx) = watch::channel(false);

        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = stop_rx.changed() => {
                        if *stop_rx.borrow() {
                            tracing::info!("Stopping Input Event TCP Listener");
                            break;
                        }
                    }
                    accept_res = listener.accept() => {
                        match accept_res {
                            Ok((mut stream, peer)) => {
                                tracing::info!("Input Client Connected from {}", peer);
                                let events = events.clone();
                                let mut stop_rx_client = stop_rx.clone();

                                tokio::spawn(async move {
                                    let mut buffer = Vec::with_capacity(4096);
                                    let mut temp_buf = [0u8; 4096];

                                    loop {
                                        tokio::select! {
                                            _ = stop_rx_client.changed() => {
                                                if *stop_rx_client.borrow() { break; }
                                            }
                                            read_res = stream.read(&mut temp_buf) => {
                                                match read_res {
                                                    Ok(0) => {
                                                        tracing::info!("Input Client Disconnected");
                                                        break;
                                                    }
                                                    Ok(n) => {
                                                        buffer.extend_from_slice(&temp_buf[..n]);

                                                        for event in drain_packets(&mut buffer) {
                                                            let _ = events.send(event);
                                                        }
                                                    }
                                                    Err(e) => {
                                                        tracing::warn!("Error reading input socket: {}", e);
                                                        break;
                                                    }
                                                }
                                            }
                                        }
                                    }
                                });
                            }
                            Err(e) => {
                                tracing::warn!("Failed to accept input socket connection: {}", e);
                            }
                        }
                    }
                }
            }
        });

        Ok(Self {
            stop_tx: Some(stop_tx),
        })
    }

    /// Stops the input TCP socket server.
    pub fn stop(&mut self) {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds one wire packet with the given type, slot and first two float parameters.
    fn packet(event_type: u8, slot: u16, p1: f32, p2: f32) -> [u8; PACKET_LEN] {
        let mut pkt = [0u8; PACKET_LEN];
        pkt[0] = BINARY_MAGIC_HEADER;
        pkt[1] = event_type;
        pkt[2..4].copy_from_slice(&slot.to_le_bytes());
        pkt[4..8].copy_from_slice(&p1.to_le_bytes());
        pkt[8..12].copy_from_slice(&p2.to_le_bytes());
        pkt
    }

    #[test]
    fn drain_packets_consumes_whole_packets_and_keeps_the_partial_tail() {
        let mut buffer = Vec::new();
        buffer.extend_from_slice(&packet(0x01, 1, 0.5, 0.5));
        buffer.extend_from_slice(&packet(0x03, 1, 0.5, 0.5));
        // A third packet that arrived only half way.
        buffer.extend_from_slice(&packet(0x01, 2, 0.25, 0.25)[..9]);

        let batch = drain_packets(&mut buffer);

        assert_eq!(batch.len(), 2);
        assert_eq!(
            buffer.len(),
            9,
            "partial packet must survive for the next read"
        );
        assert_eq!(buffer[0], BINARY_MAGIC_HEADER);
    }

    #[test]
    fn drain_packets_resyncs_past_garbage_without_losing_the_next_packet() {
        let mut buffer = vec![0x00, 0xff, 0x12];
        buffer.extend_from_slice(&packet(0x03, 7, 0.5, 0.5));

        let batch = drain_packets(&mut buffer);

        assert_eq!(
            batch,
            vec![InputEvent::TouchUp { id: 7 }],
            "the packet after the garbage must still be parsed"
        );
        assert!(buffer.is_empty());
    }

    #[test]
    fn drain_packets_leaves_an_empty_buffer_untouched() {
        let mut buffer = Vec::new();
        assert!(drain_packets(&mut buffer).is_empty());
        assert!(buffer.is_empty());
    }

    #[test]
    fn test_parse_binary_touch_down() {
        let mut pkt = [0u8; 20];
        pkt[0] = BINARY_MAGIC_HEADER;
        pkt[1] = 0x01; // TOUCH_DOWN
        pkt[2..4].copy_from_slice(&1u16.to_le_bytes()); // slot 1
        pkt[4..8].copy_from_slice(&0.5f32.to_le_bytes()); // x
        pkt[8..12].copy_from_slice(&0.75f32.to_le_bytes()); // y

        let event = parse_binary_packet(&pkt).expect("Should parse touch down packet");
        assert_eq!(
            event,
            InputEvent::TouchDown {
                x: 0.5,
                y: 0.75,
                id: 1
            }
        );
    }

    #[test]
    fn test_parse_binary_stylus_down() {
        let mut pkt = [0u8; 20];
        pkt[0] = BINARY_MAGIC_HEADER;
        pkt[1] = 0x04; // STYLUS_DOWN
        pkt[4..8].copy_from_slice(&0.25f32.to_le_bytes()); // x
        pkt[8..12].copy_from_slice(&0.60f32.to_le_bytes()); // y
        pkt[12..16].copy_from_slice(&0.85f32.to_le_bytes()); // pressure
        pkt[16..20].copy_from_slice(&15.0f32.to_le_bytes()); // tilt_x

        let event = parse_binary_packet(&pkt).expect("Should parse stylus down packet");
        assert_eq!(event, InputEvent::StylusDown { x: 0.25, y: 0.60 });
    }

    #[test]
    fn test_parse_binary_invalid_magic() {
        let mut pkt = [0u8; 20];
        pkt[0] = 0x00; // Invalid magic
        assert_eq!(parse_binary_packet(&pkt), None);
    }
}
