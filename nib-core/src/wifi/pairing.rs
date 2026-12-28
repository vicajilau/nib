//! Pairing: the user confirms that both screens show the same six digits.
//!
//! Run over the TLS stream once it is up, while both sides are in pairing mode. It defeats a
//! machine in the middle that terminates TLS on each side with its own certificate: such a
//! machine can't make the two sides compute the same code except by luck (one in a million per
//! attempt), because the tablet commits to its nonce before it has seen the PC's, so neither
//! nonce can be tuned after the other is known.
//!
//! Wire format, every message `[type u8][length u8][payload]`:
//!
//! 1. tablet → PC  `COMMIT`  SHA-256("nib-pair-commit" ‖ nonce_tablet)
//! 2. PC → tablet  `NONCE`   nonce_pc (16 bytes)
//! 3. tablet → PC  `REVEAL`  nonce_tablet (16 bytes); the PC checks it against the commitment
//! 4. both compute the code and show it
//! 5. each → other `CONFIRM` 1 if the user said the codes match, else 0
//!
//! code = SHA-256("nib-pair-code" ‖ fingerprint_pc ‖ fingerprint_tablet ‖ nonce_pc ‖
//! nonce_tablet), first four bytes big-endian, modulo 1,000,000, as six digits.
//!
//! 6. tablet → PC `NAME`    the name to show for the device (at most 64 bytes of UTF-8), sent
//!    only after both confirmed
//! 7. PC → tablet `NAME`    the same for the computer, so the device can list it by name
//!
//! Pairing succeeds only when both sides confirm.

use super::identity::Fingerprint;
use sha2::{Digest, Sha256};
use std::io::{self, Read, Write};

const COMMIT: u8 = 0x10;
const NONCE: u8 = 0x11;
const REVEAL: u8 = 0x12;
const CONFIRM: u8 = 0x13;
const NAME: u8 = 0x14;
const MAX_NAME: usize = 64;

const NONCE_LEN: usize = 16;

/// Why the pairing exchange with a device stopped.
#[derive(Debug, thiserror::Error)]
pub enum PairError {
    /// The connection failed while pairing.
    #[error("pairing I/O failed: {0}")]
    Io(#[from] io::Error),
    /// The device sent something the protocol does not allow.
    #[error("the device broke the pairing protocol")]
    Protocol,
    /// What the device revealed does not match what it committed to earlier.
    #[error("the device changed its commitment, so pairing was stopped")]
    BadReveal,
}

fn random_nonce() -> io::Result<[u8; NONCE_LEN]> {
    let mut nonce = [0u8; NONCE_LEN];
    super::tls::provider()
        .secure_random
        .fill(&mut nonce)
        .map_err(|_| io::Error::other("no randomness available"))?;
    Ok(nonce)
}

fn commitment(nonce: &[u8; NONCE_LEN]) -> [u8; 32] {
    Sha256::new()
        .chain_update(b"nib-pair-commit")
        .chain_update(nonce)
        .finalize()
        .into()
}

/// The six digits both screens must show.
pub fn pairing_code(
    pc: &Fingerprint,
    tablet: &Fingerprint,
    nonce_pc: &[u8; NONCE_LEN],
    nonce_tablet: &[u8; NONCE_LEN],
) -> String {
    let digest = Sha256::new()
        .chain_update(b"nib-pair-code")
        .chain_update(pc.0)
        .chain_update(tablet.0)
        .chain_update(nonce_pc)
        .chain_update(nonce_tablet)
        .finalize();
    let value = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]) % 1_000_000;
    format!("{value:06}")
}

fn send<W: Write>(stream: &mut W, kind: u8, payload: &[u8]) -> io::Result<()> {
    let mut message = vec![kind, payload.len() as u8];
    message.extend_from_slice(payload);
    stream.write_all(&message)?;
    stream.flush()
}

/// Reads one message of exactly the expected type and length.
fn receive<R: Read>(stream: &mut R, kind: u8, len: usize) -> Result<Vec<u8>, PairError> {
    let mut header = [0u8; 2];
    stream.read_exact(&mut header)?;
    if header[0] != kind || header[1] as usize != len {
        return Err(PairError::Protocol);
    }
    let mut payload = vec![0u8; len];
    stream.read_exact(&mut payload)?;
    Ok(payload)
}

fn to_nonce(bytes: Vec<u8>) -> [u8; NONCE_LEN] {
    bytes.try_into().expect("length checked by receive")
}

/// The PC's half of steps 1 to 4. Returns the code to show the user.
pub fn pc_exchange<S: Read + Write>(
    stream: &mut S,
    pc: &Fingerprint,
    tablet: &Fingerprint,
) -> Result<String, PairError> {
    let commit = receive(stream, COMMIT, 32)?;
    let nonce_pc = random_nonce()?;
    send(stream, NONCE, &nonce_pc)?;
    let nonce_tablet = to_nonce(receive(stream, REVEAL, NONCE_LEN)?);
    if commitment(&nonce_tablet).as_slice() != commit.as_slice() {
        return Err(PairError::BadReveal);
    }
    Ok(pairing_code(pc, tablet, &nonce_pc, &nonce_tablet))
}

