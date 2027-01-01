//! The door to the device, which somebody else opens.
//!
//! This crate knows what to ask and what an answer means. Reaching the device
//! (directly, through a jump host, into a lab), signing in, keeping the pace
//! and remembering refused logins belong to the caller, behind [`Call`].

use std::fmt;
use std::net::IpAddr;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};

use crate::address::Address;
use crate::ask::{Request, Unasked};
use crate::secrets::Secrets;
use crate::token::Token;

/// Where every device answers first.
pub const DEVICE_SERVICE: &str = "/onvif/device_service";

/// How this program reached the device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reached {
    pub tls: bool,
    pub host: String,
    pub port: u16,
    /// Other names and addresses known to be this same device: what its name
    /// resolved to, the inner address of one behind address translation. An
    /// address a device names is only used when it is one of these.
    pub also: Vec<String>,
    /// Where the first questions go: [`DEVICE_SERVICE`], unless a search on
    /// the network told another path.
    pub entry: String,
    /// Our own address as the device sees it, where that is known. It keeps us
    /// from shutting ourselves out.
    pub from: Option<IpAddr>,
}

impl Reached {
    /// Reached at this address and at no other, with the usual entry.
    pub fn new(tls: bool, host: &str, port: u16) -> Reached {
        Reached {
            tls,
            host: host.to_owned(),
            port,
            also: Vec::new(),
            entry: DEVICE_SERVICE.to_owned(),
            from: None,
        }
    }
}

/// What came back.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    /// Every `WWW-Authenticate` line.
    pub challenges: Vec<String>,
    /// Where a redirect points to.
    pub location: Option<String>,
    pub body: Vec<u8>,
    /// The secrets that went out with the question: those of
    /// [`Body::secrets`](crate::Body::secrets) and the password it was signed
    /// with. The caller puts them here, because only the caller has seen them;
    /// they are taken out of everything the device said before it is kept.
    pub secrets: Secrets,
}

/// Without the words of the device, which may hold a login.
impl fmt::Debug for Reply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Reply({}, {} bytes)", self.status, self.body.len())
    }
}

/// Why nothing usable came back.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoAnswer {
    /// Not one byte of the question left: only then is a change surely not
    /// made.
    #[error("nothing was sent: {0}")]
    NotSent(String),
    /// The same, because the request itself could not be made ready.
    #[error(transparent)]
    Unasked(#[from] Unasked),
    /// The same, because the device wants a login and none is known, or none
    /// may be tried now.
    #[error("the device asks for a login, and none may be used")]
    NoLogin,
    /// The same, because the device takes nothing but the password itself.
    /// That needs a person's yes for this one device.
    #[error("the device wants the password in readable form, which a person has to allow")]
    OnlyBasic,
    #[error("the device closed the connection without an answer")]
    Closed,
    #[error("the connection broke off in the middle of the answer")]
    BrokenOff,
    #[error("no answer came in time")]
    Timeout,
    #[error("what came back is not HTTP: {0}")]
    Garbled(String),
}

impl NoAnswer {
    /// `true` when the device cannot have heard the question.
    pub fn is_unheard(&self) -> bool {
        matches!(
            self,
            NoAnswer::NotSent(_) | NoAnswer::Unasked(_) | NoAnswer::NoLogin | NoAnswer::OnlyBasic
        )
    }
}

/// The time, twice: as people read it, and as a stopwatch that nobody sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Now {
    pub utc: DateTime<Utc>,
    /// Time since any fixed point. Whatever ends after a while is measured on
    /// this one, because the computer's own clock may be set in between.
    pub steady: Duration,
}

/// Everything this crate needs from outside.
#[async_trait]
pub trait Call: Send + Sync {
    fn reached(&self) -> Reached;

    fn now(&self) -> Now;

    /// Sends the request, once, and reads one answer. A refusal, a 401
    /// included, is an answer and comes back as one.
    ///
    /// Whoever writes this makes the bytes with [`Request::bytes`], fetching
    /// the secrets it names at that moment, and signs where
    /// [`Request::sign`] says [`Sign::Http`](crate::Sign::Http).
    ///
    /// A signed one goes on to its end also when nobody waits for it any
    /// longer. A refusal that arrives where nobody listens is a wrong try that
    /// this crate never hears of, and the device counts it.
    async fn call(&self, to: &Address, ask: &Request) -> Result<Reply, NoAnswer>;

    /// One use of the login at the time `created` of the camera's clock, made
    /// with [`Token::new`]; `None` when no login is known.
    async fn token(&self, created: DateTime<Utc>) -> Option<Token>;
}
