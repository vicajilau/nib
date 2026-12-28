//! Proof that a connection to one of this computer's local ports comes from Nib itself.
//!
//! The servers for video, input, sound and microphone listen on loopback, which every program
//! on the computer can reach, whoever runs it. Each stream therefore has a random token that
//! only this process knows: the multiplexer, the one legitimate client, sends it as the first
//! bytes of every connection it makes, and a server drops any connection that does not.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

/// How many bytes the token has.
pub const TOKEN_LEN: usize = 16;
/// How long a new connection has to present the token before it is dropped.
const PRESENT_WITHIN: Duration = Duration::from_secs(2);
/// How many connections may be waiting to present their token at once. Anything beyond is
/// dropped straight away, so a program that opens connections and says nothing cannot cost a
/// thread each.
const MAX_WAITING: usize = 16;

static WAITING: AtomicUsize = AtomicUsize::new(0);

/// The secret a connection to a local port must start with. It lives in memory only and is
/// never written to a file or to the log.
#[derive(Clone)]
pub struct Token([u8; TOKEN_LEN]);

impl Token {
    /// A new token from the system's random source.
    pub fn generate() -> std::io::Result<Self> {
        let mut bytes = [0u8; TOKEN_LEN];
        std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
        Ok(Self(bytes))
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn from_bytes(bytes: [u8; TOKEN_LEN]) -> Self {
        Self(bytes)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn as_bytes(&self) -> &[u8; TOKEN_LEN] {
        &self.0
    }

    /// Whether `presented` is the token, compared in a time that does not depend on how much
    /// of it matches.
    pub fn matches(&self, presented: &[u8; TOKEN_LEN]) -> bool {
        self.0
            .iter()
            .zip(presented)
            .fold(0u8, |diff, (a, b)| diff | (a ^ b))
            == 0
    }

    /// Sends the token, the first thing a client says on a connection.
    pub fn present(&self, stream: &mut TcpStream) -> std::io::Result<()> {
        stream.write_all(&self.0)
    }

    /// Reads and checks the token from a new connection, waiting a short while for it.
    pub fn accept(&self, stream: &mut TcpStream) -> bool {
        let mut presented = [0u8; TOKEN_LEN];
        let ok = stream.set_read_timeout(Some(PRESENT_WITHIN)).is_ok()
            && stream.read_exact(&mut presented).is_ok()
            && self.matches(&presented);
        ok && stream.set_read_timeout(None).is_ok()
    }

    /// Like [`Token::accept`] for async code.
    pub async fn accept_async(&self, stream: &mut tokio::net::TcpStream) -> bool {
        use tokio::io::AsyncReadExt;
        let mut presented = [0u8; TOKEN_LEN];
        let read = tokio::time::timeout(PRESENT_WITHIN, stream.read_exact(&mut presented)).await;
        matches!(read, Ok(Ok(_))) && self.matches(&presented)
    }
}

/// Checks the token of a new connection on a thread of its own, so one that stays silent does
/// not hold up the connections after it, and hands the connection to `accepted` if it passes.
/// A connection that fails, or that arrives while too many are waiting, is closed.
pub fn verify_then(
    token: &Token,
    mut stream: TcpStream,
    accepted: impl FnOnce(TcpStream) + Send + 'static,
) {
    if WAITING.fetch_add(1, Ordering::SeqCst) >= MAX_WAITING {
        WAITING.fetch_sub(1, Ordering::SeqCst);
        tracing::warn!("Too many connections waiting to present their token; dropping one");
        return;
    }
    let token = token.clone();
    thread::spawn(move || {
        let ok = token.accept(&mut stream);
        WAITING.fetch_sub(1, Ordering::SeqCst);
        if ok {
            accepted(stream);
        } else {
            tracing::warn!("Refused a connection to a local port that did not present the token");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::mpsc;

    fn pair() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (server, _) = listener.accept().unwrap();
        (client, server)
    }

    #[test]
    fn tokens_are_random_and_the_right_size() {
        let (a, b) = (Token::generate().unwrap(), Token::generate().unwrap());
        assert_eq!(a.as_bytes().len(), TOKEN_LEN);
        assert!(!a.matches(b.as_bytes()));
    }

    #[test]
    fn only_the_whole_token_matches() {
        let token = Token::from_bytes([7; TOKEN_LEN]);
        assert!(token.matches(&[7; TOKEN_LEN]));
        for i in 0..TOKEN_LEN {
            let mut wrong = [7; TOKEN_LEN];
            wrong[i] ^= 1;
            assert!(!token.matches(&wrong), "byte {i}");
        }
    }

    #[test]
    fn the_right_token_is_accepted_and_what_follows_is_left_to_read() {
        let token = Token::from_bytes([1; TOKEN_LEN]);
        let (mut client, mut server) = pair();
        token.present(&mut client).unwrap();
        client.write_all(b"data").unwrap();
        assert!(token.accept(&mut server));
        let mut rest = [0u8; 4];
        server.read_exact(&mut rest).unwrap();
        assert_eq!(&rest, b"data");
    }

    #[test]
    fn a_wrong_token_is_refused() {
        let token = Token::from_bytes([1; TOKEN_LEN]);
        let (mut client, mut server) = pair();
        client.write_all(&[2; TOKEN_LEN]).unwrap();
        assert!(!token.accept(&mut server));
    }

    #[test]
    fn closing_before_the_whole_token_is_refused() {
        let token = Token::from_bytes([1; TOKEN_LEN]);
        let (mut client, mut server) = pair();
        client.write_all(&[1; TOKEN_LEN - 1]).unwrap();
        drop(client);
        assert!(!token.accept(&mut server));
    }

    #[test]
    fn staying_silent_is_refused_after_the_deadline() {
        let token = Token::from_bytes([1; TOKEN_LEN]);
        let (_client, mut server) = pair();
        let started = std::time::Instant::now();
        assert!(!token.accept(&mut server));
        assert!(started.elapsed() >= PRESENT_WITHIN);
    }

    #[test]
    fn verify_then_hands_over_only_connections_that_pass() {
        let token = Token::from_bytes([3; TOKEN_LEN]);
        let (tx, rx) = mpsc::channel();

        let (mut bad_client, bad_server) = pair();
        bad_client.write_all(&[9; TOKEN_LEN]).unwrap();
        let sender = tx.clone();
        verify_then(&token, bad_server, move |_| sender.send("bad").unwrap());

        let (mut good_client, good_server) = pair();
        token.present(&mut good_client).unwrap();
        verify_then(&token, good_server, move |_| tx.send("good").unwrap());

        assert_eq!(rx.recv_timeout(Duration::from_secs(3)).unwrap(), "good");
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
    }

    #[test]
    fn a_silent_connection_does_not_hold_up_the_next() {
        let token = Token::from_bytes([3; TOKEN_LEN]);
        let (tx, rx) = mpsc::channel();
        let (_silent_client, silent_server) = pair();
        verify_then(&token, silent_server, |_| {});
        let (mut client, server) = pair();
        token.present(&mut client).unwrap();
        verify_then(&token, server, move |_| tx.send(()).unwrap());
        assert!(rx.recv_timeout(Duration::from_millis(800)).is_ok());
    }
}
