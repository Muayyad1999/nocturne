//! What a certificate says about the box that shows it.
//!
//! Our own library speaks TLS 1.2 and 1.3 with the ciphers of today. Cameras of ten years ago speak
//! neither, and that alone is worth knowing; so where the first handshake fails the same is asked
//! once more in the words of then ([`OldWords`]), by hand and only as far as the server's
//! certificate, which goes over the wire in clear in every version up to 1.2. Nothing is ever sent
//! over such a connection.

use nocturne_identify::{LIST_MAX, Observation};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use x509_parser::prelude::{FromDer, GeneralName, X509Certificate, X509Name};

use super::{Dial, End, Fail, Limits, Told, open};
use crate::tls::{self, Mode, Trust};
use crate::util;

/// What is read of an answer in old words: a chain of certificates has a few kilobytes.
const OLD_ANSWER_MAX: usize = 64 * 1024;

pub(super) async fn look(
    dial: &dyn Dial,
    limits: &Limits,
    port: u16,
    at: i64,
    via: &str,
) -> Result<Told, Fail> {
    let stream = open(dial, limits, port).await?;
    let host = dial.address().to_string();
    let now = util::now_ms() / 1000;
    let hands = tls::handshake(stream, &host, &[], Mode::Look, now, &Trust::Platform);
    let failed = match tokio::time::timeout(limits.answer(), hands).await {
        Ok(Ok((_, session))) => {
            let (version, leaf) = session.into_trace();
            let version = spelled(&version);
            return Ok(Told::answered(say(
                version,
                leaf.as_deref().unwrap_or_default(),
                None,
                at,
                via,
            )));
        }
        Ok(Err(failure)) => Fail::from(failure.into_probe_error()),
        Err(_) => return Err(Fail::silent("it began no encryption in time")),
    };
    if failed.end == End::Silent {
        return Err(failed);
    }
    // It answered, and the two do not get along.
    let mut stream = open(dial, limits, port).await?;
    let old = async {
        stream
            .write_all(&OldWords::question())
            .await
            .map_err(|error| Fail::of(&error))?;
        let mut answer = OldWords::default();
        let mut buffer = [0u8; 4096];
        while answer.bytes.len() < OLD_ANSWER_MAX {
            let length = stream
                .read(&mut buffer)
                .await
                .map_err(|error| Fail::of(&error))?;
            answer.bytes.extend_from_slice(&buffer[..length]);
            if answer.read()? || length == 0 {
                break;
            }
        }
        Ok::<_, Fail>(answer)
    };
    let answer = match tokio::time::timeout(limits.answer(), old).await {
        Ok(Ok(answer)) => answer,
        // What the first try said is the better reason: the second only looked closer.
        Ok(Err(_)) | Err(_) => return Err(failed),
    };
    let Some(version) = answer.version else {
        return Err(failed);
    };
    let note = if version < 0x0303 {
        "older than TLS 1.2, which is the oldest that counts as safe"
    } else {
        "its ciphers are older than those of today"
    };
    Ok(Told::answered(say(
        name_of(version),
        &answer.certificate,
        Some(note),
        at,
        via,
    )))
}

/// `TLSv1.2` of the library as a person writes it.
fn spelled(version: &str) -> String {
    version.replace("TLSv", "TLS ")
}

fn name_of(version: u16) -> String {
    match version {
        0x0300 => "SSL 3.0".to_owned(),
        0x0301 => "TLS 1.0".to_owned(),
        0x0302 => "TLS 1.1".to_owned(),
        0x0303 => "TLS 1.2".to_owned(),
        other => format!("TLS {other:#06x}"),
    }
}

