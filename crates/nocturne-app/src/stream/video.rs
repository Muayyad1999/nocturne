//! A stream of pictures, signed in to as the ledger allows.

use nocturne_video::{Address, Ask, Basic, Error, Session};
use serde_json::json;

use super::{Lane, stream};
use crate::app::App;
use crate::connect::canonical_host;
use crate::error::{AppError, AppResult};
use crate::logins::{self, Offered, Reach, Visitor, Word};

/// Opens the stream at `path` of a device. Nothing plays yet. The place in the
/// lane is held as long as the session lives.
pub(crate) async fn open(
    app: &App,
    visitor: &Visitor,
    login: Option<&Offered>,
    reach: Reach,
    path: &str,
) -> AppResult<(Session, bool)> {
    let before = logins::recognise(app, visitor)?;
    let device = &visitor.device;
    let url = address(&device.address, reach, path)?;
    let io = stream(
        app,
        device,
        visitor.make.as_ref(),
        reach.port,
        reach.tls,
        Lane::Stream,
    )
    .await?;
    let mut ask = Ask {
        basic: if before.basic {
            Basic::Allowed
        } else {
            Basic::Never
        },
        ..Ask::new(url)
    };
    let Some(offered) = login else {
        let session = nocturne_video::open(io, ask)
            .await
            .map_err(|why| explain(visitor, false, &why))?;
        return Ok((session, false));
    };
    let mut place = logins::place(app, visitor, offered, before.realm.as_deref()).await?;
    let mut login = offered.login(before.realm.as_deref());
    if !place.has_two() {
        login = login.once();
    }
    ask.login = Some(login.clone());
    place.leaves();
    // It goes on to its end also when nobody waits for it any longer: see
    // `http`.
    let opened = tokio::spawn(async move {
        let opened = nocturne_video::open(io, ask).await;
        let used = login.was_used();
        if !used {
            place.unsent();
            return (opened, false);
        }
        if let Some(more) = login.refusals().checked_sub(1).filter(|more| *more > 0) {
            place.and_more(more);
        }
        match &opened {
            Ok(session) => place.worked(session.realm().as_deref(), reach),
            // Who was asked for a login and then hears this, was let in.
            Err(Error::NotFound | Error::Full) => place.worked(None, reach),
            Err(Error::Refused { .. }) => place.refused(Word::RefusedOrLocked),
            Err(Error::NotAllowed) => place.not_allowed(),
            Err(_) => drop(place),
        }
        (opened, true)
    })
    .await;
    match opened {
        Ok((Ok(session), used)) => Ok((session, used)),
        Ok((Err(why), used)) => Err(explain(visitor, used, &why)),
        Err(_) => Err(AppError::unavailable(format!(
            "the stream of `{}` broke off",
            device.name
        ))),
    }
}

/// The address is made here and not taken: one that somebody hands in could
/// lead to another device, with this one's login.
fn address(host: &str, reach: Reach, path: &str) -> AppResult<Address> {
    let host = canonical_host(host);
    let host = match host.contains(':') && !host.starts_with('[') {
        true => format!("[{host}]"),
        false => host,
    };
    if !path.starts_with('/') {
        return Err(AppError::invalid(
            "the path of a stream begins with `/`: `/live/main`, for example",
        ));
    }
    let scheme = if reach.tls { "rtsps" } else { "rtsp" };
    format!("{scheme}://{host}:{}{path}", reach.port)
        .parse::<Address>()
        .map_err(|why| AppError::invalid(why.to_string()))
}

fn explain(visitor: &Visitor, used: bool, why: &Error) -> AppError {
    let device = &visitor.device;
    let (code, reason) = match why {
        Error::Refused { .. } if used => ("unauthorized", "login_refused"),
        Error::Refused { .. } => ("unauthorized", "needs_login"),
        Error::NotAllowed => ("unauthorized", "not_allowed"),
        Error::OnlyBasic { .. } => ("forbidden", "only_basic"),
        Error::OtherRealm { .. } => return logins::stranger(device, "realm"),
        Error::Full => ("conflict", "full"),
        Error::NotFound => ("not_found", "no_stream"),
        Error::Silent => ("timeout", "no_answer"),
        _ => ("unavailable", "no_answer"),
    };
    AppError::new(code, format!("`{}`: {why}", device.name))
        .with_details(json!({"reason": reason, "device_id": device.id}))
}
