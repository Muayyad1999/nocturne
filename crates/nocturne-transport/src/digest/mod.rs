//! Signing in with a name and a password over HTTP and RTSP.
//!
//! A device answers a request that needs a login with 401 and its
//! *challenges*. The request is then sent once more with an answer that proves
//! the password without sending it: the digest of RFC 7616 and of RFC 2617
//! before it. Cameras, recorders and the web pages of many switches sign in
//! like this, over HTTP, ONVIF and RTSP alike, so there is one implementation
//! of it, and it opens no connection: it is given what the device asked and
//! gives back the line to send.
//!
//! [`SignIn`] is one client's side of it with one device. It holds the rules
//! that keep an account from being locked:
//!
//! * a refused name or password is never sent a second time, whatever is
//!   asked afterwards;
//! * the one request that may be sent again by itself is one whose nonce was
//!   used up: the device says so (`stale=true`), or it had taken this very
//!   login before and now asks with another nonce;
//! * the password in readable form (`Basic`) is only sent where the caller
//!   allowed it.
//!
//! ```
//! use nocturne_transport::digest::{Basic, Login, SignIn};
//!
//! let login = Login::new("admin", "a password with \"signs\"");
//! let mut door = SignIn::new(Some(login), Basic::Never);
//! // Nothing is known of the device yet: the first request goes without.
//! assert!(door.sign("DESCRIBE", "rtsp://192.0.2.7/").unwrap().is_none());
//! // It came back with 401 and this line: send it once more, signed.
//! door.refused([r#"Digest realm="Login to 1A2B", nonce="7f3c""#]).unwrap();
//! let line = door.sign("DESCRIBE", "rtsp://192.0.2.7/").unwrap().unwrap();
//! assert!(line.as_bytes().starts_with(br#"Digest username="admin", realm="Login to 1A2B""#));
//! ```

mod answer;
mod challenge;
mod login;

#[cfg(test)]
mod tests;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;

pub use answer::Algorithm;
pub use challenge::{Challenge, challenges};
pub use login::{Authorization, Login};

use answer::Asked;

/// Whether the password may travel in readable form.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Basic {
    /// It may not. A device that offers nothing else is not signed in to.
    #[default]
    Never,
    /// The connection is encrypted, or a person allowed it for this device.
    Allowed,
}

/// Why no answer was made. No password is in any of them.
#[derive(thiserror::Error, Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The device wants a login and there is none.
    #[error("the device asks for a name and a password (\"{realm}\")")]
    NoLogin {
        /// What the device calls the place that is asked for.
        realm: String,
    },
    /// The device took neither this name nor this password. Many devices say
    /// the same of an account that is locked.
    #[error("the device refuses this name or password (\"{realm}\")")]
    Refused {
        /// What the device calls the place that is asked for.
        realm: String,
    },
    /// It names another realm than the one this login belongs to
    /// ([`Login::only_for`]): something else may be at this address now.
    /// Nothing was sent.
    #[error("the device calls itself \"{realm}\", and this login belongs to another one")]
    OtherRealm {
        /// What the device calls the place that is asked for.
        realm: String,
    },
    /// Only `Basic` is offered and the caller did not allow it.
    #[error("the device wants the password in readable form (\"{realm}\")")]
    OnlyBasic {
        /// What the device calls the place that is asked for.
        realm: String,
    },
    /// None of the ways the device offers is known here.
    #[error("the device offers no way to sign in that is known here ({offered})")]
    Unknown {
        /// The schemes it named, or that it named none.
        offered: String,
    },
    /// The name holds a sign that cannot stand in a request.
    #[error("the name holds a sign that cannot be sent")]
    Unsendable,
}

/// Challenges answered in a row without the device taking an answer: the first
/// of all, and one because the nonce was used up. A device that asks a third
/// time will ask for ever.
const MAX_IN_A_ROW: u8 = 2;

/// One client's signing in to one device.
///
/// Before each request [`sign`](Self::sign) gives the `Authorization` line,
/// if one is known to be needed. After a 401, [`refused`](Self::refused) says
/// whether to send that same request once more; after any answer that shows
/// the login was taken, call [`accepted`](Self::accepted).
///
/// Once a login was refused this object signs nothing any more. Trying again
/// is a person's decision and takes a new one.
#[derive(Debug)]
pub struct SignIn {
    login: Option<Login>,
    basic: Basic,
    way: Option<Way>,
    /// The realm in which the device took this login before.
    taken: Option<Vec<u8>>,
    in_a_row: u8,
    over: Option<Refusal>,
}

#[derive(Debug)]
enum Way {
    Digest(Asked),
    Basic { realm: Vec<u8> },
}

impl Way {
    fn realm(&self) -> &[u8] {
        match self {
            Self::Digest(asked) => &asked.realm,
            Self::Basic { realm } => realm,
        }
    }
}

impl SignIn {
    /// Nothing was asked yet. `login` is `None` where nobody gave one.
    pub fn new(login: Option<Login>, basic: Basic) -> Self {
        Self {
            login,
            basic,
            way: None,
            taken: None,
            in_a_row: 0,
            over: None,
        }
    }

    /// The `Authorization` line for a request, or `None` while the device has
    /// not asked for one.
    ///
    /// `uri` is what stands in the request line, letter for letter: the
    /// answer is worked out over it, and devices compare.
    pub fn sign(&mut self, method: &str, uri: &str) -> Result<Option<Authorization>, Refusal> {
        self.sign_with(method, uri, own_nonce)
    }

