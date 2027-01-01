//! The place as Places says it, once that is in the build: it knows racks,
//! sockets, port tests and who moved, and it knows them better.

use std::collections::HashMap;

use nocturne_app::App;
use nocturne_app::error::AppResult;
use nocturne_drivers::ifname;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Building, Does, NotRead, Offer, Place, Places, Port, Reading, Where, Word};
use crate::db::World;
use crate::model::Direct;
use crate::place::line;

/// The most one question may hold.
const AT_ONCE: usize = 1_000;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Answer {
    reading: Told,
    rows: Vec<Row>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Told {
    read: usize,
    of: usize,
    oldest_at: Option<i64>,
    not_read: Vec<ToldNotRead>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct ToldNotRead {
    device_id: String,
    name: String,
    why: String,
    since: Option<i64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Row {
    query: Option<String>,
    word: Option<Word>,
    text: String,
    how: Vec<String>,
    thing: Thing,
    near: Option<Near>,
    on: Option<On>,
    place: Option<PlaceRow>,
    offers: Vec<Value>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Thing {
    #[serde(rename = "ref")]
    reference: Option<String>,
    device_id: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Near {
    device_id: Option<String>,
    device: String,
    port: Option<String>,
    others: Option<usize>,
    at: Option<i64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct On {
    name: String,
    port: Option<String>,
    doubt: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct PlaceRow {
    path: Vec<Step>,
    sure: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Step {
    id: String,
    kind: String,
    name: String,
}

/// Ask Places; `None` where the build has none.
pub async fn ask(app: &App, world: &World) -> AppResult<Option<Places>> {
    if !app.methods().contains(&"places.where") {
        return Ok(None);
    }
    let ids: Vec<&str> = world.cameras().map(|row| row.device.id.as_str()).collect();
    let mut of = HashMap::with_capacity(ids.len());
    let mut reading = Reading::default();
    for some in ids.chunks(AT_ONCE) {
        let refs: Vec<String> = some.iter().map(|id| format!("gear:dev:{id}")).collect();
        let answer: Answer =
            serde_json::from_value(app.rpc("places.where", json!({"refs": refs})).await?)?;
        reading = Reading {
            read: answer.reading.read,
            of: answer.reading.of,
            oldest_at: answer.reading.oldest_at,
            not_read: answer
                .reading
                .not_read
                .into_iter()
                .map(|switch| NotRead {
                    device_id: switch.device_id,
                    name: switch.name,
                    why: switch.why,
                    since: switch.since,
                })
                .collect(),
            ..Reading::default()
        };
        for row in answer.rows {
            let id = row.thing.device_id.clone().or_else(|| {
                [&row.query, &row.thing.reference]
                    .into_iter()
                    .flatten()
                    .find_map(|text| text.strip_prefix("gear:dev:").map(str::to_string))
            });
            if let Some(id) = id {
                let direct = world.camera(&id).direct.as_ref();
                let place = place(row, direct);
                of.insert(id, place);
            }
        }
    }
    Ok(Some(Places { of, reading }))
}

fn place(row: Row, direct: Option<&Direct>) -> Place {
    let word = row.word.unwrap_or(Word::Never);
    let direct = direct.is_some_and(|direct| {
        row.near.as_ref().is_some_and(|near| {
            near.device_id.as_deref() == Some(&direct.switch)
                && near
                    .port
                    .as_deref()
                    .is_some_and(|port| ifname::same(port, &direct.port))
        })
    });
    let step = |kinds: &[&str]| {
        row.place.as_ref().and_then(|place| {
            place
                .path
                .iter()
                .find(|step| kinds.contains(&step.kind.as_str()))
        })
    };
    let doubt = row.on.as_ref().and_then(|on| on.doubt.clone());
    let mut said = line::Said::new(word);
    said.shown = Where {
        // Its own sentence, for the words that only it has.
        line: row.text.trim_end_matches('.').to_string(),
        under: None,
        word,
        // Alone on a port is not a proof; a person's word is, and so is a port
        // that was tested.
        exact: doubt.is_none()
            && match word {
                Word::Port => direct,
                Word::Shared | Word::BoxPort => true,
                _ => false,
            },
        building: step(&["building", "mast"]).map(|step| Building {
            reference: Some(step.id.clone()),
            name: step.name.clone(),
            sure: row.place.as_ref().is_some_and(|place| place.sure),
            from: "places".into(),
        }),
        floor: step(&["floor"]).map(|step| step.name.clone()),
        switch: row.near.as_ref().map(|near| Port {
            device_id: near.device_id.clone(),
            name: near.device.clone(),
            port: near.port.as_deref().map(line::port_name),
        }),
        on_box: row.on.as_ref().map(|on| Port {
            device_id: None,
            name: on.name.clone(),
            port: on.port.clone(),
        }),
        others: row.near.as_ref().and_then(|near| near.others),
        at: row.near.as_ref().and_then(|near| near.at),
        doubt,
        written: None,
        offers: row.offers.iter().filter_map(offer).collect(),
    };
    // What only it can say is said in its words; the rest in ours, so that one
    // list does not hold two kinds of line.
    let theirs = matches!(
        word,
        Word::OneOf
            | Word::Shared
            | Word::Conflict
            | Word::BehindSwitch
            | Word::Placed
            | Word::Last
            | Word::Never
            | Word::NotRead
            | Word::NoMac
            | Word::Through
    );
    let mut place = if theirs {
        Place {
            shown: said.shown,
            ..Place::default()
        }
    } else {
        line::finish(said, nocturne_app::util::now_ms())
    };
    place.text = row.text;
    place.how = row.how;
    place
}

/// An offer this feature can press as well. One of a shape it does not know
/// is left to the page it comes from.
fn offer(value: &Value) -> Option<Offer> {
    let label = value["label"].as_str()?.to_string();
    let does: Does = serde_json::from_value(value["does"].clone()).ok()?;
    Some(Offer {
        label,
        does,
        beside: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shape is the one of `docs/dev/spec-physical.md`, "Where is it".
    #[test]
    fn the_answer_of_places_becomes_the_same_line() {
        let row = |value: Value| place(serde_json::from_value(value).unwrap(), None);
        let on_port = row(json!({
            "word": "port",
            "text": "On SW-B2 port 7, alone there. In Building B, because it is on SW-B2 port 7.",
            "near": {"device_id": "s1", "device": "SW-B2", "port": "7", "others": 0, "at": 5},
            "place": {"id": "p1", "sure": true, "path": [
                {"id": "b1", "kind": "building", "name": "Building B"},
                {"id": "f1", "kind": "floor", "name": "floor 1"}]},
            "offers": [{"label": "Set its place", "does": {"go": "/places"}}, {"label": "?"}],
        }));
        assert_eq!(
            on_port.shown.line,
            "SW-B2 port 7, alone there: directly, or through something nobody can read · \
             Building B, floor 1"
        );
        assert!(!on_port.shown.exact, "alone there is no proof");
        assert_eq!(on_port.shown.offers.len(), 1);

        let air = row(json!({
            "word": "air",
            "text": "Behind the radio link HQ – Barn, on the Barn side.",
        }));
        assert_eq!(
            air.shown.line,
            "Behind the radio link HQ – Barn, on the Barn side"
        );
        let unknown = row(json!({"word": "never", "text": "In no table."}));
        assert_eq!(unknown.shown.line, "In no table");
    }
}