/// Step 5. Tells the device what the user answered and reads its answer. `true` only when both
/// said the codes match.
pub fn exchange_confirmation<S: Read + Write>(
    stream: &mut S,
    user_accepted: bool,
) -> Result<bool, PairError> {
    send(stream, CONFIRM, &[user_accepted as u8])?;
    let theirs = receive(stream, CONFIRM, 1)?;
    match theirs[0] {
        0 => Ok(false),
        1 => Ok(user_accepted),
        _ => Err(PairError::Protocol),
    }
}

/// Steps 6 and 7, sending side: a name to show for this end, cut to fit.
pub fn send_name<W: Write>(stream: &mut W, name: &str) -> io::Result<()> {
    let mut end = name.len().min(MAX_NAME);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    send(stream, NAME, &name.as_bytes()[..end])
}

/// Steps 6 and 7, receiving side: the name the other end asks to be shown as. It is display
/// text from a peer that was only just trusted, so it is cut, stripped of control characters and
/// never empty.
pub fn receive_name<R: Read>(stream: &mut R) -> Result<String, PairError> {
    let mut header = [0u8; 2];
    stream.read_exact(&mut header)?;
    let len = header[1] as usize;
    if header[0] != NAME || len > MAX_NAME {
        return Err(PairError::Protocol);
    }
    let mut payload = vec![0u8; len];
    stream.read_exact(&mut payload)?;
    let name: String = String::from_utf8_lossy(&payload)
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    let name = name.trim();
    Ok(if name.is_empty() {
        "Android device".to_string()
    } else {
        name.to_string()
    })
}

/// The device's half of steps 1 to 4. Returns the code to show the user.
pub fn device_exchange<S: Read + Write>(
    stream: &mut S,
    pc: &Fingerprint,
    device: &Fingerprint,
) -> Result<String, PairError> {
    let nonce_device = random_nonce()?;
    send(stream, COMMIT, &commitment(&nonce_device))?;
    let nonce_pc = to_nonce(receive(stream, NONCE, NONCE_LEN)?);
    send(stream, REVEAL, &nonce_device)?;
    Ok(pairing_code(pc, device, &nonce_pc, &nonce_device))
}

#[cfg(any(test, feature = "test-support"))]
pub mod tablet {
    //! The tablet's half, as the Android app implements it, under the name the tests use.
    use super::*;

