//! Who may come in: the camera's side of the digest (RFC 7616), with accounts
//! that lock.
//!
//! One door serves RTSP and every web request of a camera alike, as in a real
//! one: who was refused here is counted there.

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use nocturne_transport::digest::{Algorithm, Challenge, challenges};
use tokio::time::Instant;

/// Nonces the camera remembers. The oldest is forgotten first, and who still
/// signs with it is told that it is used up.
const MAX_NONCES: usize = 64;
/// Names or addresses whose wrong tries are counted. A stranger can invent any
/// number of names.
const MAX_WRONG: usize = 256;

/// How the camera guards itself.
#[derive(Clone)]
pub struct Guard {
    /// What it calls the area it guards.
    pub realm: String,
    /// Names and passwords. None: everybody may come in.
    pub accounts: Vec<(String, String)>,
    /// The hashes it offers, in this order.
    pub hashes: Vec<Algorithm>,
    /// It asks for `qop=auth`. Many cameras do not.
    pub counted: bool,
    /// It also offers the password in readable form; alone where `hashes` is
    /// empty.
    pub basic: bool,
    /// When it locks.
    pub lock: Option<Lock>,
}

impl fmt::Debug for Guard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Guard({} accounts)", self.accounts.len())
    }
}

impl Default for Guard {
    /// Open to everybody.
    fn default() -> Self {
        Self {
            realm: "Lab camera".to_owned(),
            accounts: Vec::new(),
            hashes: vec![Algorithm::Md5],
            counted: false,
            basic: false,
            lock: None,
        }
    }
}

/// When and whom the camera locks out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lock {
    /// After so many wrong tries.
    pub after: u32,
    /// For so long.
    pub lasts: Duration,
    /// The address that tried is locked; otherwise the account, for everybody.
    pub by_address: bool,
    /// It says that it is locked and until when. Otherwise it goes on refusing
    /// as if the password were wrong.
    pub tells: bool,
}

/// What the door says to a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Come in.
    Welcome,
    /// 401, with these `WWW-Authenticate` values.
    Refused(Vec<String>),
    /// Locked, and for how much longer.
    Locked(Duration),
}

pub(super) struct Door {
    pub(super) guard: Guard,
    seed: u64,
    made: u64,
    nonces: VecDeque<Nonce>,
    wrong: HashMap<String, Wrong>,
    /// Every nonce is good for one request.
    pub(super) one_use: bool,
    /// Nobody comes in, whatever he says.
    pub(super) refuses: bool,
}

struct Nonce {
    text: String,
    used: bool,
}

#[derive(Default)]
struct Wrong {
    tries: u32,
    until: Option<Instant>,
}

impl Door {
    pub(super) fn new(guard: Guard, seed: u64) -> Self {
        Self {
            guard,
            seed,
            made: 0,
            nonces: VecDeque::new(),
            wrong: HashMap::new(),
            one_use: false,
            refuses: false,
        }
    }

    /// Wrong tries so far: of an account, or from an address.
    pub(super) fn tries(&self, whom: &str) -> u32 {
        self.wrong.get(whom).map_or(0, |wrong| wrong.tries)
    }

    pub(super) fn judge(
        &mut self,
        method: &str,
        uri: &str,
        line: Option<&[u8]>,
        from: &str,
    ) -> Verdict {
        if self.guard.accounts.is_empty() && !self.refuses {
            return Verdict::Welcome;
        }
        let Some(said) = line.and_then(Said::read) else {
            return self.ask(false);
        };
        let name = said.name();
        let whom = match self.guard.lock {
            Some(lock) if lock.by_address => from.to_owned(),
            _ => name.clone(),
        };
        let now = Instant::now();
        let locked = self.wrong.get(&whom).and_then(|wrong| wrong.until);
        if let Some(until) = locked {
            if until > now {
                let tells = self.guard.lock.is_some_and(|lock| lock.tells);
                return if tells {
                    Verdict::Locked(until - now)
                } else {
                    self.ask(false)
                };
            }
            self.wrong.remove(&whom);
        }
        if let Said::Digest(said) = &said {
            let given = said.parameter("nonce").unwrap_or_default();
            let known = self.nonces.iter_mut().find(|n| n.text.as_bytes() == given);
            match known {
                Some(nonce) if !(self.one_use && nonce.used) => nonce.used = true,
                // Some do not say that it is the nonce.
                _ => return self.ask(!self.one_use),
            }
        }
        if !self.refuses && self.right(&said, &name, method, uri) {
            self.wrong.remove(&whom);
            return Verdict::Welcome;
        }
        if self.wrong.len() >= MAX_WRONG && !self.wrong.contains_key(&whom) {
            // Who is locked stays so; when all are, nobody new is counted.
            self.wrong
                .retain(|_, wrong| wrong.until.is_some_and(|until| until > now));
            if self.wrong.len() >= MAX_WRONG {
                return self.ask(false);
            }
        }
        let wrong = self.wrong.entry(whom).or_default();
        wrong.tries += 1;
        if let Some(lock) = self.guard.lock.filter(|lock| wrong.tries >= lock.after) {
            wrong.until = Some(now + lock.lasts);
            if lock.tells {
                return Verdict::Locked(lock.lasts);
            }
        }
        self.ask(false)
    }

