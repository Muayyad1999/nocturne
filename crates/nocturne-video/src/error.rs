//! What can go wrong, in the words a person is told.

/// Why there is no picture, or none any more.
///
/// Whatever a device said in its own words has been cleaned (no control
/// characters, a stated length) and never contains the address it was asked
/// by, because a login can stand in an address.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The login is wrong, lacks the right, or none was given. Nothing here
    /// tries a second time: cameras lock whoever does.
    #[error("the camera refuses this login")]
    Refused {
        /// What the camera calls the area it guards; often its serial number.
        realm: Option<String>,
    },
    /// The camera names another realm than the one this login belongs to
    /// ([`Login::only_for`](crate::Login::only_for)), so it was not given: it
    /// may be another camera that answers here now.
    #[error("another camera may answer at this address now")]
    OtherRealm {
        /// What it calls the area it guards.
        realm: Option<String>,
    },
    /// The camera takes a password in the open only, and that was not allowed.
    #[error("the camera takes the password only in the open, unencrypted")]
    OnlyBasic {
        /// As in [`Error::Refused`].
        realm: Option<String>,
    },
    /// The camera knows who asks and does not let this account do it.
    #[error("the camera does not allow this account to see the stream")]
    NotAllowed,
    /// No room for one more viewer. Asking again in a minute can work.
    #[error("the camera serves as many viewers as it can")]
    Full,
    /// The camera knows no stream of this name.
    #[error("the camera has no stream at this address")]
    NotFound,
    /// The camera does not do what was asked, or answers in a way that is not
    /// understood; the sentence says which.
    #[error("{0}")]
    NotOffered(String),
    /// The camera sends its viewers to another device. Nobody follows by
    /// itself: the login would go along.
    #[error("the camera at {ours} names another device for this stream: {named}")]
    Elsewhere {
        /// The host that was asked.
        ours: String,
        /// The host it named.
        named: String,
    },
    /// The stream announces pictures larger than anything is given to a
    /// decoder here.
    #[error("the stream announces pictures of {width} by {height} points, more than is accepted")]
    TooLarge {
        /// Points across.
        width: u32,
        /// Points down.
        height: u32,
    },
    /// The connection stands and nothing comes.
    #[error("the camera says nothing any more")]
    Silent,
    /// The camera, or something on the way, closed the connection.
    #[error("the connection was closed")]
    Closed,
    /// What comes is not the protocol, more of it than can be a mistake.
    #[error("what the camera sends cannot be read ({lost} bytes)")]
    Garbled {
        /// How many bytes were passed over.
        lost: usize,
    },
}

/// The longest text of a device that is repeated to a person.
const MAX_SAID: usize = 120;

/// What a device said, fit to be shown: one line, printable, cut.
pub(crate) fn said(text: &[u8]) -> String {
    let text = String::from_utf8_lossy(text);
    let mut clean = String::new();
    for word in text.split(|c: char| c.is_control() || c.is_whitespace()) {
        if word.is_empty() {
            continue;
        }
        if !clean.is_empty() {
            clean.push(' ');
        }
        clean.extend(word.chars().filter(|c| !is_invisible(*c)));
        if clean.len() > MAX_SAID {
            let mut end = MAX_SAID;
            while !clean.is_char_boundary(end) {
                end -= 1;
            }
            clean.truncate(end);
            clean.push('…');
            break;
        }
    }
    clean
}

/// Characters that turn the direction of a line or cannot be seen: with them
/// a device could make its words read as somebody else's.
fn is_invisible(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_device_says_is_one_short_printable_line() {
        assert_eq!(said(b"Login to  4F\r\n\x1b[31mX "), "Login to 4F [31mX");
        assert_eq!(said("a\u{202e}b\u{feff}c\u{61c}d".as_bytes()), "abcd");
        assert_eq!(said(b"\xff\xfe"), "\u{fffd}\u{fffd}");
        let long = said("ü".repeat(500).as_bytes());
        assert!(long.len() <= MAX_SAID + '…'.len_utf8());
        assert!(long.ends_with("ü…"));
    }
}
