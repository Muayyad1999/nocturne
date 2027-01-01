//! The login of the standard that travels inside a message: a name, and a
//! password mixed with a number used once and the camera's own time.

use std::fmt;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chrono::{DateTime, SecondsFormat, Utc};
use sha1::{Digest, Sha1};

use crate::ns;
use crate::xml::Element;

const PASSWORD_DIGEST: &str = "http://docs.oasis-open.org/wss/2004/01/oasis-200401-wss-username-token-profile-1.0#PasswordDigest";
const BASE64_BINARY: &str = "http://docs.oasis-open.org/wss/2004/01/oasis-200401-wss-soap-message-security-1.0#Base64Binary";

/// One use of a login. It holds the digest and not the password, and it is
/// good for one message at one moment.
#[derive(Clone, PartialEq, Eq)]
pub struct Token {
    user: String,
    digest: String,
    nonce: String,
    created: String,
}

impl Token {
    /// `created` is the time *the camera* has now: it compares it with its own
    /// clock and refuses what is some seconds off, which looks exactly like a
    /// wrong password.
    pub fn new(user: &str, password: &str, created: DateTime<Utc>) -> Token {
        let mut nonce = [0u8; 16];
        // Without it whoever saw a token could use it again.
        getrandom::fill(&mut nonce)
            .expect("the operating system random number generator is unavailable");
        Token::with_nonce(user, password, created, &nonce)
    }

    /// The same with a given number, for checking against published examples.
    pub fn with_nonce(user: &str, password: &str, created: DateTime<Utc>, nonce: &[u8]) -> Token {
        let created = created.to_rfc3339_opts(SecondsFormat::Secs, true);
        let mut sha = Sha1::new();
        sha.update(nonce);
        sha.update(created.as_bytes());
        sha.update(password.as_bytes());
        Token {
            user: user.to_owned(),
            digest: STANDARD.encode(sha.finalize()),
            nonce: STANDARD.encode(nonce),
            created,
        }
    }

    pub(crate) fn header(&self) -> Element {
        let part = |name: &str, text: &str| Element::new(ns::WSSE, name).with_text(text);
        Element::new(ns::WSSE, "Security")
            .with_attribute_in(ns::SOAP, "mustUnderstand", "1")
            .with(
                Element::new(ns::WSSE, "UsernameToken")
                    .with(part("Username", &self.user))
                    .with(part("Password", &self.digest).with_attribute("Type", PASSWORD_DIGEST))
                    .with(part("Nonce", &self.nonce).with_attribute("EncodingType", BASE64_BINARY))
                    .with(Element::new(ns::WSU, "Created").with_text(&*self.created)),
            )
    }
}

/// A token seen in a log could be used by whoever is quick enough.
impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Token({} at {})", self.user, self.created)
    }
}
