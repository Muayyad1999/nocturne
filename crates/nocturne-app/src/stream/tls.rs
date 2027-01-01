//! TLS with a device that vouches for itself.
//!
//! Nobody signed the certificate of a camera, so no chain is followed and no
//! name in it is compared: whether it is the right one is decided by the
//! fingerprint ([`crate::certificates`]). What is checked here is that whoever
//! shows it has the key that belongs to it. Without that a copy of the
//! certificate, which everybody can have, would be as good as the device.

use std::net::IpAddr;
use std::sync::{Arc, OnceLock};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, ring, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, SignatureScheme};
use tokio_rustls::TlsConnector;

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
        verify_tls12_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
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

/// Shakes hands and gives what the device showed. Nothing else was sent.
pub(super) async fn handshake(
    io: Box<dyn Pipe>,
    host: &str,
) -> Result<(Box<dyn Pipe>, Presented), String> {
    let host = canonical_host(host);
    let name = match host.trim_matches(['[', ']']).parse::<IpAddr>() {
        Ok(ip) => ServerName::IpAddress(ip.into()),
        Err(_) => ServerName::try_from(host).map_err(|_| "its address is no name".to_string())?,
    };
    let stream = TlsConnector::from(config())
        .connect(name, io)
        .await
        .map_err(|err| err.to_string())?;
    let certificate = stream
        .get_ref()
        .1
        .peer_certificates()
        .and_then(<[_]>::first)
        .map(|der| Presented::read(der))
        .ok_or("it showed no certificate")?;
    Ok((Box::new(stream), certificate))
}