    fn sign_with(
        &mut self,
        method: &str,
        uri: &str,
        ours: impl FnOnce() -> String,
    ) -> Result<Option<Authorization>, Refusal> {
        if let Some(over) = &self.over {
            return Err(over.clone());
        }
        let (Some(way), Some(login)) = (&mut self.way, &self.login) else {
            return Ok(None);
        };
        // A line break in a name would let it write lines of its own.
        if login.name().chars().any(char::is_control) {
            return Err(Refusal::Unsendable);
        }
        match way {
            Way::Digest(asked) => Ok(Some(asked.answer(login, method, uri, ours))),
            // The name ends at the first colon there (RFC 7617, 2).
            Way::Basic { .. } if login.name().contains(':') => Err(Refusal::Unsendable),
            Way::Basic { .. } => {
                let both =
                    zeroize::Zeroizing::new(format!("{}:{}", login.name(), login.password()));
                let mut line = b"Basic ".to_vec();
                line.extend_from_slice(BASE64.encode(both.as_bytes()).as_bytes());
                Ok(Some(Authorization::new(line)))
            }
        }
    }

    /// The device answered 401, with these `WWW-Authenticate` lines. `Ok`: the
    /// request may be sent once more, signed. `Err`: it may not, and nothing
    /// else will be signed either.
    pub fn refused<L: AsRef<[u8]>>(
        &mut self,
        lines: impl IntoIterator<Item = L>,
    ) -> Result<(), Refusal> {
        if let Some(over) = &self.over {
            return Err(over.clone());
        }
        match self.next_way(&challenges(lines)) {
            Ok(way) => {
                self.way = Some(way);
                self.in_a_row += 1;
                Ok(())
            }
            Err(refusal) => {
                self.over = Some(refusal.clone());
                Err(refusal)
            }
        }
    }

    /// The device took the login: the next used-up nonce is a new one.
    pub fn accepted(&mut self) {
        if let Some(way) = &self.way {
            self.taken = Some(way.realm().to_vec());
            self.in_a_row = 0;
        }
    }

    /// What the device calls the place it asked a login for, once it has.
    pub fn realm(&self) -> Option<String> {
        self.way
            .as_ref()
            .map(|way| challenge::readable(way.realm()))
    }

    fn next_way(&self, offered: &[Challenge]) -> Result<Way, Refusal> {
        let next = choose(offered, self.basic);
        let Some(before) = &self.way else {
            if self.login.is_none() && !offered.is_empty() {
                return Err(Refusal::NoLogin {
                    realm: offered[0].realm(),
                });
            }
            // Only here: once something was signed, whoever answers it with a
            // no has counted it, whatever it calls itself.
            if let (Ok(way), Some(login)) = (&next, &self.login) {
                let realm = challenge::readable(way.realm());
                if !login.is_for(&realm) {
                    return Err(Refusal::OtherRealm { realm });
                }
            }
            return next;
        };
        // This request was signed. Is it the login that was refused, or only
        // the nonce it was signed with?
        let refused = Refusal::Refused {
            realm: challenge::readable(before.realm()),
        };
        if let Some(login) = &self.login {
            login.was_refused();
        }
        let (Way::Digest(before), Ok(Way::Digest(asked))) = (before, &next) else {
            return Err(refused);
        };
        let said_so = offered.iter().filter(|c| c.is("Digest")).any(|c| {
            c.parameter("stale")
                .is_some_and(|says| says.trim_ascii().eq_ignore_ascii_case(b"true"))
        });
        // Many devices ask again without the word. They took this login a
        // moment ago, so one more answer is no guess; should the password have
        // been changed just now, it stays at that one.
        let taken_before = self.taken.as_ref() == Some(&asked.realm) && self.in_a_row == 0;
        // Another realm is another device, or another place in it, that has
        // never seen this login; the same nonce was not used up.
        let used_up = asked.realm == before.realm && asked.nonce != before.nonce;
        let once = self.login.as_ref().is_some_and(Login::is_once);
        let believed = said_so && self.in_a_row < MAX_IN_A_ROW && (!once || self.taken.is_some());
        if used_up && (taken_before || believed) {
            next
        } else {
            Err(refused)
        }
    }
}

/// The strongest offer that can be answered.
fn choose(offered: &[Challenge], basic: Basic) -> Result<Way, Refusal> {
    let strongest = offered
        .iter()
        .filter(|challenge| challenge.is("Digest"))
        .filter_map(Asked::read)
        // `max_by_key` takes the last of equals; servers put the one they
        // prefer first.
        .rev()
        .max_by_key(Asked::strength);
    if let Some(asked) = strongest {
        return Ok(Way::Digest(asked));
    }
    if let Some(challenge) = offered.iter().find(|challenge| challenge.is("Basic")) {
        return match basic {
            Basic::Allowed => Ok(Way::Basic {
                realm: challenge.parameter("realm").unwrap_or_default().to_vec(),
            }),
            Basic::Never => Err(Refusal::OnlyBasic {
                realm: challenge.realm(),
            }),
        };
    }
    let mut names: Vec<&str> = offered.iter().map(Challenge::scheme).collect();
    names.dedup();
    Err(Refusal::Unknown {
        offered: if names.is_empty() {
            "it names none".to_owned()
        } else {
            names.join(", ")
        },
    })
}

/// A nonce of our own: it keeps a device, or somebody who plays one, from
/// choosing alone what the password is hashed with.
fn own_nonce() -> String {
    let mut bytes = [0; 8];
    getrandom::fill(&mut bytes)
        .expect("the operating system random number generator is unavailable");
    answer::hex(&bytes)
}
