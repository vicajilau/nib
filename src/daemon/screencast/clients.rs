//! The device's connection for the video: who may take it, and which one gets the frames.

use crate::daemon::auth::{verify_then, Token};
use crate::daemon::sync::lock;
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

/// Makes `stream` the client the video goes to. A device that asks for the video wants it, so
/// the capture is woken if it was paused for a screen out of view: the device may have lost the
/// connection while it was, and then would wait for frames that are not coming.
fn take_client(
    active: &Mutex<Option<std::net::TcpStream>>,
    stream: std::net::TcpStream,
    wake: &tokio::sync::mpsc::UnboundedSender<bool>,
) {
    let _ = stream.set_nodelay(true);
    *lock(active) = Some(stream);
    let _ = wake.send(true);
}

/// Accepts the clients of the video on a thread of its own, until `stop` is set. A client that
/// starts with the token becomes the one the video goes to.
pub(super) fn serve_clients(
    listener: TcpListener,
    token: Token,
    client: Arc<Mutex<Option<TcpStream>>>,
    wake: tokio::sync::mpsc::UnboundedSender<bool>,
    stop: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        while !stop.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((stream, addr)) => {
                    let active = client.clone();
                    let wake = wake.clone();
                    verify_then(&token, stream, move |stream| {
                        tracing::info!("Video stream client connected from {}", addr);
                        take_client(&active, stream, &wake);
                    });
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(std::time::Duration::from_millis(20));
                }
                Err(e) => {
                    tracing::warn!("TCP listener error: {}", e);
                    thread::sleep(std::time::Duration::from_millis(100));
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_video_client_replaces_the_old_one_and_wakes_the_capture() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (wake, mut woken) = tokio::sync::mpsc::unbounded_channel();
        let active = Mutex::new(None);

        let _first_client = std::net::TcpStream::connect(addr).unwrap();
        let (first, _) = listener.accept().unwrap();
        take_client(&active, first, &wake);
        assert!(active.lock().unwrap().is_some());
        assert_eq!(woken.try_recv().ok(), Some(true));

        let _second_client = std::net::TcpStream::connect(addr).unwrap();
        let (second, _) = listener.accept().unwrap();
        let second_peer = second.peer_addr().unwrap();
        take_client(&active, second, &wake);
        assert_eq!(
            active
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .peer_addr()
                .unwrap(),
            second_peer
        );
        assert_eq!(woken.try_recv().ok(), Some(true));
    }
}