fn say(version: String, leaf: &[u8], note: Option<&str>, at: i64, via: &str) -> Vec<Observation> {
    let mut first = Observation::value("tls.version", version, at, via);
    if let Some(note) = note {
        first = first.because(note);
    }
    let mut seen = vec![first];
    if leaf.is_empty() {
        return seen;
    }
    seen.push(Observation::value(
        "tls.sha256",
        hex::encode(Sha256::digest(leaf)),
        at,
        via,
    ));
    let Ok((_, certificate)) = X509Certificate::from_der(leaf) else {
        return seen;
    };
    let names: Vec<String> = certificate
        .subject_alternative_name()
        .ok()
        .flatten()
        .map(|names| {
            names
                .value
                .general_names
                .iter()
                .filter_map(|name| match name {
                    GeneralName::DNSName(name) => Some((*name).to_owned()),
                    GeneralName::IPAddress(bytes) => match bytes.len() {
                        4 => <[u8; 4]>::try_from(*bytes)
                            .ok()
                            .map(|v4| std::net::Ipv4Addr::from(v4).to_string()),
                        16 => <[u8; 16]>::try_from(*bytes)
                            .ok()
                            .map(|v6| std::net::Ipv6Addr::from(v6).to_string()),
                        _ => None,
                    },
                    _ => None,
                })
                .take(LIST_MAX)
                .collect()
        })
        .unwrap_or_default();
    let text = |name: &X509Name<'_>| Some(distinguished(name)).filter(|name| !name.is_empty());
    seen.extend(
        [
            ("tls.subject", text(certificate.subject()).map(Into::into)),
            ("tls.issuer", text(certificate.issuer()).map(Into::into)),
            ("tls.names", crate::finders::common::one_or_all(names)),
            (
                "tls.not_after",
                Some(
                    util::format_unix_utc(certificate.validity().not_after.timestamp()).into(),
                ),
            ),
        ]
        .into_iter()
        .filter_map(|(field, value): (_, Option<serde_json::Value>)| {
            Some(Observation::value(field, value?, at, via))
        }),
    );
    seen
}

/// A name the way RFC 4514 writes it, the nearest part first: `CN=…,OU=…,O=…,C=US`. That is how
/// the collections of known certificates have it.
fn distinguished(name: &X509Name<'_>) -> String {
    let parts: Vec<String> = name
        .iter_rdn()
        .map(|part| {
            part.iter()
                .map(|one| {
                    let kind = one.attr_type().to_id_string();
                    let kind = match kind.as_str() {
                        "2.5.4.3" => "CN",
                        "2.5.4.5" => "SERIALNUMBER",
                        "2.5.4.6" => "C",
                        "2.5.4.7" => "L",
                        "2.5.4.8" => "ST",
                        "2.5.4.10" => "O",
                        "2.5.4.11" => "OU",
                        "1.2.840.113549.1.9.1" => "emailAddress",
                        "0.9.2342.19200300.100.1.25" => "DC",
                        "0.9.2342.19200300.100.1.1" => "UID",
                        other => other,
                    };
                    let value = one.as_str().map_or_else(
                        // A text in a form nobody uses any more; better with marks than not at all.
                        |_| String::from_utf8_lossy(one.as_slice()).into_owned(),
                        str::to_owned,
                    );
                    format!("{kind}={}", escaped(&value))
                })
                .collect::<Vec<_>>()
                .join("+")
        })
        .collect();
    parts.into_iter().rev().collect::<Vec<_>>().join(",")
}

fn escaped(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for letter in value.trim_matches('\0').chars() {
        if matches!(letter, ',' | '+' | '"' | '\\' | '<' | '>' | ';') {
            out.push('\\');
        }
        if !letter.is_control() {
            out.push(letter);
        }
    }
    out
}

/// The beginning of a handshake as it was up to TLS 1.2 (RFC 2246, 4346, 5246), as far as the
/// certificate.
#[derive(Default)]
pub(crate) struct OldWords {
    bytes: Vec<u8>,
    pub version: Option<u16>,
    pub certificate: Vec<u8>,
}

