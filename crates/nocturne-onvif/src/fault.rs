//! What a device says instead of an answer, in its own words and in ours.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::xml::{self, Element, Unreadable};

/// The most of a device's own words that is kept: a sentence, not a page.
pub const MAX_SAID: usize = 200;

/// A refusal, or something that cannot be read as an answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fault {
    pub kind: Kind,
    /// The standard's codes from the outside in, without their prefixes:
    /// `Action/IncompleteConfiguration`. Empty when the device gave none.
    pub code: String,
    /// The device's own reason, at most [`MAX_SAID`] signs of it.
    pub said: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// It wants a login, or a better one. A device says the same words when
    /// the login is right and the account may not do this; whoever knows
    /// whether the login has worked before can tell the two apart.
    NeedsLogin,
    /// It understood, and does not have this.
    NotSupported,
    /// It understood, and will not.
    Refused,
    /// What came is not an answer to this question.
    Broken,
}

impl Fault {
    pub(crate) fn broken(why: impl Into<String>) -> Fault {
        Fault {
            kind: Kind::Broken,
            code: String::new(),
            said: why.into(),
        }
    }

    /// `true` when `code` is among the codes given, `NtpServerUndefined`.
    pub fn is(&self, code: &str) -> bool {
        self.code.split('/').any(|known| known == code)
    }

    /// The same without these words in it: a device may repeat what it was
    /// sent, and that can be a password.
    pub fn without(mut self, secrets: &[&str]) -> Fault {
        for secret in secrets.iter().filter(|secret| !secret.is_empty()) {
            if self.said.contains(secret) {
                self.said = self.said.replace(secret, "***");
            }
        }
        self
    }

    /// Reads a fault of SOAP 1.2 or of 1.1, which older devices still answer
    /// with.
    pub(crate) fn read(element: &Element) -> Fault {
        let mut codes: Vec<&str> = Vec::new();
        let mut code = element.child("Code");
        // The codes stand inside each other. As deep as a document may be, so
        // that this ends whatever comes.
        while let Some(inner) = code {
            codes.extend(inner.said("Value"));
            code = inner.child("Subcode");
        }
        codes.extend(element.said("faultcode"));
        // SOAP 1.1 has one code only; the standard's own stands in the detail,
        // as an element with nothing in it.
        for detail in element.each("detail").chain(element.each("Detail")) {
            codes.extend(detail.elements().filter(|e| e.is_bare()).map(Element::name));
        }
        let codes: Vec<&str> = codes
            .into_iter()
            .map(|code| code.rsplit(':').next().unwrap_or(code).trim())
            .filter(|code| !code.is_empty())
            .collect();

        let reason = element
            .child("Reason")
            .and_then(|reason| {
                let texts: Vec<&Element> = reason.each("Text").collect();
                texts
                    .iter()
                    .find(|text| text.attribute("lang").is_some_and(|l| l.starts_with("en")))
                    .or(texts.first())
                    .map(|text| text.text())
            })
            .or_else(|| element.said("faultstring"))
            .unwrap_or("");
        let detail = ["Detail/Text", "detail/Text", "detail"]
            .iter()
            .find_map(|path| element.said(path))
            .unwrap_or("");
        let mut said = reason.to_owned();
        if !detail.is_empty() && !reason.contains(detail) {
            if !said.is_empty() {
                said.push_str(": ");
            }
            said.push_str(detail);
        }

        // Who is to blame (`Sender`, `Client`, `Receiver`, `Server`) helps
        // nobody once there is a better word.
        let blame = ["Sender", "Receiver", "Client", "Server"];
        let better: Vec<&str> = codes
            .iter()
            .copied()
            .filter(|code| !blame.contains(code))
            .collect();
        Fault {
            kind: kind(&codes, &said),
            code: if better.is_empty() { codes } else { better }.join("/"),
            said: xml::cut(&one_line(&said), MAX_SAID),
        }
    }
}

/// Which of our words fits. By the codes first; by the reason only for
/// devices that send one without a code.
fn kind(codes: &[&str], said: &str) -> Kind {
    let has = |names: &[&str]| codes.iter().any(|code| names.contains(code));
    let said = said.to_lowercase();
    if has(&[
        "NotAuthorized",
        "FailedAuthentication",
        "InvalidSecurity",
        "InvalidSecurityToken",
        "SecurityTokenUnavailable",
        "FailedCheck",
    ]) || ["not authorized", "unauthorized", "authentication failed"]
        .iter()
        .any(|words| said.contains(words))
    {
        Kind::NeedsLogin
    } else if has(&["ActionNotSupported", "UnknownAction", "ServiceNotSupported"])
        // The words of the toolkit many devices are built with.
        || said.contains("not implemented")
        || said.contains("method name or namespace not recognized")
    {
        Kind::NotSupported
    } else {
        Kind::Refused
    }
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl From<Unreadable> for Fault {
    fn from(why: Unreadable) -> Fault {
        Fault::broken(why.to_string())
    }
}

impl std::error::Error for Fault {}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let said = match self.kind {
            Kind::Broken => return write!(f, "the answer cannot be used: {}", self.said),
            _ if self.said.is_empty() => "no reason given",
            _ => &self.said,
        };
        let start = match self.kind {
            Kind::NeedsLogin => "the device asks for a login",
            Kind::NotSupported => "the device does not have this",
            _ => "the device refused",
        };
        write!(f, "{start}: \"{said}\"")?;
        if !self.code.is_empty() {
            write!(f, " ({})", self.code)?;
        }
        Ok(())
    }
}
