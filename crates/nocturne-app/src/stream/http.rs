//! One question to a device over HTTP, signed in to as the ledger allows.
//!
//! The order matters, and it is always the same: is this still the device
//! ([`logins::recognise`]), the turn in the lane, the connection and its
//! certificate, the question without a login, what the device asks for, a
//! place in the count ([`logins::place`]), and only then the same question
//! signed. A nonce that was used up is answered once more, for that is no
//! refusal; but that it was the nonce is a guess, or what the device says, so
//! the second answer takes a place of its own. Nothing else is sent twice.

use std::sync::Arc;
use std::time::Duration;

use nocturne_onvif::Secrets;
use nocturne_transport::digest::{Basic, Refusal, SignIn};
use serde_json::json;
use tokio::io::ReadBuf;
use tokio::time::Instant;
use zeroize::Zeroizing;

pub(crate) use super::wire::{NoReply, Reply, Request};
use super::{ByteStream, Lane, Lanes, Turn, dial, wire};
use crate::app::App;
use crate::error::{AppError, AppResult};
use crate::logins::{self, Before, Offered, Place, Reach, Visitor, Way, Word};

/// What an answer to a signed question says about the login.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// It was let in.
    In,
    Refused(Word),
    /// The same, and whoever asked finds out why.
    Doubted(Word),
    /// "This account may not do that."
    NotAllowed,
    /// Neither: the try stays in the count until this login works.
    Unclear,
}

pub(crate) type Judge = Arc<dyn Fn(&Reply) -> Verdict + Send + Sync>;

/// A question and how it is to be asked.
pub(crate) struct Ask {
    pub request: Request,
    /// `None`: nobody gave one. A device that wants one is not signed in to.
    pub login: Option<Offered>,
    /// It is never sent with a login: the clock of a device, asked before the
    /// login is made with it.
    pub open: bool,
    /// The login stands in the request itself, and its place in the count was
    /// taken by whoever wrote it there.
    pub inside: Option<Place>,
    pub patience: Duration,
    /// The longest answer that is read.
    pub most: usize,
    /// Our own secrets that are in the request. Those of the login join them.
    pub secrets: Secrets,
    pub judge: Judge,
    /// Where to ask, when it is not where the device answered before.
    pub reach: Option<Reach>,
}

/// An answer, and what is known by it.
pub(crate) struct Answered {
    /// Without our own secrets in it.
    pub reply: Reply,
    /// The login went out with the question. `false`: whoever asked there got
    /// the same answer.
    pub signed: bool,
}

/// How a question ended that got no usable answer.
#[derive(Debug)]
pub(crate) enum Failed {
    /// Nothing of the question left this computer, for this reason.
    Unasked(AppError),
    /// It wants a login, and there is none.
    NeedsLogin,
    /// It wants the password itself, and nobody has allowed that.
    OnlyBasic,
    /// The login was refused. The device counted it.
    Refused { word: Word, reply: Reply },
    /// It may have heard the question.
    Silent(NoReply),
}

impl Failed {
    /// For a person who asked this one thing.
    pub fn explain(self, visitor: &Visitor) -> AppError {
        let name = &visitor.device.name;
        let detail = |reason: &str| json!({"reason": reason, "device_id": visitor.device.id});
        match self {
            Failed::Unasked(err) => err,
            Failed::NeedsLogin => {
                AppError::unauthorized(format!("`{name}` asks for a login, and none was given"))
                    .with_details(detail("needs_login"))
            }
            Failed::OnlyBasic => AppError::forbidden(format!(
                "`{name}` takes only the password itself, which whoever listens could read. It was not sent: that needs a yes for this one device"
            ))
            .with_details(detail("only_basic")),
            Failed::Refused { word, .. } => AppError::unauthorized(match word {
                Word::Locked => format!("`{name}` says that this login is locked"),
                Word::Refused => format!("`{name}` refuses this login"),
                _ => format!("`{name}` refuses this login, or it is locked: it does not say which"),
            })
            .with_details(json!({
                "reason": "login_refused", "device_id": visitor.device.id, "word": word,
            })),
            Failed::Silent(why) => {
                let code = if why == NoReply::Late { "timeout" } else { "unavailable" };
                AppError::new(code, format!("`{name}`: {why}")).with_details(detail("no_answer"))
            }
        }
    }
}

