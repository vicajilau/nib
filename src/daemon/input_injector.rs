use crate::daemon::auth::Token;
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
    /// A key of the device's keyboard. It is the X11 keysym of the character or key, so any
    /// text can be typed whatever the computer's layout is.
    Key { keysym: u32, action: KeyAction },
    /// Whether the device's screen is in view. Not an input: it goes to whoever decides whether
    /// the video is worth encoding, and never to the computer's input.
    Visibility { visible: bool },
}

/// What happened to a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAction {
    /// Pressed and released again.
    Typed,
    /// Pressed, and held until it is released: a modifier waiting for the key it goes with.
    Down,
    /// Released, after a `Down`.
    Up,
}

/// What the typing side is told: a key, or that the connection the keys came over has ended and
/// whatever is still held must be let go, or it would stay pressed for good.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyEvent {
    /// One key, and what happened to it.
    Key { keysym: u32, action: KeyAction },
    /// The connection ended: let go of every key still held.
    ReleaseAll,
}

/// Whether `keysym` is something worth typing: a character, in the legacy ranges or as a
/// Unicode one, or one of the keys the device offers that are not characters. Anything else,
/// such as the right-hand modifiers or a nonsense value, is turned away rather than handed to
/// the compositor.
pub fn is_typeable(keysym: u32) -> bool {
    match keysym {
        // Latin-1 characters, which the legacy keysyms number as the characters themselves.
        0x20..=0x7e | 0xa0..=0xff => true,
        // Unicode characters, without the control ones, surrogates and what is past the end.
        0x0100_00a0..=0x0100_d7ff | 0x0100_e000..=0x0110_ffff => true,
        // Backspace, Tab, Return, Escape, Insert and Delete.
        0xff08 | 0xff09 | 0xff0d | 0xff1b | 0xff63 | 0xffff => true,
        // Home, the arrows, Page Up and Down, and End.
        0xff50..=0xff57 => true,
        // F1 to F12.
        0xffbe..=0xffc9 => true,
        // Shift, Control, Alt and Super, the left-hand ones.
        0xffe1 | 0xffe3 | 0xffe9 | 0xffeb => true,
        _ => false,
    }
}