    pub fn exchange<S: Read + Write>(
        stream: &mut S,
        pc: &Fingerprint,
        tablet: &Fingerprint,
    ) -> Result<String, PairError> {
        device_exchange(stream, pc, tablet)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixStream;
    use std::thread;

    fn fp(byte: u8) -> Fingerprint {
        Fingerprint([byte; 32])
    }

    #[test]
    fn code_has_a_fixed_known_value() {
        // The same inputs must give the same digits on Android.
        let code = pairing_code(&fp(1), &fp(2), &[3; NONCE_LEN], &[4; NONCE_LEN]);
        assert_eq!(code.len(), 6);
        assert!(code.bytes().all(|b| b.is_ascii_digit()));
        assert_eq!(
            code, "108806",
            "update the Android test vector if this changes"
        );
    }

    #[test]
    fn the_shared_vectors_give_the_same_commitments_and_codes() {
        use crate::test_vectors::{of, unhex};
        for v in of("commitment") {
            let nonce: [u8; NONCE_LEN] = unhex(v[0]).try_into().unwrap();
            assert_eq!(commitment(&nonce).to_vec(), unhex(v[1]), "{}", v[0]);
        }
        for v in of("pairing-code") {
            let fingerprint = |hex: &str| Fingerprint(unhex(hex).try_into().unwrap());
            let nonce = |hex: &str| -> [u8; NONCE_LEN] { unhex(hex).try_into().unwrap() };
            let code = pairing_code(
                &fingerprint(v[0]),
                &fingerprint(v[1]),
                &nonce(v[2]),
                &nonce(v[3]),
            );
            assert_eq!(code, v[4], "{}", v[0]);
        }
    }

    #[test]
    fn code_depends_on_every_input() {
        let base = pairing_code(&fp(1), &fp(2), &[3; NONCE_LEN], &[4; NONCE_LEN]);
        assert_ne!(
            base,
            pairing_code(&fp(9), &fp(2), &[3; NONCE_LEN], &[4; NONCE_LEN])
        );
        assert_ne!(
            base,
            pairing_code(&fp(1), &fp(9), &[3; NONCE_LEN], &[4; NONCE_LEN])
        );
        assert_ne!(
            base,
            pairing_code(&fp(1), &fp(2), &[9; NONCE_LEN], &[4; NONCE_LEN])
        );
        assert_ne!(
            base,
            pairing_code(&fp(1), &fp(2), &[3; NONCE_LEN], &[9; NONCE_LEN])
        );
    }

    #[test]
    fn honest_peers_see_the_same_code_and_both_confirm() {
        let (mut a, mut b) = UnixStream::pair().unwrap();
        let tablet = thread::spawn(move || {
            let code = tablet::exchange(&mut b, &fp(1), &fp(2)).unwrap();
            (code, exchange_confirmation(&mut b, true).unwrap())
        });
        let code = pc_exchange(&mut a, &fp(1), &fp(2)).unwrap();
        let confirmed = exchange_confirmation(&mut a, true).unwrap();
        let (tablet_code, tablet_confirmed) = tablet.join().unwrap();
        assert_eq!(code, tablet_code);
        assert!(confirmed && tablet_confirmed);
    }

    #[test]
    fn a_machine_in_the_middle_shows_different_codes() {
        // Each side believes the other is the interceptor: the fingerprints they hash differ.
        let (mut a, mut b) = UnixStream::pair().unwrap();
        let tablet = thread::spawn(move || tablet::exchange(&mut b, &fp(7), &fp(2)).unwrap());
        let pc_code = pc_exchange(&mut a, &fp(1), &fp(8)).unwrap();
        assert_ne!(pc_code, tablet.join().unwrap());
    }

    #[test]
    fn pairing_fails_when_either_user_rejects() {
        for (pc_says, tablet_says) in [(true, false), (false, true), (false, false)] {
            let (mut a, mut b) = UnixStream::pair().unwrap();
            let tablet = thread::spawn(move || exchange_confirmation(&mut b, tablet_says).unwrap());
            let confirmed = exchange_confirmation(&mut a, pc_says).unwrap();
            assert!(!confirmed);
            assert!(!tablet.join().unwrap());
        }
    }

    #[test]
    fn a_reveal_that_breaks_the_commitment_is_rejected() {
        let (mut a, mut b) = UnixStream::pair().unwrap();
        let cheat = thread::spawn(move || {
            send(&mut b, COMMIT, &commitment(&[1; NONCE_LEN])).unwrap();
            let _ = receive(&mut b, NONCE, NONCE_LEN).unwrap();
            // Reveals a different nonce, tuned after seeing the PC's.
            send(&mut b, REVEAL, &[2; NONCE_LEN]).unwrap();
        });
        let result = pc_exchange(&mut a, &fp(1), &fp(2));
        assert!(matches!(result, Err(PairError::BadReveal)));
        cheat.join().unwrap();
    }

    #[test]
    fn messages_out_of_order_or_the_wrong_size_are_rejected() {
        // Reveal before commit.
        let (mut a, mut b) = UnixStream::pair().unwrap();
        send(&mut b, REVEAL, &[0; NONCE_LEN]).unwrap();
        assert!(matches!(
            pc_exchange(&mut a, &fp(1), &fp(2)),
            Err(PairError::Protocol)
        ));
        // A commitment of the wrong length.
        let (mut a, mut b) = UnixStream::pair().unwrap();
        send(&mut b, COMMIT, &[0; 8]).unwrap();
        assert!(matches!(
            pc_exchange(&mut a, &fp(1), &fp(2)),
            Err(PairError::Protocol)
        ));
        // A confirmation that is neither yes nor no.
        let (mut a, mut b) = UnixStream::pair().unwrap();
        send(&mut b, CONFIRM, &[7]).unwrap();
        assert!(matches!(
            exchange_confirmation(&mut a, true),
            Err(PairError::Protocol)
        ));
    }

    #[test]
    fn the_name_is_cleaned_before_it_is_shown() {
        let read = |raw: &[u8]| {
            let (mut a, mut b) = UnixStream::pair().unwrap();
            send(&mut b, NAME, raw).unwrap();
            receive_name(&mut a)
        };
        assert_eq!(read(b"Redmi Pad").unwrap(), "Redmi Pad");
        assert_eq!(read(b"Pad\n\x1b[31m").unwrap(), "Pad[31m");
        assert_eq!(read(b"   ").unwrap(), "Android device");
        let (mut a, mut b) = UnixStream::pair().unwrap();
        send(&mut b, NAME, &[b'x'; MAX_NAME + 1]).unwrap();
        assert!(matches!(receive_name(&mut a), Err(PairError::Protocol)));
    }

    #[test]
    fn a_long_name_is_cut_on_a_character_boundary() {
        let (mut a, mut b) = UnixStream::pair().unwrap();
        send_name(&mut a, &"é".repeat(100)).unwrap();
        let name = receive_name(&mut b).unwrap();
        assert!(name.len() <= MAX_NAME);
        assert!(name.chars().all(|c| c == 'é'));
    }

    #[test]
    fn a_dropped_connection_is_an_error_not_a_success() {
        let (mut a, b) = UnixStream::pair().unwrap();
        drop(b);
        assert!(pc_exchange(&mut a, &fp(1), &fp(2)).is_err());
    }
}
