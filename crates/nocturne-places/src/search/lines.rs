//! The answer in the line of a hit, from those who take a moment.

use std::future::Future;

use nocturne_app::{App, AppResult};
use nocturne_cabling::ident::{Names, Ref, RefKind, same_name};
use nocturne_cabling::model::Tone;
use serde::Deserialize;
use serde_json::json;
use tokio::time::{Instant, timeout_at};

use super::{
    ANSWERED, Hit, Hits, Matched, PATIENCE, is_an_address, same_address, view_of, word, written,
};
use crate::picture::Picture;
use crate::r#where::{self, Where, Word};

/// Somebody's work, until then. It goes on when nobody waits any more, so
/// what it finds is there for the next question.
async fn until<T: Send + 'static>(
    at: Instant,
    work: impl Future<Output = T> + Send + 'static,
) -> Option<T> {
    timeout_at(at, tokio::spawn(work)).await.ok()?.ok()
}

#[derive(Deserialize)]
struct InIpam {
    addresses: Vec<Address>,
}

#[derive(Deserialize)]
struct Address {
    ip: String,
    hostname: Option<String>,
}

pub(super) async fn with_answers(
    app: &App,
    picture: &Picture,
    q: &str,
    found: Vec<(Ref, Matched)>,
    anything: bool,
    limit: usize,
) -> AppResult<Hits> {
    let due = Instant::now() + PATIENCE;
    let mut partial = Vec::new();
    let asked: Vec<Ref> = found
        .iter()
        .map(|(of, _)| of.clone())
        .filter(|of| of.is(RefKind::Gear))
        .take(ANSWERED)
        .collect();
    // Whoever has an address that only begins so is not who was asked about.
    let whose = found.iter().any(|(_, by)| same_address(&by.text, q));
    let bare = (anything && is_an_address(q) && !whose).then(|| q.to_owned());
    let places = {
        let (app, picture, bare) = (app.clone(), picture.clone(), bare.clone());
        let refs = asked.clone();
        async move { r#where::in_lines(&app, &picture, &refs, bare.as_deref()).await }
    };
    let names = {
        let (app, q) = (app.clone(), q.to_owned());
        let wanted = anything && bare.is_none() && found.len() < limit;
        async move {
            if !wanted {
                return Ok(None);
            }
            app.rpc("ipam.search", json!({ "query": q }))
                .await
                .map(Some)
        }
    };
    let (places, names) = tokio::join!(until(due, places), until(due, names));
    let rows: Vec<Where> = match places {
        Some(Ok(rows)) => {
            if rows.iter().any(|row| row.word == Word::NotLooked) {
                partial.push("map");
            }
            rows
        }
        Some(Err(err)) => {
            tracing::warn!("the lines of a search have no answer: {err}");
            partial.push("map");
            Vec::new()
        }
        None => {
            partial.push("map");
            Vec::new()
        }
    };
    let view = view_of(picture);
    let mut hits: Vec<Hit> = found
        .into_iter()
        .map(|(of, matched)| written(&view, of, matched))
        .collect();
    let mut rows = rows.into_iter();
    for of in &asked {
        let Some(row) = rows.next() else { break };
        let hit = hits.iter_mut().find(|hit| hit.of.as_ref() == Some(of));
        if let Some(hit) = hit
            && row.word != Word::NotLooked
        {
            hit.line = row.text;
            hit.place = row.place.or_else(|| hit.place.take());
            hit.offers = row.offers;
        }
    }
    if let (Some(bare), Some(row)) = (bare, rows.next()) {
        let hit = match row.thing.as_ref().and_then(|thing| thing.of.clone()) {
            // The router knows its card, and somebody wrote down whose that is.
            Some(of) => {
                hits.retain(|hit| hit.of.as_ref() != Some(&of));
                let kind = word(&view, &of);
                Hit {
                    title: view.name(&of),
                    of: Some(of),
                    kind,
                    ..only_an_address(&bare, row)
                }
            }
            None => only_an_address(&bare, row),
        };
        hits.insert(0, hit);
        hits.truncate(limit);
    }
    match names {
        Some(Ok(None)) => {}
        Some(Ok(Some(answer))) => match serde_json::from_value::<InIpam>(answer) {
            Ok(found) => {
                let left = limit.saturating_sub(hits.len());
                let more: Vec<Hit> = found
                    .addresses
                    .into_iter()
                    .filter_map(|address| in_ipam(address, &hits))
                    .take(left)
                    .collect();
                hits.extend(more);
            }
            Err(err) => {
                tracing::warn!("ipam.search answered in an unknown form: {err}");
                partial.push("ipam");
            }
        },
        Some(Err(err)) => {
            // Without IPAM there is nobody who is slow.
            if err.code != "unknown_method" {
                tracing::warn!("ipam.search found nothing for places: {err}");
                partial.push("ipam");
            }
        }
        None => partial.push("ipam"),
    }
    Ok(Hits { hits, partial })
}

fn only_an_address(q: &str, row: Where) -> Hit {
    let name = row.thing.as_ref().and_then(|thing| thing.name.as_ref());
    Hit {
        of: None,
        kind: "address".into(),
        title: name.map_or_else(|| q.to_owned(), |name| name.text.clone()),
        line: row.text,
        tone: Tone::Quiet,
        place: row.place,
        matched: Matched {
            by: "address".into(),
            text: q.to_owned(),
        },
        offers: row.offers,
    }
}

/// An address IPAM has a name for, where nothing above is called that.
fn in_ipam(address: Address, hits: &[Hit]) -> Option<Hit> {
    let name = address.hostname.filter(|name| !name.trim().is_empty())?;
    if hits.iter().any(|hit| same_name(&hit.title, &name)) {
        return None;
    }
    Some(Hit {
        of: None,
        kind: "address".into(),
        title: r#where::one_line(&name),
        line: format!("{}, by IPAM", address.ip),
        tone: Tone::Quiet,
        place: None,
        matched: Matched {
            by: "address".into(),
            text: address.ip,
        },
        offers: Vec::new(),
    })
}
