//! The answer to a digest challenge (RFC 7616, 3.4; RFC 2617, 3.2.2).

use md5::Md5;
use sha2::Sha256;

use super::challenge::Challenge;
use super::login::{Authorization, Login};

/// The hash a digest is made with, the weaker one first.
///
/// SHA-512-256 is not among them. The one example that would pin it down (RFC
/// 7616, 3.9.2) was not worked out with the hash of that name, so that servers
/// disagree about what it means, and no camera is known to ask for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Algorithm {
    /// What nearly every camera asks for, and what a challenge means that
    /// names no algorithm.
    Md5,
    /// What newer cameras offer beside it or, set up so, instead of it.
    Sha256,
}

impl Algorithm {
    /// Reads a name of a challenge; the second half says whether it is the
    /// `-sess` variant, whose key holds the nonces of the first answer.
    pub fn named(name: &[u8]) -> Option<(Self, bool)> {
        let known = [
            (&b"MD5"[..], (Self::Md5, false)),
            (b"MD5-sess", (Self::Md5, true)),
            (b"SHA-256", (Self::Sha256, false)),
            (b"SHA-256-sess", (Self::Sha256, true)),
        ];
        known
            .into_iter()
            .find(|(written, _)| written.eq_ignore_ascii_case(name.trim_ascii()))
            .map(|(_, meant)| meant)
    }

    /// The hash of the parts with a colon between them, in small hexadecimal
    /// digits: the `H` and the `KD` of the standard. The parts go into it one
    /// by one, so that no copy of a password is left lying in memory.
    pub fn hash(self, parts: &[&[u8]]) -> String {
        fn over<D: sha2::Digest>(parts: &[&[u8]]) -> String {
            let mut hash = D::new();
            for (index, part) in parts.iter().enumerate() {
                if index > 0 {
                    hash.update(b":");
                }
                hash.update(part);
            }
            hex(&hash.finalize())
        }
        match self {
            Self::Md5 => over::<Md5>(parts),
            Self::Sha256 => over::<Sha256>(parts),
        }
    }
}

pub(super) fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push(char::from(DIGITS[usize::from(byte >> 4)]));
        text.push(char::from(DIGITS[usize::from(byte & 15)]));
    }
    text
}

/// A digest challenge this program can answer, and how often it has done so.
#[derive(Debug)]
pub(super) struct Asked {
    algorithm: Algorithm,
    session: bool,
    /// The algorithm as the server spelled it. A server that named none may
    /// be an old one that takes the parameter for an error, so it is sent
    /// back only where there was one.
    spelled: Option<Vec<u8>>,
    pub(super) realm: Vec<u8>,
    pub(super) nonce: Vec<u8>,
    opaque: Option<Vec<u8>>,
    /// `qop=auth` is offered: the answers are counted and carry a nonce of
    /// our own. Otherwise the shorter answer of RFC 2069 is what is meant.
    counted: bool,
    /// The server wants to see a hash in the place of the name.
    name_hashed: bool,
    count: u32,
    /// Our nonce of the first answer, kept where it became part of the key.
    kept: Option<String>,
}

impl Asked {
    /// `None` when the challenge cannot be answered: another hash, a quality
    /// of protection other than `auth`, or no nonce.
    pub(super) fn read(challenge: &Challenge) -> Option<Self> {
        let spelled = challenge.parameter("algorithm");
        let (algorithm, session) = match spelled {
            None => (Algorithm::Md5, false),
            Some(name) => Algorithm::named(name)?,
        };
        let nonce = challenge.parameter("nonce").filter(|n| !n.is_empty())?;
        let mut offered = challenge
            .parameter("qop")
            .unwrap_or_default()
            .split(|b| matches!(b, b',' | b' '))
            .filter(|quality| !quality.is_empty())
            .peekable();
        let counted = offered.peek().is_some();
        if counted && !offered.any(|quality| quality.eq_ignore_ascii_case(b"auth")) {
            return None;
        }
        // The key of a session holds a nonce of ours, which only an answer
        // with a quality of protection carries to the server.
        if session && !counted {
            return None;
        }
        Some(Self {
            algorithm,
            session,
            // Without what stood around it: `named` looks past spaces and line
            // breaks, which must not come back in a line of ours.
            spelled: spelled.map(|name| name.trim_ascii().to_vec()),
            realm: challenge.parameter("realm").unwrap_or_default().to_vec(),
            nonce: nonce.to_vec(),
            opaque: challenge.parameter("opaque").map(<[u8]>::to_vec),
            counted,
            name_hashed: challenge
                .parameter("userhash")
                .is_some_and(|says| says.eq_ignore_ascii_case(b"true")),
            count: 0,
            kept: None,
        })
    }