impl From<AppError> for Failed {
    fn from(err: AppError) -> Failed {
        Failed::Unasked(err)
    }
}

/// An open connection between two questions.
pub(crate) struct Kept {
    io: ByteStream,
    door: SignIn,
    login: Option<Offered>,
    way: Way,
    reach: Reach,
    /// Whether its signer may say the password itself. Somebody may have taken
    /// that back since.
    basic: bool,
    pub(super) since: Instant,
}

/// Where a question of this way goes first when nothing is remembered: HTTPS,
/// and never HTTP because nobody answered there.
pub(crate) fn first_reach(visitor: &Visitor) -> Reach {
    let port = |name: &str, usual: u16| {
        visitor
            .make
            .as_ref()
            .and_then(|make| make.api.ports.get(name).copied())
            .unwrap_or(usual)
    };
    match visitor.way {
        Way::Rtsp => Reach {
            tls: false,
            port: port("rtsp", 554),
        },
        Way::Web | Way::Onvif => Reach {
            tls: true,
            port: port("https", 443),
        },
    }
}

fn host_line(visitor: &Visitor, reach: Reach) -> String {
    let host = crate::connect::canonical_host(&visitor.device.address);
    let host = match host.contains(':') && !host.starts_with('[') {
        true => format!("[{host}]"),
        false => host,
    };
    match (reach.tls, reach.port) {
        (true, 443) | (false, 80) => host,
        (_, port) => format!("{host}:{port}"),
    }
}

/// Nothing is to be read from a connection that rests: either it is as it was,
/// or the device closed it, or something is on it that belongs to no question.
fn rests(io: &mut ByteStream) -> bool {
    let mut byte = [0; 1];
    let mut buffer = ReadBuf::new(&mut byte);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    tokio::io::AsyncRead::poll_read(std::pin::Pin::new(io), &mut cx, &mut buffer).is_pending()
}

/// Everything one question needs, in one piece, so that the part of it that
/// must not be broken off can go on by itself.
struct Talk {
    app: App,
    visitor: Visitor,
    ask: Ask,
    reach: Reach,
    basic: bool,
    io: ByteStream,
    door: SignIn,
    /// Held until the answer is here.
    _turn: Option<Turn>,
}

/// Asks a device one thing.
pub(crate) async fn ask(app: &App, visitor: &Visitor, mut ask: Ask) -> Result<Answered, Failed> {
    if let Some(login) = &ask.login {
        ask.secrets = login.secrets().and(&ask.secrets);
    }
    // Before the queue and before any connection: who would be told.
    let before = logins::recognise(app, visitor)?;
    let reach = ask
        .reach
        .or(before.reach)
        .unwrap_or_else(|| first_reach(visitor));
    let make = visitor.make.as_deref();
    let lanes = app.state::<Lanes>();
    let turn = lanes.enter(&visitor.device, make, visitor.lane).await?;
    let login = ask.login.clone();
    let same = |one: &Kept| {
        one.way == visitor.way
            && one.reach == reach
            && one.basic == before.basic
            && match (&one.login, &login) {
                (Some(one), Some(other)) => one.is(other),
                (None, None) => true,
                _ => false,
            }
    };
    let mut kept = lanes.take(&visitor.device, make, same);
    if kept.as_mut().is_some_and(|kept| !rests(&mut kept.io)) {
        kept = None;
    }
    let (io, door) = match kept {
        Some(kept) if logins::has_two(app, visitor) => (kept.io, kept.door),
        // The connection is as good as a new one, the nonce is not.
        Some(kept) => (kept.io, door(&ask, &before)),
        None => (
            dial(app, &visitor.device, reach.port, reach.tls).await?,
            door(&ask, &before),
        ),
    };
    let talk = Talk {
        app: app.clone(),
        visitor: visitor.clone(),
        ask,
        reach,
        basic: before.basic,
        io,
        door,
        _turn: turn,
    };
    talk.go().await
}

