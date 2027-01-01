//! The open standard, asked through the one door: [`nocturne_onvif`] knows
//! what to ask and what an answer means, and here is the door it goes through.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use nocturne_onvif::{
    Address, Args, Call, Device, Failure, Fill, Kind, NoAnswer, Now, Op, Purpose, Reached, Reply,
    Request, Secrets, Sign, Token, tree,
};
use parking_lot::Mutex;
use tokio::time::Instant;
use zeroize::Zeroizing;

use super::http::{self, Failed, NoReply, Verdict};
use crate::app::App;
use crate::error::{AppError, AppResult};
use crate::logins::{self, Offered, Place, Reach, Visitor, Word};

/// One login at one device, for as long as somebody asks it something.
struct Door {
    app: App,
    visitor: Visitor,
    login: Option<Offered>,
    reach: Reach,
    /// Tries that were counted for a token that is about to be sent.
    counted: Mutex<Vec<Place>>,
    /// Why nothing was sent, in our own words.
    why: Mutex<Option<AppError>>,
    /// The device looked at the login and took it.
    signed: AtomicBool,
}

#[async_trait]
impl Call for Door {
    fn reached(&self) -> Reached {
        let host = crate::connect::canonical_host(&self.visitor.device.address);
        Reached::new(self.reach.tls, &host, self.reach.port)
    }

    fn now(&self) -> Now {
        static START: OnceLock<Instant> = OnceLock::new();
        Now {
            utc: Utc::now(),
            steady: START.get_or_init(Instant::now).elapsed(),
        }
    }

    async fn call(&self, to: &Address, ask: &Request) -> Result<Reply, NoAnswer> {
        let mut message = [0; 16];
        getrandom::fill(&mut message).map_err(|err| NoAnswer::NotSent(err.to_string()))?;
        let body = ask.bytes(&Fill {
            secret: &|_| None,
            now: Utc::now(),
            message,
        })?;
        let (login, inside) = match ask.sign() {
            Sign::Nothing => (None, None),
            Sign::Http => (self.login.clone(), None),
            // Its place was taken when the token was made.
            Sign::Token(_) => (None, self.counted.lock().pop()),
        };
        if matches!(ask.sign(), Sign::Http) && login.is_none() {
            return Err(NoAnswer::NoLogin);
        }
        let op = ask.op();
        let known = self.login.as_ref().map(Offered::secrets);
        let asked = http::Ask {
            request: http::Request {
                name: format!("onvif/{op}"),
                verb: "POST",
                line: Zeroizing::new(to.path().to_string()),
                kind: Some(ask.content_type()),
                body: Zeroizing::new(body.as_bytes().to_vec()),
                say_empty: false,
            },
            login,
            open: matches!(ask.sign(), Sign::Nothing),
            inside,
            patience: PATIENCE,
            most: MOST,
            secrets: known.map_or_else(Secrets::none, |known| known.and(body.secrets())),
            judge: Arc::new(move |reply| verdict(op, reply)),
            reach: Some(Reach {
                tls: to.scheme() == "https",
                port: to.port(),
            }),
        };
        let reply = match http::ask(&self.app, &self.visitor, asked).await {
            Ok(answered) => {
                if answered.signed {
                    self.signed.store(true, Ordering::Relaxed);
                }
                answered.reply
            }
            // What the device said to it, the engine judges.
            Err(Failed::Refused { reply, .. }) => reply,
            Err(Failed::NeedsLogin) => return Err(NoAnswer::NoLogin),
            Err(Failed::OnlyBasic) => return Err(NoAnswer::OnlyBasic),
            Err(Failed::Unasked(err)) => {
                let said = err.message.clone();
                *self.why.lock() = Some(err);
                return Err(NoAnswer::NotSent(said));
            }
            Err(Failed::Silent(why)) => {
                return Err(match why {
                    NoReply::Unfit(why) => NoAnswer::NotSent(why.to_string()),
                    NoReply::Closed => NoAnswer::Closed,
                    NoReply::BrokenOff => NoAnswer::BrokenOff,
                    NoReply::Late => NoAnswer::Timeout,
                    why @ (NoReply::TooLong(_) | NoReply::Garbled(_)) => {
                        NoAnswer::Garbled(why.to_string())
                    }
                });
            }
        };
        let text = |line: Vec<u8>| String::from_utf8_lossy(&line).into_owned();
        Ok(Reply {
            status: reply.status,
            challenges: reply.challenges.into_iter().map(text).collect(),
            location: reply.location,
            body: reply.body,
            secrets: body.secrets().clone(),
        })
    }