    /// The stronger of several offers is taken; of two with the same hash the
    /// one without a session, which has less that can be misunderstood.
    pub(super) fn strength(&self) -> (Algorithm, bool) {
        (self.algorithm, !self.session)
    }

    /// Writes the answer for one request. `ours` makes a nonce for it.
    ///
    /// The parameters stand in the order of the clients that cameras are
    /// tested with, those in quotes first: some of their parsers stop at the
    /// first one without. What has to stand in quotes and what must not is
    /// RFC 7616, 3.4.
    pub(super) fn answer(
        &mut self,
        login: &Login,
        method: &str,
        uri: &str,
        ours: impl FnOnce() -> String,
    ) -> Authorization {
        self.count = self.count.saturating_add(1);
        let count = format!("{:08x}", self.count);
        let ours = match &self.kept {
            Some(kept) => kept.clone(),
            None => ours(),
        };
        let hash = |parts: &[&[u8]]| self.algorithm.hash(parts);
        let name = login.name().as_bytes();
        let mut key = hash(&[name, &self.realm, login.password().as_bytes()]);
        if self.session {
            key = hash(&[key.as_bytes(), &self.nonce, ours.as_bytes()]);
        }
        let request = hash(&[method.as_bytes(), uri.as_bytes()]);
        let response = if self.counted {
            hash(&[
                key.as_bytes(),
                &self.nonce,
                count.as_bytes(),
                ours.as_bytes(),
                b"auth",
                request.as_bytes(),
            ])
        } else {
            hash(&[key.as_bytes(), &self.nonce, request.as_bytes()])
        };
        let name = if self.name_hashed {
            hash(&[name, &self.realm]).into_bytes()
        } else {
            name.to_vec()
        };

        let mut line = b"Digest ".to_vec();
        quoted(&mut line, "username", &name);
        quoted(&mut line, ", realm", &self.realm);
        quoted(&mut line, ", nonce", &self.nonce);
        quoted(&mut line, ", uri", uri.as_bytes());
        quoted(&mut line, ", response", response.as_bytes());
        if let Some(opaque) = &self.opaque {
            quoted(&mut line, ", opaque", opaque);
        }
        if self.counted {
            quoted(&mut line, ", cnonce", ours.as_bytes());
            plain(&mut line, ", nc", count.as_bytes());
            plain(&mut line, ", qop", b"auth");
        }
        if let Some(spelled) = &self.spelled {
            plain(&mut line, ", algorithm", spelled);
        }
        if self.name_hashed {
            plain(&mut line, ", userhash", b"true");
        }
        if self.session {
            self.kept = Some(ours);
        }
        Authorization::new(line)
    }
}

fn plain(line: &mut Vec<u8>, name: &str, value: &[u8]) {
    line.extend_from_slice(name.as_bytes());
    line.push(b'=');
    line.extend_from_slice(value);
}

/// Writes a quoted string. A control character has no place in one and would
/// end the line for the device, so what a server put into its own realm or
/// nonce comes back without it (and the server will not know its nonce).
fn quoted(line: &mut Vec<u8>, name: &str, value: &[u8]) {
    line.extend_from_slice(name.as_bytes());
    line.extend_from_slice(b"=\"");
    for &byte in value.iter().filter(|byte| !byte.is_ascii_control()) {
        if matches!(byte, b'"' | b'\\') {
            line.push(b'\\');
        }
        line.push(byte);
    }
    line.push(b'"');
}
