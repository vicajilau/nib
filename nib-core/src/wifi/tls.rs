//! TLS 1.3 with mutual authentication by pinned certificate fingerprint.
//!
//! Both sides present a self-signed certificate. A side accepts the other only when the
//! fingerprint is the one it already trusts, or while it is deliberately pairing, in which case it
//! records the fingerprint it saw so the pairing step can bind it to a code the user compares.
//! There is no TLS 1.2, no fallback to plain text, and no look at names or dates.

use super::identity::{Fingerprint, Identity};
use crate::sync::lock;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{ring, verify_tls13_signature, CryptoProvider};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{
    version, CertificateError, ClientConfig, DigitallySignedStruct, Error, SignatureScheme,
};
use std::sync::{Arc, Mutex};

/// Fingerprint of the peer certificate, as seen during the handshake.
pub type Seen = Arc<Mutex<Option<Fingerprint>>>;

/// Whom a client is willing to talk to.
#[derive(Debug, Clone, Copy)]
pub enum Expect {
    /// Exactly this certificate.
    Known(Fingerprint),
    /// Anyone, to pair: the certificate is recorded and the user decides afterwards.
    Pairing,
}

/// The `ring` provider has no post-quantum key exchange, which is why rustls deprecates it. A
/// stream that lasts as long as one session and carries a screen has nothing to gain from it, and
/// the alternative provider drags in a C toolchain at build time.
#[allow(deprecated)]
pub fn provider() -> Arc<CryptoProvider> {
    Arc::new(ring::default_provider())
}

/// Only P-256 is ever used; refusing the rest keeps the surface small.
const SCHEME: SignatureScheme = SignatureScheme::ECDSA_NISTP256_SHA256;

#[derive(Debug)]
struct PinVerifier {
    provider: Arc<CryptoProvider>,
    expect: Expect,
    seen: Seen,
}

impl ServerCertVerifier for PinVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        if !intermediates.is_empty() {
            return Err(Error::InvalidCertificate(CertificateError::UnknownIssuer));
        }
        let fingerprint = Fingerprint::of(end_entity);
        if let Expect::Known(expected) = self.expect {
            if expected != fingerprint {
                return Err(Error::InvalidCertificate(
                    CertificateError::ApplicationVerificationFailure,
                ));
            }
        }
        *lock(&self.seen) = Some(fingerprint);
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Err(Error::PeerIncompatible(
            rustls::PeerIncompatible::Tls12NotOffered,
        ))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        if dss.scheme != SCHEME {
            return Err(Error::PeerIncompatible(
                rustls::PeerIncompatible::NoSignatureSchemesInCommon,
            ));
        }
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SCHEME]
    }
}

/// Client configuration for connecting to a device. Returns the slot that will hold the
/// fingerprint the device presented.
pub fn client_config(identity: &Identity, expect: Expect) -> Result<(ClientConfig, Seen), Error> {
    let provider = provider();
    let seen: Seen = Arc::default();
    let verifier = Arc::new(PinVerifier {
        provider: provider.clone(),
        expect,
        seen: seen.clone(),
    });
    let config = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&version::TLS13])?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_client_auth_cert(vec![identity.cert()], identity.key())?;
    Ok((config, seen))
}

/// The name sent in the handshake. It means nothing: the peer is identified by its certificate.
pub fn server_name() -> ServerName<'static> {
    ServerName::try_from("nib").expect("static name is valid")
}

use rustls::client::danger::HandshakeSignatureValid as Valid;
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{DistinguishedName, ServerConfig};

#[derive(Debug)]
struct PinClients {
    provider: Arc<CryptoProvider>,
    accept: Option<Fingerprint>,
    seen: Seen,
}

impl ClientCertVerifier for PinClients {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        _now: UnixTime,
    ) -> Result<ClientCertVerified, Error> {
        if !intermediates.is_empty() {
            return Err(Error::InvalidCertificate(CertificateError::UnknownIssuer));
        }
        let fingerprint = Fingerprint::of(end_entity);
        if self.accept.is_some_and(|a| a != fingerprint) {
            return Err(Error::InvalidCertificate(
                CertificateError::ApplicationVerificationFailure,
            ));
        }
        *lock(&self.seen) = Some(fingerprint);
        Ok(ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _m: &[u8],
        _c: &CertificateDer<'_>,
        _d: &DigitallySignedStruct,
    ) -> Result<Valid, Error> {
        Err(Error::PeerIncompatible(
            rustls::PeerIncompatible::Tls12NotOffered,
        ))
    }

    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> Result<Valid, Error> {
        if d.scheme != SCHEME {
            return Err(Error::PeerIncompatible(
                rustls::PeerIncompatible::NoSignatureSchemesInCommon,
            ));
        }
        verify_tls13_signature(m, c, d, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SCHEME]
    }
}

