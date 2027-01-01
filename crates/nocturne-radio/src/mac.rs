//! One MAC address, compared the way the specification compares them.

use std::fmt;

use serde::{Deserialize, Serialize};

/// The six octets of a MAC address.
///
/// Two radios are one radio when their twelve hex digits are the same,
/// whatever the case they are printed in and whatever separates them (`:`,
/// `-`, `.` or nothing): two device types that print one address two ways
/// must still pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Mac([u8; 6]);

impl Mac {
    /// `None` for anything that is not twelve hex digits, an address printed
    /// with its leading zeros dropped (`0:c:42:aa:0:1`) among them: which
    /// digits are missing is not something to guess at.
    ///
    /// Also `None` for the address of [nobody](Self::is_nobody): two radios
    /// that both print it are not two ends of anything.
    pub fn parse(text: &str) -> Option<Mac> {
        let octets = octets(text)?;
        (!NOBODY.contains(&octets)).then_some(Mac(octets))
    }

    /// Whether this is what a radio prints when it is connected to nobody.
    /// Text that is no address at all is not: it names somebody, and who
    /// that is was not understood.
    pub fn is_nobody(text: &str) -> bool {
        octets(text).is_some_and(|octets| NOBODY.contains(&octets))
    }
}

/// Twelve zeros, and the broadcast address.
const NOBODY: [[u8; 6]; 2] = [[0; 6], [0xff; 6]];

/// The octets of twelve hex digits.
fn octets(text: &str) -> Option<[u8; 6]> {
    let mut octets = [0u8; 6];
    let mut digits = 0;
    for character in text.trim().chars() {
        if matches!(character, ':' | '-' | '.') {
            continue;
        }
        let digit = character.to_digit(16)? as u8;
        let octet = octets.get_mut(digits / 2)?;
        *octet = *octet << 4 | digit;
        digits += 1;
    }
    (digits == 12).then_some(octets)
}

impl fmt::Display for Mac {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, c, d, e, g] = self.0;
        write!(f, "{a:02x}:{b:02x}:{c:02x}:{d:02x}:{e:02x}:{g:02x}")
    }
}

impl From<Mac> for String {
    fn from(mac: Mac) -> String {
        mac.to_string()
    }
}

impl TryFrom<String> for Mac {
    type Error = String;

    fn try_from(text: String) -> Result<Mac, String> {
        Mac::parse(&text).ok_or_else(|| format!("`{text}` is not a MAC address"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_address_is_one_radio_however_it_is_printed() {
        let spellings = [
            "4C:5E:0C:00:AB:01",
            "4c:5e:0c:00:ab:01",
            "4c-5e-0c-00-ab-01",
            "4C5E.0C00.AB01",
            "4c5e0c00ab01",
            " 4c:5e:0c:00:ab:01 ",
        ];
        for a in spellings {
            assert_eq!(
                Mac::parse(a).expect(a).to_string(),
                "4c:5e:0c:00:ab:01",
                "{a}"
            );
            for b in spellings {
                assert_eq!(Mac::parse(a), Mac::parse(b), "{a} and {b}");
            }
        }
        assert_ne!(
            Mac::parse("4c:5e:0c:00:ab:01"),
            Mac::parse("4c:5e:0c:00:ab:02")
        );
    }

    #[test]
    fn what_is_not_twelve_digits_is_no_address() {
        for text in [
            "",
            "none",
            "0:c:42:aa:0:1",
            "4c:5e:0c:00:ab",
            "4c:5e:0c:00:ab:01:02",
            "4c 5e 0c 00 ab 01",
            "4c:5e:0c:00:ab:0g",
        ] {
            assert_eq!(Mac::parse(text), None, "{text:?}");
            assert!(!Mac::is_nobody(text), "{text:?} was not understood");
        }
    }

    #[test]
    fn the_address_of_a_radio_that_is_connected_to_nobody_pairs_with_nobody() {
        for nobody in ["00:00:00:00:00:00", "000000000000", "FF:FF:FF:FF:FF:FF"] {
            assert_eq!(Mac::parse(nobody), None, "{nobody}");
            assert!(Mac::is_nobody(nobody), "{nobody}");
        }
        assert!(!Mac::is_nobody("4c:5e:0c:00:ab:01"));
    }

    #[test]
    fn an_address_is_kept_as_text_and_read_back() {
        let mac = Mac::parse("4C-5E-0C-00-AB-01").expect("an address");
        let stored = serde_json::to_value(mac).expect("it is text");
        assert_eq!(stored, "4c:5e:0c:00:ab:01");
        assert_eq!(serde_json::from_value::<Mac>(stored).ok(), Some(mac));
        assert!(serde_json::from_value::<Mac>("nobody".into()).is_err());
    }
}