fn door(ask: &Ask, before: &Before) -> SignIn {
    let login = ask
        .login
        .as_ref()
        .filter(|_| !ask.open)
        .map(|offered| offered.login(before.realm.as_deref()));
    let basic = if before.basic {
        Basic::Allowed
    } else {
        Basic::Never
    };
    SignIn::new(login, basic)
}

impl Talk {
    async fn go(mut self) -> Result<Answered, Failed> {
        if let Some(place) = self.ask.inside.take() {
            return self.finish(place).await;
        }
        // Where the device asked for the login at the question before this one,
        // on this same connection, it is given at once.
        if self.door.realm().is_none() {
            let reply = self.send(None).await.map_err(Failed::Silent)?;
            if reply.status != 401 || self.ask.open {
                return Ok(self.done(reply, false));
            }
            self.hear(&reply)?;
            if !reply.stays {
                self.again().await?;
            }
        }
        let place = self.place().await?;
        self.finish(place).await
    }

    /// The device asks for a login: can it be answered?
    fn hear(&mut self, reply: &Reply) -> Result<(), Failed> {
        let Err(why) = self.door.refused(&reply.challenges) else {
            return Ok(());
        };
        let device = &self.visitor.device;
        Err(match why {
            Refusal::NoLogin { .. } => Failed::NeedsLogin,
            Refusal::OnlyBasic { .. } => Failed::OnlyBasic,
            Refusal::OtherRealm { .. } => Failed::Unasked(logins::stranger(device, "realm")),
            Refusal::Refused { .. } | Refusal::Unknown { .. } | Refusal::Unsendable => {
                Failed::Unasked(
                    AppError::new("unsupported", format!("`{}`: {why}", device.name)).with_details(
                        json!({"reason": "no_way_to_sign_in", "device_id": device.id}),
                    ),
                )
            }
        })
    }

    async fn place(&mut self) -> Result<Place, Failed> {
        let offered = self.ask.login.clone().ok_or(Failed::NeedsLogin)?;
        let realm = self.door.realm();
        let place = logins::place(&self.app, &self.visitor, &offered, realm.as_deref()).await?;
        // It may have taken a while, and the device may have closed since.
        if !rests(&mut self.io) {
            self.again().await?;
        }
        Ok(place)
    }

    async fn again(&mut self) -> AppResult<()> {
        self.io = dial(
            &self.app,
            &self.visitor.device,
            self.reach.port,
            self.reach.tls,
        )
        .await?;
        Ok(())
    }

    /// The signed question, which goes on to its end also when nobody waits
    /// for it any longer: a refusal that arrives where nobody listens is a
    /// wrong try nobody knows of.
    async fn finish(self, place: Place) -> Result<Answered, Failed> {
        match tokio::spawn(self.signed(place)).await {
            Ok(ended) => ended,
            Err(_) => Err(Failed::Silent(NoReply::BrokenOff)),
        }
    }

