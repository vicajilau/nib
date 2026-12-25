//! The loopback port the device's app talks to: it greets a client that passed the token check,
//! and passes on what the app copies and what the computer copied.

use super::protocol::{read_clip, write_clip, Clip, SYNCING};
use crate::daemon::auth::{verify_then, Token};
use crate::daemon::sync::lock;
use std::io::{ErrorKind, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

#[derive(Default)]
struct Shared {
    /// The app's connection.
    client: Mutex<Option<TcpStream>>,
}

/// Sends copies to the app, from wherever the computer's clipboard is watched.
#[derive(Clone)]
pub struct Outgoing(Arc<Shared>);

impl Outgoing {
    /// Sends `clip` to the app if it is connected. Whether it was is the answer; a failed
    /// write drops the connection, which the app opens again by itself.
    pub fn send(&self, clip: &Clip) -> bool {
        let mut client = lock(&self.0.client);
        let Some(stream) = client.as_mut() else {
            return false;
        };
        if write_clip(stream, clip).is_ok() {
            return true;
        }
        if let Some(stream) = client.take() {
            let _ = stream.shutdown(Shutdown::Both);
        }
        false
    }
}

/// Serves the clipboard on a local port for as long as the stream lasts.
pub struct ClipboardServer {
    port: u16,
    shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
    accept: Option<JoinHandle<()>>,
}

impl ClipboardServer {
    /// Opens a free local port. Only a connection that starts with `token` is served. What the
    /// app copies comes out of the receiver.
    pub fn bind(token: Token) -> std::io::Result<(Self, Receiver<Clip>)> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let shared = Arc::new(Shared::default());
        let stop = Arc::new(AtomicBool::new(false));
        let (incoming, received) = mpsc::channel();

        let (accept_shared, accept_stop) = (shared.clone(), stop.clone());
        let accept = thread::spawn(move || {
            while !accept_stop.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let shared = accept_shared.clone();
                        let incoming = incoming.clone();
                        verify_then(&token, stream, move |stream| {
                            listen_to(&shared, stream, incoming)
                        });
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(20));
                    }
                    Err(e) => {
                        tracing::warn!("Clipboard listener error: {e}");
                        thread::sleep(Duration::from_millis(100));
                    }
                }
            }
        });
        Ok((
            Self {
                port,
                shared,
                stop,
                accept: Some(accept),
            },
            received,
        ))
    }

    /// The local port the clipboard is served on.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// A way to send copies to the app.
    pub fn outgoing(&self) -> Outgoing {
        Outgoing(self.shared.clone())
    }

    /// Closes the connection and gives the port back.
    pub fn shutdown(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(stream) = lock(&self.shared.client).take() {
            let _ = stream.shutdown(Shutdown::Both);
        }
        if let Some(accept) = self.accept.take() {
            let _ = accept.join();
        }
    }
}

impl Drop for ClipboardServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Greets the app and passes on what it copies until it goes. A newer connection takes over
/// from an older one.
fn listen_to(shared: &Arc<Shared>, mut stream: TcpStream, incoming: Sender<Clip>) {
    let _ = stream.set_nodelay(true);
    let Ok(mut reader) = stream.try_clone() else {
        return;
    };
    if stream.write_all(&[SYNCING]).is_err() {
        return;
    }
    if let Some(previous) = lock(&shared.client).replace(stream) {
        let _ = previous.shutdown(Shutdown::Both);
    }
    let shared = shared.clone();
    thread::spawn(move || {
        while let Ok(clip) = read_clip(&mut reader) {
            if incoming.send(clip).is_err() {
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
    });
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::protocol::{Item, PNG, TEXT};
    use super::*;
    use crate::daemon::auth::TOKEN_LEN;
    use std::io::Read;

    const PNG_BYTES: &[u8] = b"\x89PNG\r\n\x1a\nrest of the image";

    fn text(s: &str) -> Item {
        Item {
            mime: TEXT.into(),
            data: s.as_bytes().to_vec(),
        }
    }

    fn clip(items: Vec<Item>) -> Clip {
        Clip { items }
    }

    pub(in crate::daemon::clipboard) fn connect(port: u16, token: &Token) -> TcpStream {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        token.present(&mut stream).unwrap();
        stream
    }

    #[test]
    fn copies_go_both_ways_for_a_client_with_the_token() {
        let token = Token::from_bytes([7; TOKEN_LEN]);
        let (server, received) = ClipboardServer::bind(token.clone()).unwrap();
        let outgoing = server.outgoing();
        assert!(!outgoing.send(&clip(vec![text("nobody is listening")])));

        let mut app = connect(server.port(), &token);
        let mut greeting = [0u8; 1];
        app.read_exact(&mut greeting).unwrap();
        assert_eq!(greeting[0], SYNCING);

        let from_device = clip(vec![
            text("from the device"),
            Item {
                mime: PNG.into(),
                data: PNG_BYTES.to_vec(),
            },
        ]);
        write_clip(&mut app, &from_device).unwrap();
        assert_eq!(
            received.recv_timeout(Duration::from_secs(5)).unwrap(),
            from_device
        );

        let from_computer = clip(vec![text("from the computer")]);
        assert!(outgoing.send(&from_computer));
        assert_eq!(read_clip(&mut app).unwrap(), from_computer);
    }

    #[test]
    fn a_client_without_the_token_is_not_served() {
        let token = Token::from_bytes([7; TOKEN_LEN]);
        let (server, received) = ClipboardServer::bind(token).unwrap();
        let wrong = Token::from_bytes([8; TOKEN_LEN]);
        let mut app = connect(server.port(), &wrong);
        let mut greeting = [0u8; 1];
        assert!(app.read_exact(&mut greeting).is_err());
        assert!(received.recv_timeout(Duration::from_millis(200)).is_err());
        assert!(!server.outgoing().send(&clip(vec![text("x")])));
    }
}
