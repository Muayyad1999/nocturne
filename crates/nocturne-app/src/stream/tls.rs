//! TLS with a device that vouches for itself.
//!
//! Nobody signed the certificate of a camera, so no chain is followed and no
//! name in it is compared: whether it is the right one is decided by the
//! fingerprint ([`crate::certificates`]). What is checked here is that whoever
//! shows it has the key that belongs to it. Without that a copy of the
//! certificate, which everybody can have, would be as good as the device.
//!
//! The key is taken out of the certificate here and not by the library, which
//! refuses to read one of version 1. Small devices write those: it is what a
//! program makes that was told nothing about extensions.

use std::net::IpAddr;
use std::sync::{Arc, OnceLock};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, ring, verify_tls13_signature_with_raw_key};
use rustls::pki_types::{CertificateDer, ServerName, SubjectPublicKeyInfoDer, UnixTime};
use rustls::{CertificateError, ClientConfig, DigitallySignedStruct, SignatureScheme};
use tokio_rustls::TlsConnector;
use x509_parser::prelude::{FromDer, X509Certificate};
use x509_parser::public_key::PublicKey;
use x509_parser::x509::SubjectPublicKeyInfo;

use super::Pipe;
use crate::certificates::Presented;
use crate::connect::canonical_host;

#[derive(Debug)]
struct ByItsKey(Arc<CryptoProvider>);

impl ServerCertVerifier for ByItsKey {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let read = certificate(cert)?;
        let key = read.public_key();
        let fitting = self
            .0
            .signature_verification_algorithms
            .mapping
            .iter()
            .filter(|(scheme, _)| *scheme == dss.scheme)
            .flat_map(|(_, algorithms)| algorithms.iter())
            .filter(|algorithm| is_of_kind(key, &algorithm.public_key_alg_id()));
        for algorithm in fitting {
            if algorithm
                .verify_signature(&key.subject_public_key.data, message, dss.signature())
                .is_ok()
            {
                return Ok(HandshakeSignatureValid::assertion());
            }
        }
        Err(wrong(key))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let read = certificate(cert)?;
        verify_tls13_signature_with_raw_key(
            message,
            &SubjectPublicKeyInfoDer::from(read.public_key().raw),
            dss,
            &self.0.signature_verification_algorithms,
        )
        .map_err(|_| wrong(read.public_key()))
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

fn certificate<'a>(der: &'a CertificateDer<'_>) -> Result<X509Certificate<'a>, rustls::Error> {
    X509Certificate::from_der(der)
        .map(|(_, read)| read)
        .map_err(|_| CertificateError::BadEncoding.into())
}

/// Why what the device signed is not taken. Old devices have keys that are too
/// short to prove anything, which is not the same as somebody else's key.
fn wrong(key: &SubjectPublicKeyInfo<'_>) -> rustls::Error {
    match key.parsed() {
        Ok(PublicKey::RSA(rsa)) if rsa.key_size() < 2048 => rustls::Error::General(format!(
            "its key has {} bits, and one of less than 2048 proves nothing",
            rsa.key_size()
        )),
        _ => rustls::Error::General(
            "it does not have the key of the certificate it shows".to_string(),
        ),
    }
}

/// Is this a key for the algorithm with this name? The name is the inside of
/// the first field of the key, which has a length of one byte.
fn is_of_kind(key: &SubjectPublicKeyInfo<'_>, name: &[u8]) -> bool {
    let inside = match key.raw.get(1) {
        Some(long) if *long >= 0x80 => key.raw.get(2 + usize::from(long & 0x7f)..),
        Some(_) => key.raw.get(2..),
        None => None,
    };
    inside.is_some_and(|inside| {
        inside.first() == Some(&0x30)
            && inside.get(1).copied().map(usize::from) == Some(name.len())
            && inside.get(2..).is_some_and(|rest| rest.starts_with(name))
    })
}

fn config() -> Arc<ClientConfig> {
    static CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let provider = Arc::new(ring::default_provider());
            let mut config = ClientConfig::builder_with_provider(provider.clone())
                .with_safe_default_protocol_versions()
                .expect("ring speaks the protocol versions rustls has")
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(ByItsKey(provider)))
                .with_no_client_auth();
            // A session taken up again shows no certificate to compare.
            config.resumption = rustls::client::Resumption::disabled();
            Arc::new(config)
        })
        .clone()
}