    async fn signed(mut self, mut place: Place) -> Result<Answered, Failed> {
        loop {
            let (verb, line) = (self.ask.request.verb, self.ask.request.line.clone());
            let signed = self.door.sign(verb, &line).map_err(|why| {
                AppError::invalid(format!("`{}`: {why}", self.visitor.device.name))
            })?;
            let line = signed.map(|line| Zeroizing::new(line.as_bytes().to_vec()));
            if let Some(line) = &line {
                self.hide(line);
            }
            place.leaves();
            let sent = self.send(line.as_ref().map(|line| line.as_slice())).await;
            let reply = match sent {
                Ok(reply) => reply,
                Err(why @ NoReply::Unfit(_)) => {
                    place.unsent();
                    return Err(Failed::Silent(why));
                }
                // The place stays taken: what the device made of it is not
                // known.
                Err(why) => return Err(Failed::Silent(why)),
            };
            let verdict = match reply.status {
                // Only the nonce was used up, as it seems. Until the next
                // answer says so this one counts.
                401 if line.is_some() && self.door.refused(&reply.challenges).is_ok() => {
                    drop(place);
                    if !reply.stays {
                        self.again().await?;
                    }
                    place = self.place().await?;
                    continue;
                }
                _ => (self.ask.judge)(&reply),
            };
            return match verdict {
                Verdict::In => {
                    self.door.accepted();
                    place.worked(self.door.realm().as_deref(), self.reach);
                    Ok(self.done(reply, true))
                }
                Verdict::Refused(word) => {
                    place.refused(word);
                    Err(Failed::Refused {
                        word,
                        reply: self.clean(reply),
                    })
                }
                Verdict::Doubted(word) => {
                    place.doubted(word);
                    Err(Failed::Refused {
                        word,
                        reply: self.clean(reply),
                    })
                }
                Verdict::NotAllowed => {
                    place.not_allowed();
                    Ok(self.done(reply, true))
                }
                Verdict::Unclear => {
                    place.unclear((200..300).contains(&reply.status));
                    Ok(self.done(reply, true))
                }
            };
        }
    }

    async fn send(&mut self, authorization: Option<&[u8]>) -> Result<Reply, NoReply> {
        let host = host_line(&self.visitor, self.reach);
        let exchange = wire::exchange(
            &mut self.io,
            &host,
            &self.ask.request,
            authorization,
            self.ask.most,
        );
        let ended = tokio::time::timeout(self.ask.patience, exchange)
            .await
            .unwrap_or(Err(NoReply::Late));
        tracing::debug!(
            device = %self.visitor.device.name,
            request = %self.ask.request.name,
            signed = authorization.is_some(),
            answer = ?ended.as_ref().map(|reply| reply.status),
            "asked"
        );
        ended
    }

    /// What the line that signs holds is a secret of ours as well: the answer
    /// in it can be tried against a list of passwords at leisure.
    fn hide(&mut self, line: &[u8]) {
        let secrets = std::mem::take(&mut self.ask.secrets);
        let text = String::from_utf8_lossy(line);
        let (scheme, rest) = text.split_once(' ').unwrap_or((&*text, ""));
        let answer = if scheme.eq_ignore_ascii_case("basic") {
            rest
        } else {
            rest.split("response=\"")
                .nth(1)
                .and_then(|rest| rest.split('"').next())
                .unwrap_or_default()
        };
        self.ask.secrets = secrets.with(answer);
    }

    /// The answer without anything of ours that must not be kept.
    fn clean(&self, mut reply: Reply) -> Reply {
        let secrets = &self.ask.secrets;
        if let Some(location) = &reply.location {
            reply.location = Some(secrets.out_of(location));
        }
        // A picture holds no words.
        if reply.body.starts_with(&[0xff, 0xd8]) || secrets.is_empty() {
            return reply;
        }
        let text = String::from_utf8_lossy(&reply.body);
        if secrets.are_in(&text) {
            reply.body = secrets.out_of(&text).into_bytes();
        }
        reply
    }

    fn done(mut self, reply: Reply, signed: bool) -> Answered {
        let (reply, reach) = (self.clean(reply), self.reach);
        if reply.stays && self.visitor.lane == Lane::Question {
            let (app, visitor) = (self.app.clone(), self.visitor.clone());
            let kept = Kept {
                io: self.io,
                door: self.door,
                login: self.ask.login.take(),
                way: visitor.way,
                reach,
                basic: self.basic,
                since: Instant::now(),
            };
            app.state::<Lanes>()
                .keep(&app, &visitor.device, visitor.make.as_deref(), kept);
        }
        Answered { reply, signed }
    }
}