/// Parses a 20-byte binary packet starting with magic header `0x53`.
///
/// ### Packet Layout (20 Bytes Little-Endian)
/// - `[0]`: Magic Header Byte (`0x53` = 'S')
/// - `[1]`: Event type code (`u8`)
/// - `[2..4]`: Finger slot ID or flags (`u16` LE)
/// - `[4..8]`: Parameter 1 (`f32` LE - `norm_x`; for a key, the keysym as a `u32` LE)
///
/// Event types `0x10`, `0x11` and `0x12` are a key typed, pressed and released.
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
        // The keysym is a whole number, so it is not read as the float the others are.
        0x10..=0x12 => {
            let keysym = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
            let action = match event_type {
                0x10 => KeyAction::Typed,
                0x11 => KeyAction::Down,
                _ => KeyAction::Up,
            };
            is_typeable(keysym).then_some(InputEvent::Key { keysym, action })
        }
        0x20 => Some(InputEvent::Visibility { visible: slot != 0 }),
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
        keys: mpsc::UnboundedSender<KeyEvent>,
        presence: mpsc::UnboundedSender<bool>,
        port: u16,
        token: Token,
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
                                let keys = keys.clone();
                                let presence = presence.clone();
                                let mut stop_rx_client = stop_rx.clone();
                                let token = token.clone();

                                tokio::spawn(async move {
                                    // Anything on loopback can connect; only Nib's own link may type.
                                    if !token.accept_async(&mut stream).await {
                                        tracing::warn!(
                                            "Refused an input connection that did not present the token"
                                        );
                                        return;
                                    }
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
                                                            // Typing goes through the portal, not libei.
                                                            let _ = match event {
                                                                InputEvent::Key { keysym, action } => keys
                                                                    .send(KeyEvent::Key { keysym, action })
                                                                    .is_ok(),
                                                                InputEvent::Visibility { visible } => {
                                                                    presence.send(visible).is_ok()
                                                                }
                                                                event => events.send(event).is_ok(),
                                                            };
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
                                    // However the connection ended, nothing it held stays held.
                                    let _ = keys.send(KeyEvent::ReleaseAll);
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
    #[test]
    fn the_shared_vectors_parse_to_the_events_they_name() {
        use crate::daemon::test_vectors::{of, unhex};
        for v in of("input") {
            let packet: [u8; PACKET_LEN] = unhex(v[4]).try_into().unwrap();
            let slot: i32 = v[1].parse().unwrap();
            let (first, y): (f32, f32) = (v[2].parse().unwrap_or(0.0), v[3].parse().unwrap());
            let keysym: u32 = v[2].parse().unwrap_or(0);
            let key = |action| InputEvent::Key { keysym, action };
            let expected = match v[0] {
                "touch_down" => InputEvent::TouchDown {
                    x: first,
                    y,
                    id: slot,
                },
                "touch_move" => InputEvent::TouchMove {
                    x: first,
                    y,
                    id: slot,
                },
                "touch_up" => InputEvent::TouchUp { id: slot },
                "stylus_down" => InputEvent::StylusDown { x: first, y },
                "stylus_move" => InputEvent::StylusMove { x: first, y },
                "stylus_up" => InputEvent::StylusUp { x: first, y },
                "key_typed" => key(KeyAction::Typed),
                "key_down" => key(KeyAction::Down),
                "key_up" => key(KeyAction::Up),
                "visible" => InputEvent::Visibility { visible: true },
                "hidden" => InputEvent::Visibility { visible: false },
                other => panic!("unknown input vector {other}"),
            };
            assert_eq!(parse_binary_packet(&packet), Some(expected), "{}", v[0]);
        }
    }

    use super::*;
    use std::time::Duration;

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

    /// A key packet, with the keysym where the other packets keep a float.
    fn key_packet(keysym: u32) -> [u8; PACKET_LEN] {
        let mut pkt = packet(0x10, 0, 0.0, 0.0);
        pkt[4..8].copy_from_slice(&keysym.to_le_bytes());
        pkt
    }

    #[test]
    fn a_key_packet_carries_the_keysym_as_a_whole_number() {
        // A Unicode keysym is far past what a float holds exactly.
        let keysym = 0x0100_0000 + 0x1f600;
        assert_eq!(
            parse_binary_packet(&key_packet(keysym)),
            Some(InputEvent::Key {
                keysym,
                action: KeyAction::Typed
            })
        );
        assert_eq!(
            parse_binary_packet(&key_packet(0x41)),
            Some(InputEvent::Key {
                keysym: 0x41,
                action: KeyAction::Typed
            })
        );
    }

    #[test]
    fn only_characters_and_the_editing_keys_are_typeable() {
        for keysym in [
            0x20,
            0x7e,
            0xe9,
            0xf1,
            0x0100_20ac,
            0x0101_f600,
            0xff08,
            0xff0d,
        ] {
            assert!(is_typeable(keysym), "{keysym:#x} should be typeable");
        }
        for keysym in [
            0x0,
            0x1f,
            0x7f,
            0x80,
            0x9f, // controls
            0xffe2,
            0xffe4,
            0xffea, // the right-hand modifiers
            0xff58,
            0xffca, // keys the device does not offer
            0x0100_d800,
            0x0100_dfff, // surrogates
            0x0111_0000,
            0xffff_ffff, // past the end of Unicode
        ] {
            assert!(!is_typeable(keysym), "{keysym:#x} should be refused");
        }
    }

    #[test]
    fn the_event_type_says_whether_a_key_is_typed_pressed_or_released() {
        for (event_type, action) in [
            (0x10, KeyAction::Typed),
            (0x11, KeyAction::Down),
            (0x12, KeyAction::Up),
        ] {
            let mut pkt = key_packet(0xffe3);
            pkt[1] = event_type;
            assert_eq!(
                parse_binary_packet(&pkt),
                Some(InputEvent::Key {
                    keysym: 0xffe3,
                    action
                })
            );
        }
    }

    #[test]
    fn a_key_that_is_not_typeable_is_dropped_and_the_next_packet_still_read() {
        let mut buffer = Vec::new();
        buffer.extend_from_slice(&key_packet(0xffe2));
        buffer.extend_from_slice(&key_packet(0x61));
        buffer.extend_from_slice(&packet(0x01, 1, 0.5, 0.5));

        let batch = drain_packets(&mut buffer);

        assert_eq!(
            batch,
            vec![
                InputEvent::Key {
                    keysym: 0x61,
                    action: KeyAction::Typed
                },
                InputEvent::TouchDown {
                    x: 0.5,
                    y: 0.5,
                    id: 1
                }
            ]
        );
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
    fn free_port() -> u16 {
        std::net::TcpListener::bind(("127.0.0.1", 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }

    /// A running server and what it forwards.
    fn serve(
        token: &Token,
    ) -> (
        InputServer,
        u16,
        mpsc::UnboundedReceiver<InputEvent>,
        mpsc::UnboundedReceiver<KeyEvent>,
        mpsc::UnboundedReceiver<bool>,
    ) {
        let (events, events_rx) = mpsc::unbounded_channel();
        let (keys, keys_rx) = mpsc::unbounded_channel();
        let (presence, presence_rx) = mpsc::unbounded_channel();
        let port = free_port();
        let server = InputServer::start(events, keys, presence, port, token.clone()).unwrap();
        (server, port, events_rx, keys_rx, presence_rx)
    }

    #[tokio::test]
    async fn keys_from_a_connection_without_the_token_are_dropped() {
        use tokio::io::AsyncWriteExt;
        let token = Token::from_bytes([4; crate::daemon::auth::TOKEN_LEN]);
        let (mut server, port, mut events, mut keys, _presence) = serve(&token);
        let mut stranger = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        stranger.write_all(&key_packet(0x61)).await.unwrap();
        stranger
            .write_all(&packet(0x01, 1, 0.5, 0.5))
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(keys.try_recv().is_err(), "a key was typed");
        assert!(events.try_recv().is_err(), "a touch was injected");
        server.stop();
    }

    #[tokio::test]
    async fn keys_from_a_connection_with_the_wrong_token_are_dropped() {
        use tokio::io::AsyncWriteExt;
        let token = Token::from_bytes([4; crate::daemon::auth::TOKEN_LEN]);
        let (mut server, port, _events, mut keys, _presence) = serve(&token);
        let mut stranger = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        stranger
            .write_all(&[5; crate::daemon::auth::TOKEN_LEN])
            .await
            .unwrap();
        stranger.write_all(&key_packet(0x61)).await.unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(keys.try_recv().is_err(), "a key was typed");
        server.stop();
    }

    #[tokio::test]
    async fn events_from_a_connection_with_the_token_are_forwarded() {
        use tokio::io::AsyncWriteExt;
        let token = Token::from_bytes([4; crate::daemon::auth::TOKEN_LEN]);
        let (mut server, port, mut events, mut keys, _presence) = serve(&token);
        let mut ours = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        ours.write_all(token.as_bytes()).await.unwrap();
        ours.write_all(&key_packet(0x61)).await.unwrap();
        ours.write_all(&packet(0x03, 7, 0.5, 0.5)).await.unwrap();
        let key = tokio::time::timeout(Duration::from_secs(2), keys.recv())
            .await
            .unwrap();
        assert!(matches!(key, Some(KeyEvent::Key { keysym: 0x61, .. })));
        let touch = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap();
        assert_eq!(touch, Some(InputEvent::TouchUp { id: 7 }));
        server.stop();
    }

    #[test]
    fn a_visibility_packet_says_whether_the_screen_is_in_view() {
        assert_eq!(
            parse_binary_packet(&packet(0x20, 1, 0.0, 0.0)),
            Some(InputEvent::Visibility { visible: true })
        );
        assert_eq!(
            parse_binary_packet(&packet(0x20, 0, 0.0, 0.0)),
            Some(InputEvent::Visibility { visible: false })
        );
    }

    #[tokio::test]
    async fn visibility_goes_to_the_presence_channel_and_never_to_the_input() {
        use tokio::io::AsyncWriteExt;
        let token = Token::from_bytes([4; crate::daemon::auth::TOKEN_LEN]);
        let (mut server, port, mut events, mut keys, mut presence) = serve(&token);
        let mut ours = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        ours.write_all(token.as_bytes()).await.unwrap();
        ours.write_all(&packet(0x20, 0, 0.0, 0.0)).await.unwrap();
        ours.write_all(&packet(0x20, 1, 0.0, 0.0)).await.unwrap();
        let first = tokio::time::timeout(Duration::from_secs(2), presence.recv())
            .await
            .unwrap();
        let second = tokio::time::timeout(Duration::from_secs(2), presence.recv())
            .await
            .unwrap();
        assert_eq!((first, second), (Some(false), Some(true)));
        assert!(events.try_recv().is_err(), "it reached the touch input");
        assert!(keys.try_recv().is_err(), "it reached the keyboard");
        server.stop();
    }

    #[tokio::test]
    async fn visibility_from_a_connection_without_the_token_is_ignored() {
        use tokio::io::AsyncWriteExt;
        let token = Token::from_bytes([4; crate::daemon::auth::TOKEN_LEN]);
        let (mut server, port, _events, _keys, mut presence) = serve(&token);
        let mut stranger = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        stranger
            .write_all(&packet(0x20, 0, 0.0, 0.0))
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(presence.try_recv().is_err());
        server.stop();
    }
}