/// Why there is no encrypted connection.
#[derive(Debug)]
pub(super) enum NoTls {
    /// It speaks TLS, and none that is spoken here: 1.0 and 1.1, and ciphers
    /// that are as old, were given up everywhere. Cameras of ten years ago
    /// know nothing else, and nothing is wrong with them.
    TooOld,
    Other(String),
}

impl NoTls {
    fn of(err: &std::io::Error) -> NoTls {
        use rustls::AlertDescription as Alert;
        let inner = err.get_ref().and_then(|inner| inner.downcast_ref());
        match inner {
            // Words for "nothing of what you offered".
            Some(
                rustls::Error::PeerIncompatible(_)
                | rustls::Error::AlertReceived(
                    Alert::ProtocolVersion | Alert::HandshakeFailure | Alert::InsufficientSecurity,
                ),
            ) => NoTls::TooOld,
            Some(rustls::Error::InvalidMessage(_)) => {
                NoTls::Other("what answers there speaks no TLS".into())
            }
            _ => NoTls::Other(err.to_string()),
        }
    }
}

impl From<&str> for NoTls {
    fn from(why: &str) -> NoTls {
        NoTls::Other(why.into())
    }
}

/// Shakes hands and gives what the device showed. Nothing else was sent.
pub(super) async fn handshake(
    io: Box<dyn Pipe>,
    host: &str,
) -> Result<(Box<dyn Pipe>, Presented), NoTls> {
    let host = canonical_host(host);
    let name = match host.trim_matches(['[', ']']).parse::<IpAddr>() {
        Ok(ip) => ServerName::IpAddress(ip.into()),
        Err(_) => ServerName::try_from(host).map_err(|_| "its address is no name")?,
    };
    let stream = TlsConnector::from(config())
        .connect(name, io)
        .await
        .map_err(|err| NoTls::of(&err))?;
    let certificate = stream
        .get_ref()
        .1
        .peer_certificates()
        .and_then(<[_]>::first)
        .map(|der| Presented::read(der))
        .ok_or("it showed no certificate")?;
    Ok((Box::new(stream), certificate))
}

#[cfg(test)]
mod tests {
    use rcgen::{CertificateParams, KeyPair, PublicKeyData, SigningKey};
    use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
    use rustls::sign::{CertifiedKey, SingleCertAndKey};
    use rustls::{ServerConfig, SupportedProtocolVersion, version};
    use tokio_rustls::TlsAcceptor;

    use super::*;

    /// Most web servers say "bad request" to it, in clear.
    #[tokio::test]
    async fn a_port_that_speaks_http_only_is_called_that() {
        use tokio::io::AsyncWriteExt;
        let (ours, mut theirs) = tokio::io::duplex(4096);
        theirs
            .write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n")
            .await
            .unwrap();
        let why = handshake(Box::new(ours), "192.0.2.7").await.err().unwrap();
        assert!(
            matches!(&why, NoTls::Other(why) if why == "what answers there speaks no TLS"),
            "{why:?}"
        );
    }

    /// Word for word what such devices send: an answer in TLS 1.0, which has a
    /// cipher of its time in it, and the two alerts others say it with.
    #[tokio::test]
    async fn a_device_that_speaks_old_tls_only_is_told_from_a_broken_one() {
        use tokio::io::AsyncWriteExt;
        let hello = [&[2, 0, 0, 38, 3, 1][..], &[7; 32], &[0, 0, 0x2f, 0]].concat();
        let hello = [&[22, 3, 1, 0, 42][..], &hello].concat();
        let alerts = [[21, 3, 1, 0, 2, 2, 70], [21, 3, 1, 0, 2, 2, 40]];
        for says in [&hello[..], &alerts[0], &alerts[1]] {
            let (ours, mut theirs) = tokio::io::duplex(4096);
            theirs.write_all(says).await.unwrap();
            let why = handshake(Box::new(ours), "192.0.2.7").await.err().unwrap();
            assert!(matches!(why, NoTls::TooOld), "{says:?}: {why:?}");
        }
    }

    /// The first field of these bytes, all of it, and what comes after.
    fn field(bytes: &[u8]) -> (&[u8], &[u8]) {
        bytes.split_at(header(bytes) + length(bytes))
    }

    fn header(bytes: &[u8]) -> usize {
        match bytes[1] {
            long if long >= 0x80 => 2 + usize::from(long & 0x7f),
            _ => 2,
        }
    }

