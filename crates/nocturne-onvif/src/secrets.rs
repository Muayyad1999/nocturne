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

    /// Those of both.
    #[must_use]
    pub fn and(&self, others: &Secrets) -> Secrets {
        let mut all = self.clone();
        for secret in &others.0 {
            all.add(secret);
        }
        all
    }

    /// `text` with stars where one of them stood: as it is, with any of its
    /// signs escaped for XML, for an address or for JSON, or inside something
    /// in base64.
    pub fn out_of(&self, text: &str) -> String {
        let pieces: Vec<Zeroizing<String>> = self.0.iter().flat_map(|s| base64s(s)).collect();
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(first) = rest.chars().next() {
            let plain = self.0.iter().filter_map(|secret| spelled(rest, secret));
            let coded = pieces
                .iter()
                .filter(|piece| rest.starts_with(piece.as_str()))
                .map(|piece| piece.len());
            // The longest: one secret may be the beginning of another.
            if let Some(length) = plain.chain(coded).max() {
                out.push_str(STARS);
                rest = &rest[length..];
            } else {
                out.push(first);
                rest = &rest[first.len_utf8()..];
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

/// How much of the beginning of `text` is this secret, each of its signs
/// written in whatever way: every program has its own idea of which of them
/// have to be escaped, so no list of whole spellings is ever complete.
fn spelled(text: &str, secret: &str) -> Option<usize> {
    // A sign may be there as itself or as the beginning of its own escape
    // (`&` and `&amp;`), and only what follows shows which.
    let mut ends = vec![text];
    for sign in secret.chars() {
        let mut next: Vec<&str> = Vec::new();
        for rest in ends {
            for rest in [rest.strip_prefix(sign), unescaped(rest, sign)] {
                next.extend(rest.filter(|rest| !next.iter().any(|n| n.len() == rest.len())));
            }
        }
        if next.is_empty() {
            return None;
        }
        ends = next;
    }
    ends.iter().map(|rest| text.len() - rest.len()).max()
}

/// What follows an escape of `sign` at the beginning of `text`.
fn unescaped(text: &str, sign: char) -> Option<&str> {
    match text.as_bytes().first()? {
        b'%' => {
            let mut bytes = [0; 4];
            let mut rest = text;
            for byte in sign.encode_utf8(&mut bytes).bytes() {
                let hex = rest.strip_prefix('%')?.get(..2)?;
                if u8::from_str_radix(hex, 16).ok()? != byte {
                    return None;
                }
                rest = &rest[3..];
            }
            Some(rest)
        }
        b'&' => {
            // No reference to one sign is longer, `&#x10FFFF;`.
            let end = text.bytes().take(12).position(|b| b == b';')?;
            let named = match &text[1..end] {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                number => {
                    let number = number.strip_prefix('#')?;
                    let number = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16),
                        None => number.parse(),
                    };
                    char::from_u32(number.ok()?)?
                }
            };
            (named == sign).then(|| &text[end + 1..])
        }
        b'\\' => {
            let rest = &text[1..];
            if matches!(sign, '"' | '/' | '\\') {
                return rest.strip_prefix(sign);
            }
            let hex = rest.strip_prefix('u')?.get(..4)?;
            let is = u32::from_str_radix(hex, 16).ok()? == u32::from(sign);
            is.then(|| &rest[5..])
        }
        // A space in a form.
        b'+' if sign == ' ' => Some(&text[1..]),
        _ => None,
    }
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