    fn right(&self, said: &Said, name: &str, method: &str, uri: &str) -> bool {
        let account = self.guard.accounts.iter().find(|(known, _)| known == name);
        let Some((_, password)) = account else {
            return false;
        };
        let said = match said {
            Said::Basic(_, given) => return self.guard.basic && given == password,
            Said::Digest(said) => said,
        };
        let of = |name: &str| said.parameter(name).unwrap_or_default();
        let hash = match said.parameter("algorithm") {
            None => Algorithm::Md5,
            Some(name) => match Algorithm::named(name) {
                Some((hash, false)) => hash,
                _ => return false,
            },
        };
        // A camera compares the address letter for letter.
        if !self.guard.hashes.contains(&hash)
            || of("uri") != uri.as_bytes()
            || of("realm") != self.guard.realm.as_bytes()
        {
            return false;
        }
        let key = hash.hash(&[name.as_bytes(), of("realm"), password.as_bytes()]);
        let request = hash.hash(&[method.as_bytes(), of("uri")]);
        let expected = if self.guard.counted {
            if of("qop") != b"auth" || of("nc").len() != 8 || of("cnonce").is_empty() {
                return false;
            }
            hash.hash(&[
                key.as_bytes(),
                of("nonce"),
                of("nc"),
                of("cnonce"),
                b"auth",
                request.as_bytes(),
            ])
        } else {
            hash.hash(&[key.as_bytes(), of("nonce"), request.as_bytes()])
        };
        of("response") == expected.as_bytes()
    }

    fn ask(&mut self, stale: bool) -> Verdict {
        self.made += 1;
        // Not random: a lab gives the same answers every time it runs.
        let nonce = Algorithm::Md5.hash(&[&self.seed.to_be_bytes(), &self.made.to_be_bytes()]);
        if self.nonces.len() == MAX_NONCES {
            self.nonces.pop_front();
        }
        self.nonces.push_back(Nonce {
            text: nonce.clone(),
            used: false,
        });
        let realm = self.guard.realm.replace('\\', "\\\\").replace('"', "\\\"");
        let mut lines = Vec::new();
        for hash in &self.guard.hashes {
            let mut line = format!("Digest realm=\"{realm}\", nonce=\"{nonce}\"");
            if self.guard.counted {
                line.push_str(", qop=\"auth\"");
            }
            if *hash == Algorithm::Sha256 {
                line.push_str(", algorithm=SHA-256");
            }
            if stale {
                line.push_str(", stale=true");
            }
            lines.push(line);
        }
        if self.guard.basic {
            lines.push(format!("Basic realm=\"{realm}\""));
        }
        Verdict::Refused(lines)
    }
}

/// What an `Authorization` line says.
enum Said {
    Basic(String, String),
    Digest(Challenge),
}

impl Said {
    fn read(line: &[u8]) -> Option<Self> {
        if let Some((scheme, word)) = line.split_at_checked(6)
            && scheme.eq_ignore_ascii_case(b"Basic ")
        {
            let both = STANDARD.decode(word.trim_ascii()).ok()?;
            let both = String::from_utf8(both).ok()?;
            let (name, password) = both.split_once(':')?;
            return Some(Self::Basic(name.to_owned(), password.to_owned()));
        }
        let said = challenges([line]).pop().filter(|said| said.is("Digest"))?;
        Some(Self::Digest(said))
    }

    fn name(&self) -> String {
        match self {
            Self::Basic(name, _) => name.clone(),
            Self::Digest(said) => {
                String::from_utf8_lossy(said.parameter("username").unwrap_or_default()).into_owned()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn invented_names_cost_the_camera_nothing_and_free_nobody() {
        let lock = Lock {
            after: 3,
            lasts: Duration::from_secs(60),
            by_address: false,
            tells: true,
        };
        let guard = Guard {
            accounts: vec![("operator".to_owned(), "Winter 26".to_owned())],
            hashes: Vec::new(),
            basic: true,
            lock: Some(lock),
            ..Guard::default()
        };
        let mut door = Door::new(guard, 1);
        let mut tries = |name: &str, password: &str| {
            let both = STANDARD.encode(format!("{name}:{password}"));
            let line = format!("Basic {both}");
            let verdict = door.judge("PLAY", "/", Some(line.as_bytes()), "198.51.100.7");
            (verdict, door.wrong.len())
        };
        for _ in 0..3 {
            tries("operator", "wrong");
        }
        for number in 0..5000 {
            let (_, counted) = tries(&format!("name {number}"), "wrong");
            assert!(counted <= MAX_WRONG);
        }
        let (verdict, _) = tries("operator", "Winter 26");
        assert!(matches!(verdict, Verdict::Locked(_)), "{verdict:?}");
    }
}
