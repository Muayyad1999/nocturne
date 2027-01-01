//! The requests of a maker's own page, asked through the one door. Which there
//! are, what may go out and what an answer means stands in the file of the
//! make ([`nocturne_drivers::web`]).

use std::sync::Arc;
use std::time::Duration;

use nocturne_drivers::camera::Purpose;
use nocturne_drivers::web::spec::{Asks, TriesLeft};
use nocturne_drivers::web::tree::{Path, said};
use nocturne_drivers::web::{self, Ask, Heard, Know, Make, Outcome, Rendered};
use nocturne_drivers::web::{answer, fill::Sent};
use nocturne_onvif::Secrets;
use zeroize::Zeroizing;

use super::http::{self, Answered, Failed, Reply, Request, Verdict};
use crate::app::App;
use crate::error::{AppError, AppResult};
use crate::logins::{self, Offered, Reach, Visitor, Word};

/// What was heard, and whether the login went out for it.
pub(crate) struct Said {
    pub heard: Heard,
    pub signed: bool,
}

/// The harmless first question of a make: what the device is. It is what a
/// login is tried with.
pub(crate) fn first_question(make: &Make) -> Option<Ask> {
    make.reads.get("facts")?.iter().find_map(|read| {
        let Asks::Request(name) = &read.asks else {
            return None;
        };
        let signs_in = read.login && make.request(name).is_some_and(|request| request.login);
        signs_in.then(|| {
            read.with.iter().fold(Ask::new(name), |ask, (name, value)| {
                ask.with(name, value.clone())
            })
        })
    })
}

/// Asks a question that only reads.
pub(crate) async fn read(
    app: &App,
    visitor: &Visitor,
    make: &Arc<Make>,
    login: Option<Offered>,
    ask: &Ask,
    reach: Option<Reach>,
) -> Result<Said, Failed> {
    let rendered = make
        .render(Purpose::Read, ask, &Know::default())
        .map_err(|why| AppError::invalid(why.to_string()))?;
    let (name, signs_in) = (rendered.name.clone(), rendered.login);
    let asked = http::Ask {
        request: written(make, &rendered)?,
        login: login.filter(|_| signs_in),
        open: !signs_in,
        inside: None,
        patience: Duration::from_secs(u64::from(make.api.pace.answer_s)),
        most: make.api.pace.answer_kib as usize * 1024,
        secrets: Secrets::none(),
        judge: {
            let (make, name) = (make.clone(), name.clone());
            Arc::new(move |reply| verdict(judge(&make, &name, reply).outcome))
        },
        reach,
    };
    let Answered { reply, signed } = http::ask(app, visitor, asked).await?;
    // Once more, of the answer without our secrets in it.
    let mut heard = judge(make, &name, &reply);
    heard.why = heard.why.map(|why| rendered.without_secrets(&why));
    Ok(Said { heard, signed })
}

fn judge(make: &Make, name: &str, reply: &Reply) -> Heard {
    match make.request(name) {
        Some(request) => make.judge(
            request,
            &answer::Reply {
                status: reply.status,
                kind: &reply.kind,
                body: &reply.body,
            },
        ),
        None => Heard::of(Outcome::Broken, "no such request"),
    }
}

fn verdict(outcome: Outcome) -> Verdict {
    match outcome {
        Outcome::Done | Outcome::Empty | Outcome::Absent => Verdict::In,
        // Which of the two it is, only few of them say, and not here.
        Outcome::LoginRefused => Verdict::Refused(Word::RefusedOrLocked),
        Outcome::NotAllowed => Verdict::NotAllowed,
        _ => Verdict::Unclear,
    }
}

fn written(make: &Make, rendered: &Rendered) -> AppResult<Request> {
    let (kind, body) = match &rendered.body {
        Sent::Nothing { .. } => (None, Zeroizing::default()),
        Sent::Text { kind, text } => (
            Some((*kind).to_string()),
            Zeroizing::new(text.clone().into_bytes()),
        ),
        Sent::File { .. } => {
            return Err(AppError::invalid(format!(
                "`{}` carries a file, and no reading does",
                rendered.name
            )));
        }
    };
    Ok(Request {
        name: format!("{}/{}", make.id, rendered.name),
        verb: rendered.verb.as_str(),
        line: Zeroizing::new(rendered.line.clone()),
        kind,
        body,
        say_empty: matches!(rendered.body, Sent::Nothing { say_empty: true }),
    })
}

/// Asks a device that tells it how many tries are left, without a login. It is
/// believed: that is the one number that counts what others tried as well.
/// Gives whether it says that it is locked; `None` where it says nothing.
pub(crate) async fn tries_left(
    app: &App,
    visitor: &Visitor,
    make: &Arc<Make>,
    reach: Option<Reach>,
) -> AppResult<Option<bool>> {
    let Some(tells) = &make.api.login.tells else {
        return Ok(None);
    };
    let ask = Ask::new(&tells.request);
    // It is a help and no condition: what it cannot say is assumed.
    let Ok(said) = read(app, visitor, make, None, &ask, reach).await else {
        return Ok(None);
    };
    let Told {
        left,
        unlock_s,
        locked,
    } = told(tells, &said.heard);
    if left.is_none() && locked.is_none() {
        return Ok(None);
    }
    // Where it has no word for it, no try left is the word. That it says how
    // long a lock would last is none.
    let locked = locked.or((left == Some(0)).then_some(true));
    logins::told(app, visitor, left, locked, unlock_s)?;
    Ok(locked)
}

struct Told {
    left: Option<u32>,
    unlock_s: Option<u32>,
    locked: Option<bool>,
}

fn told(tells: &TriesLeft, heard: &Heard) -> Told {
    let at = |path: &str| {
        Path::read(path)
            .ok()
            .and_then(|path| heard.tree.text_at(&path))
            .as_ref()
            .and_then(said)
    };
    let number = |path: &Option<String>| path.as_deref().and_then(at)?.trim().parse().ok();
    let locked = tells.locked.as_ref().and_then(|(path, yes, no)| {
        let word = at(path)?;
        let is = |value| said(value).is_some_and(|value| value.eq_ignore_ascii_case(&word));
        if is(yes) {
            Some(true)
        } else {
            is(no).then_some(false)
        }
    });
    Told {
        left: number(&tells.tries),
        unlock_s: number(&tells.unlock_s),
        locked,
    }
}

/// How a question ended, in the words of a file's own questions. For a person
/// who tried a login, and for whoever reads a topic.
pub(crate) fn explain(name: &str, heard: &web::Heard) -> String {
    match &heard.why {
        Some(why) => format!("`{name}` answered: {why}"),
        None => format!("`{name}` answered, and not in the words of its type"),
    }
}