/// Server configuration for a device, which has the computer connect to it.
///
/// With `accept` it takes that one computer, and with `None` any computer that proves it holds the
/// key of the single certificate it presents. A device uses `None`: whether the computer is
/// trusted is decided right after the handshake, from what it asks for, and answered, so that a
/// computer that is not trusted is told so instead of finding the connection broken. The slot
/// holds the fingerprint of the last computer to pass the handshake, so with several handshakes
/// at once the connection's own `peer_certificates` is what to ask.
pub fn server_config(identity: &Identity, accept: Option<Fingerprint>) -> (ServerConfig, Seen) {
    let provider = provider();
    let seen: Seen = Arc::default();
    let verifier = Arc::new(PinClients {
        provider: provider.clone(),
        accept,
        seen: seen.clone(),
    });
    let config = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&version::TLS13])
        .expect("TLS 1.3 is supported")
        .with_client_cert_verifier(verifier)
        .with_single_cert(vec![identity.cert()], identity.key())
        .expect("the identity holds a usable key");
    (config, seen)
}

#[cfg(any(test, feature = "test-support"))]
pub mod test_server {
    //! A stand-in for the tablet, to exercise the client against a real handshake.
    pub use super::server_config;
}

#[cfg(test)]
mod tests {
    use super::test_server::server_config;
    use super::*;
    use rustls::{ClientConnection, ServerConnection, StreamOwned};
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::thread;

    /// Runs one handshake over loopback; the server echoes a byte. Returns what the client got
    /// and what the server saw.
    fn connect(
        client_expect: Expect,
        client: &Identity,
        server: &Identity,
        server_accepts: Option<Fingerprint>,
    ) -> (Result<u8, String>, Option<Fingerprint>, Option<Fingerprint>) {
        let (server_cfg, server_seen) = server_config(server, server_accepts);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            let conn = ServerConnection::new(Arc::new(server_cfg)).unwrap();
            let mut tls = StreamOwned::new(conn, tcp);
            let mut byte = [0u8; 1];
            if tls.read_exact(&mut byte).is_ok() {
                let _ = tls.write_all(&byte);
                let _ = tls.flush();
            }
        });

        let (cfg, client_seen) = client_config(client, client_expect).unwrap();
        let tcp = TcpStream::connect(addr).unwrap();
        let conn = ClientConnection::new(Arc::new(cfg), server_name()).unwrap();
        let mut tls = StreamOwned::new(conn, tcp);
        let result = (|| {
            tls.write_all(&[42]).map_err(|e| e.to_string())?;
            tls.flush().map_err(|e| e.to_string())?;
            let mut byte = [0u8; 1];
            tls.read_exact(&mut byte).map_err(|e| e.to_string())?;
            assert_eq!(
                tls.conn.protocol_version(),
                Some(rustls::ProtocolVersion::TLSv1_3)
            );
            Ok(byte[0])
        })();
        drop(tls);
        handle.join().unwrap();
        let client_saw = *client_seen.lock().unwrap();
        let server_saw = *server_seen.lock().unwrap();
        (result, client_saw, server_saw)
    }

    #[test]
    fn a_pinned_peer_connects_and_both_sides_see_each_other() {
        let pc = Identity::generate("pc").unwrap();
        let tablet = Identity::generate("tablet").unwrap();
        let (result, client_saw, server_saw) = connect(
            Expect::Known(tablet.fingerprint()),
            &pc,
            &tablet,
            Some(pc.fingerprint()),
        );
        assert_eq!(result, Ok(42));
        assert_eq!(client_saw, Some(tablet.fingerprint()));
        assert_eq!(server_saw, Some(pc.fingerprint()));
    }

    #[test]
    fn an_impostor_with_the_right_name_is_refused() {
        let pc = Identity::generate("pc").unwrap();
        let tablet = Identity::generate("tablet").unwrap();
        let impostor = Identity::generate("tablet").unwrap();
        let (result, _, _) = connect(Expect::Known(tablet.fingerprint()), &pc, &impostor, None);
        assert!(result.is_err());
    }

    #[test]
    fn a_device_that_was_never_paired_is_refused_by_the_tablet() {
        let pc = Identity::generate("pc").unwrap();
        let stranger = Identity::generate("stranger").unwrap();
        let tablet = Identity::generate("tablet").unwrap();
        let (result, _, _) = connect(
            Expect::Known(tablet.fingerprint()),
            &stranger,
            &tablet,
            Some(pc.fingerprint()),
        );
        assert!(result.is_err());
    }

    #[test]
    fn pairing_records_the_fingerprint_without_trusting_it_for_later() {
        let pc = Identity::generate("pc").unwrap();
        let tablet = Identity::generate("tablet").unwrap();
        let (result, client_saw, _) = connect(Expect::Pairing, &pc, &tablet, None);
        assert_eq!(result, Ok(42));
        assert_eq!(client_saw, Some(tablet.fingerprint()));
    }
}