    fn length(bytes: &[u8]) -> usize {
        match bytes[1] {
            long if long >= 0x80 => bytes[2..header(bytes)]
                .iter()
                .fold(0, |sum, byte| sum << 8 | usize::from(*byte)),
            short => short.into(),
        }
    }

    fn wrapped(tag: u8, inside: &[u8]) -> Vec<u8> {
        let length = u16::try_from(inside.len()).unwrap().to_be_bytes();
        [&[tag, 0x82][..], &length, inside].concat()
    }

    /// Without a version and without extensions, which is version 1, signed
    /// anew. Made here out of one of version 3.
    fn of_version_1(key: &KeyPair) -> Vec<u8> {
        let made = CertificateParams::new(Vec::new())
            .unwrap()
            .self_signed(key)
            .unwrap();
        let der: &[u8] = made.der();
        let (to_sign, rest) = field(&der[header(der)..]);
        let (algorithm, _) = field(rest);
        let mut fields = &to_sign[header(to_sign)..];
        let mut kept = Vec::new();
        while !fields.is_empty() {
            let (one, rest) = field(fields);
            if !matches!(one[0], 0xa0 | 0xa3) {
                kept.extend_from_slice(one);
            }
            fields = rest;
        }
        let to_sign = wrapped(0x30, &kept);
        let signature = [&[0][..], &key.sign(&to_sign).unwrap()].concat();
        let signature = wrapped(0x03, &signature);
        wrapped(0x30, &[&to_sign, algorithm, &signature].concat())
    }

    async fn shake(
        certificate: Vec<u8>,
        key: &KeyPair,
        speaks: &'static SupportedProtocolVersion,
    ) -> Result<Presented, NoTls> {
        let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(key.serialize_der()));
        let provider = ring::default_provider();
        let key = provider.key_provider.load_private_key(key).unwrap();
        // Not checked by the library: it has the same complaints.
        let both = CertifiedKey::new(vec![certificate.into()], key);
        let config = ServerConfig::builder_with_provider(Arc::new(provider))
            .with_protocol_versions(&[speaks])
            .unwrap()
            .with_no_client_auth()
            .with_cert_resolver(Arc::new(SingleCertAndKey::from(both)));
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let device = TlsAcceptor::from(Arc::new(config)).accept(theirs);
        let (shaken, _device) = tokio::join!(handshake(Box::new(ours), "192.0.2.7"), device);
        shaken.map(|(_, presented)| presented)
    }

    #[tokio::test]
    async fn a_certificate_of_version_1_is_as_good_as_any() {
        let key = KeyPair::generate().unwrap();
        let old = of_version_1(&key);
        let (_, read) = X509Certificate::from_der(&old).unwrap();
        assert_eq!(read.version().0, 0);
        for speaks in [&version::TLS12, &version::TLS13] {
            let shown = shake(old.clone(), &key, speaks).await.unwrap();
            assert_eq!(shown, Presented::read(&old), "{:?}", speaks.version);
        }
    }

    /// Everybody can have the certificate of a device: it shows it to whoever
    /// asks. Who does not have its key is not the device.
    #[tokio::test]
    async fn a_copy_of_the_certificate_without_its_key_is_worth_nothing() {
        let (device, other) = (KeyPair::generate().unwrap(), KeyPair::generate().unwrap());
        assert_ne!(device.der_bytes(), other.der_bytes());
        let copy = of_version_1(&device);
        for speaks in [&version::TLS12, &version::TLS13] {
            let why = shake(copy.clone(), &other, speaks).await.unwrap_err();
            assert!(
                matches!(&why, NoTls::Other(why) if why.contains("does not have the key")),
                "{why:?}"
            );
        }
    }

    #[test]
    fn a_key_that_is_too_short_is_called_that() {
        const RSA: &[u8] = &[
            0x30, 0x0d, 0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01, 0x05, 0,
        ];
        for (bytes, short) in [(128, true), (256, false)] {
            let modulus = wrapped(0x02, &[&[0][..], &vec![0xc1; bytes]].concat());
            let numbers = wrapped(0x30, &[&modulus[..], &[2, 3, 1, 0, 1]].concat());
            let bits = wrapped(0x03, &[&[0][..], &numbers].concat());
            let key = wrapped(0x30, &[RSA, &bits].concat());
            let (_, key) = SubjectPublicKeyInfo::from_der(&key).unwrap();
            let why = wrong(&key).to_string();
            assert_eq!(why.contains("1024 bits"), short, "{why}");
        }
    }
}