/// What old devices speak and our library does not: the key wrapped with RSA, with AES, 3DES and
/// RC4; and the key exchanges of today with the ciphers of then.
const OLD_CIPHERS: [u16; 18] = [
    0xc02f, 0xc02b, 0xc013, 0xc014, 0xc009, 0xc00a, 0xc012, 0x0033, 0x0039, 0x009c, 0x009d, 0x003c,
    0x003d, 0x002f, 0x0035, 0x000a, 0x0005, 0x0004,
];

impl OldWords {
    /// "Hello, I speak up to TLS 1.2", in the form that even SSL 3.0 reads.
    pub(crate) fn question() -> Vec<u8> {
        let mut body = vec![3, 3];
        for _ in 0..4 {
            body.extend_from_slice(&util::random_u64().to_be_bytes());
        }
        body.push(0);
        body.extend_from_slice(&((OLD_CIPHERS.len() * 2) as u16).to_be_bytes());
        body.extend(OLD_CIPHERS.iter().flat_map(|cipher| cipher.to_be_bytes()));
        // No compression.
        body.extend_from_slice(&[1, 0]);
        let extensions: [&[u8]; 3] = [
            // The curves P-256, P-384 and P-521, written out in full.
            &[0, 10, 0, 8, 0, 6, 0, 23, 0, 24, 0, 25],
            &[0, 11, 0, 2, 1, 0],
            // Signatures with SHA-256, SHA-384 and SHA-1, of RSA and ECDSA.
            &[0, 13, 0, 14, 0, 12, 4, 1, 4, 3, 5, 1, 5, 3, 2, 1, 2, 3],
        ];
        let extensions = extensions.concat();
        body.extend_from_slice(&(extensions.len() as u16).to_be_bytes());
        body.extend_from_slice(&extensions);

        let mut message = vec![1, 0];
        message.extend_from_slice(&(body.len() as u16).to_be_bytes());
        message.extend_from_slice(&body);
        let mut record = vec![22, 3, 1];
        record.extend_from_slice(&(message.len() as u16).to_be_bytes());
        record.extend_from_slice(&message);
        record
    }

    /// Reads what came so far. `true` when nothing more is wanted.
    pub(crate) fn read(&mut self) -> Result<bool, Fail> {
        // The messages lie across the records, so the records are opened first.
        let mut messages = Vec::new();
        let mut rest = self.bytes.as_slice();
        let mut over = false;
        while let Some((front, more)) = rest.split_first_chunk::<5>() {
            let length = usize::from(u16::from_be_bytes([front[3], front[4]]));
            match front[0] {
                22 if front[1] == 3 => {}
                21 if front[1] == 3 => {
                    // It said no. What came before stands.
                    over = true;
                    break;
                }
                _ => return Err(Fail::broken("it speaks no TLS")),
            }
            let Some((content, more)) = more.split_at_checked(length) else {
                break;
            };
            messages.extend_from_slice(content);
            rest = more;
        }
        let mut rest = messages.as_slice();
        while let Some((front, more)) = rest.split_first_chunk::<4>() {
            let length = usize::from(front[1]) << 16
                | usize::from(u16::from_be_bytes([front[2], front[3]]));
            let Some((content, more)) = more.split_at_checked(length) else {
                break;
            };
            match front[0] {
                2 => {
                    self.version = content
                        .first_chunk::<2>()
                        .map(|version| u16::from_be_bytes(*version));
                }
                11 => {
                    // Three bytes for the whole list, three for the first one in it, which is the
                    // server's own.
                    self.certificate = content
                        .get(3..6)
                        .map(|length| {
                            usize::from(length[0]) << 16
                                | usize::from(u16::from_be_bytes([length[1], length[2]]))
                        })
                        .and_then(|length| content.get(6..6 + length))
                        .unwrap_or_default()
                        .to_vec();
                    over = true;
                }
                // "That was all I have to say."
                14 => over = true,
                _ => {}
            }
            rest = more;
        }
        Ok(over)
    }

    #[cfg(test)]
    pub(crate) fn feed(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }
}