    async fn token(&self, created: DateTime<Utc>) -> Option<Token> {
        let login = self.login.as_ref()?;
        let place = match logins::recognise(&self.app, &self.visitor) {
            Ok(_) => logins::place(&self.app, &self.visitor, login, None).await,
            Err(err) => Err(err),
        };
        match place {
            Ok(place) => {
                self.counted.lock().push(place);
                Some(login.token(created))
            }
            Err(err) => {
                *self.why.lock() = Some(err);
                None
            }
        }
    }
}

const PATIENCE: Duration = Duration::from_secs(10);
/// The longest list a device of the standard gives has some hundred KiB.
const MOST: usize = 2 * 1024 * 1024;

/// What an answer says about the login. Only that: what it says to the
/// question, the engine reads.
fn verdict(op: Op, reply: &http::Reply) -> Verdict {
    let refused = Verdict::Doubted(Word::RefusedOrLocked);
    if reply.status == 401 {
        return refused;
    }
    match tree(op, &reply.body) {
        Ok(_) => Verdict::In,
        Err(fault) => match fault.kind {
            Kind::NeedsLogin => refused,
            // It looked at the question, so it was past the login.
            Kind::NotSupported | Kind::Refused if !fault.code.is_empty() => Verdict::In,
            _ if reply.status == 403 => Verdict::NotAllowed,
            _ => Verdict::Unclear,
        },
    }
}

/// Signs in with a question that changes nothing and that every account may
/// ask. Gives whether the device looked at the login at all.
pub(crate) async fn try_login(
    app: &App,
    visitor: &Visitor,
    login: Offered,
    reach: Reach,
) -> AppResult<bool> {
    let door = Arc::new(Door {
        app: app.clone(),
        visitor: visitor.clone(),
        login: Some(login.clone()),
        reach,
        counted: Mutex::default(),
        why: Mutex::default(),
        signed: AtomicBool::new(false),
    });
    let device = Device::meet(door.clone()).await;
    for op in [Op::GetDeviceInformation, Op::GetProfiles] {
        let asked = device.value(op, Args::none(), Purpose::Read).await;
        if door.signed.load(Ordering::Relaxed) {
            return Ok(true);
        }
        match asked {
            // Answered to a stranger; the next one may want to know who asks.
            Ok(_) => {}
            Err(failure) if failure.is_absent() => {}
            Err(Failure::Login { .. }) => {
                logins::refused_after_all(app, &visitor.device, &login)?;
                return Ok(true);
            }
            Err(Failure::NotAllowed { .. }) => return Ok(true),
            Err(failure) => {
                if let Some(err) = door.why.lock().take() {
                    return Err(err);
                }
                return Err(explain(visitor, &failure));
            }
        }
    }
    Ok(false)
}

fn explain(visitor: &Visitor, failure: &Failure) -> AppError {
    match failure {
        Failure::NoLogin => Failed::NeedsLogin.explain(visitor),
        Failure::OnlyBasic => Failed::OnlyBasic.explain(visitor),
        Failure::NoAnswer(NoAnswer::Timeout) => Failed::Silent(NoReply::Late).explain(visitor),
        failure => AppError::unavailable(format!("`{}`: {failure}", visitor.device.name)),
    }
}
