//! Our own secrets in a device's mouth.
//!
//! A device repeats what it was sent: in an error page, in an address with the
//! login in its path. Before any of its words are kept or shown, the secrets
//! that went out with the question are taken out of them, in every spelling a
//! device could have made of them.

use std::fmt;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE_NO_PAD};
use zeroize::Zeroizing;

use crate::xml;

const STARS: &str = "***";

/// The secrets that went out with one question. They are wiped when this is
/// dropped, and printing it shows how many there are and nothing else.
#[derive(Clone, Default)]
pub struct Secrets(Vec<Zeroizing<String>>);

impl Secrets {
    pub fn none() -> Secrets {
        Secrets::default()
    }

    pub fn with(mut self, secret: &str) -> Secrets {
        self.add(secret);
        self
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn add(&mut self, secret: &str) {
        if !secret.is_empty() && !self.0.iter().any(|known| known.as_str() == secret) {
            self.0.push(Zeroizing::new(secret.to_owned()));
        }
    }

    /// `text` with stars where one of them stood: as it is, escaped for XML,
    /// percent-encoded, or inside something in base64.
    pub fn out_of(&self, text: &str) -> String {
        let mut spellings: Vec<Zeroizing<String>> = Vec::new();
        for secret in &self.0 {
            spellings.push(secret.clone());
            spellings.push(Zeroizing::new(xml::escape_text(secret)));
            spellings.push(Zeroizing::new(xml::escape_attribute(secret)));
            spellings.push(percent(secret, false));
            spellings.push(percent(secret, true));
            spellings.extend(base64s(secret));
        }
        // The longest first: "p%26ss" must be gone before "p" is looked for.
        spellings.sort_by_key(|spelling| std::cmp::Reverse(spelling.len()));
        spellings.dedup();
        let mut out = text.to_owned();
        for spelling in &spellings {
            if out.contains(spelling.as_str()) {
                out = out.replace(spelling.as_str(), STARS);
            }
        }
        out
    }

    /// `true` when one of them stands in `text`.
    pub fn are_in(&self, text: &str) -> bool {
        self.out_of(text) != text
    }
}

impl fmt::Debug for Secrets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Secrets({})", self.0.len())
    }
}

/// Two of them are equal when they hide the same: for tests, and for replies
/// that are compared.
impl PartialEq for Secrets {
    fn eq(&self, other: &Secrets) -> bool {
        self.0.len() == other.0.len() && self.0.iter().all(|secret| other.0.contains(secret))
    }
}

impl Eq for Secrets {}

fn percent(secret: &str, small: bool) -> Zeroizing<String> {
    let mut out = Zeroizing::new(String::with_capacity(secret.len() * 3));
    for byte in secret.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte.into());
            }
            _ if small => out.push_str(&format!("%{byte:02x}")),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// The part of a base64 text that a secret alone decides, wherever it stands
/// in what was encoded: `admin:secret` holds "secret" six bytes in, and three
/// neighbouring places give three different spellings.
fn base64s(secret: &str) -> Vec<Zeroizing<String>> {
    let mut found = Vec::new();
    for before in 0..3usize {
        let mut bytes = Zeroizing::new(vec![0u8; before]);
        bytes.extend_from_slice(secret.as_bytes());
        // Of the first and the last sign some bits belong to a neighbour.
        let from = (before * 8).div_ceil(6);
        let to = bytes.len() * 8 / 6;
        // Shorter pieces would star out innocent words.
        if to < from + 4 {
            continue;
        }
        for text in [
            Zeroizing::new(STANDARD_NO_PAD.encode(&*bytes)),
            Zeroizing::new(URL_SAFE_NO_PAD.encode(&*bytes)),
        ] {
            found.push(Zeroizing::new(text[from..to].to_owned()));
        }
    }
    found
}
