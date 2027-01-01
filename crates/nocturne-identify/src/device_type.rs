//! Which device type fits what a thing turned out to be.
//!
//! A device type (a profile) says for whom it is written: for the firmware of
//! a maker, or for anything that speaks an open protocol, and for which kinds.
//! It is chosen by itself only when nothing is left open. "A camera or a
//! recorder" chooses none, because the two are spoken to differently and the
//! wrong one would read nonsense for months; both are offered with their
//! reasons, and the first signed-in reading or a person decides.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::identity::{Identity, Question, Said, Word};
use crate::kind::Kind;
use crate::observation::{Observation, State};
use crate::packs::Packs;
use crate::say::list;

/// What a device type says of itself: `detect: {identity: …}` in its file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeantFor {
    /// The maker whose firmware it knows, by its id in the packs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub builder: Option<String>,
    /// Or what it has to speak, whoever made it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaks: Option<Speaks>,
    pub kind: Vec<Kind>,
}

/// An open protocol a device type rests on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Speaks {
    Onvif,
    Rtsp,
}

/// What comes out: at most one is chosen, and every one that is possible is
/// offered.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    /// Proposed by itself. The first reading after a login confirms it or
    /// takes it back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen: Option<String>,
    pub offered: Vec<Offer>,
    /// What is still missing for a choice, when there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<String>,
}

/// One device type that is possible, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub id: String,
    pub why: Vec<String>,
}

/// Compares what is known of a thing with the device types there are. They are
/// given by id; the order changes nothing.
pub fn choose<'a>(
    packs: &Packs,
    identity: &Identity,
    seen: &[Observation],
    types: impl IntoIterator<Item = (&'a str, &'a MeantFor)>,
) -> Choice {
    let (kind, builder) = (&identity.kind, &identity.builder);
    if kind.word < Word::Likely {
        return Choice {
            open: Some("it is not clear yet what it is".to_owned()),
            ..Choice::default()
        };
    }
    let (mut by_builder, mut by_protocol) = (Vec::new(), Vec::new());
    for (id, meant) in types {
        if !meant
            .kind
            .iter()
            .any(|one| kind.values().iter().any(|value| value == one.id()))
        {
            continue;
        }
        let mut why = vec![because(packs, Question::Kind, kind)];
        match (&meant.builder, meant.speaks) {
            (Some(wanted), _) => {
                if builder.word >= Word::Likely && builder.values().contains(wanted) {
                    why.push(because(packs, Question::Builder, builder));
                    by_builder.push(Offer {
                        id: id.to_owned(),
                        why,
                    });
                }
            }
            (None, Some(protocol)) => {
                if let Some(heard) = speaks(packs, seen, protocol) {
                    why.push(heard);
                    by_protocol.push(Offer {
                        id: id.to_owned(),
                        why,
                    });
                }
            }
            (None, None) => {}
        }
    }
    // One that knows the maker's firmware reads more than one that knows only
    // what every make speaks.
    let several_builders = !by_builder.is_empty() && builder.value.is_none();
    let mut offered = if by_builder.is_empty() {
        by_protocol
    } else {
        by_builder
    };
    offered.sort_by(|a, b| a.id.cmp(&b.id));
    let one_kind = kind.value.is_some();
    let chosen = match offered.as_slice() {
        [one] if one_kind && !several_builders => Some(one.id.clone()),
        _ => None,
    };
    let open = match (&chosen, offered.len()) {
        (Some(_), _) => None,
        (None, 0) => Some("no device type is made for it".to_owned()),
        (None, _) if !one_kind => {
            let kinds: Vec<String> = kind
                .values()
                .iter()
                .filter_map(|kind| Kind::from_id(kind).map(Kind::a))
                .collect();
            Some(format!(
                "it is {}; signing in tells which",
                list(&kinds, "or")
            ))
        }
        (None, _) if several_builders => {
            let builders: Vec<&str> = builder
                .values()
                .iter()
                .map(|one| packs.name_of(Question::Builder, one))
                .collect();
            Some(format!(
                "it was built by {}; signing in tells which",
                list(&builders, "or")
            ))
        }
        (None, _) => Some("several device types are made for it".to_owned()),
    };
    Choice {
        chosen,
        offered,
        open,
    }
}

/// The strongest reason for an answer, with the answer in front.
fn because(packs: &Packs, question: Question, said: &Said) -> String {
    let answers: Vec<&str> = said
        .values()
        .iter()
        .map(|answer| packs.name_of(question, answer))
        .collect();
    let answers = list(&answers, "or");
    let what = match question {
        Question::Builder => format!("built by {answers}"),
        _ => answers,
    };
    match said.why.first() {
        Some(reason) => format!("{what}, {}: {}", said.word.id(), reason.says),
        None => format!("{what}, {}", said.word.id()),
    }
}

fn speaks(packs: &Packs, seen: &[Observation], protocol: Speaks) -> Option<String> {
    let fields: &[&str] = match protocol {
        Speaks::Onvif => &["onvif.answers"],
        // Any answer to the first line of the protocol will do, a demand for a
        // login above all.
        Speaks::Rtsp => &["rtsp.status"],
    };
    // The newest answer of every way, because a thing that does not answer on
    // one port may well do so on the next. Of two answers of one moment the
    // one that is no `false` counts, whichever came first in the list.
    let mut newest: BTreeMap<&str, (i64, bool, String)> = BTreeMap::new();
    for one in seen
        .iter()
        .filter(|one| fields.contains(&one.field.as_str()) && one.state == State::Value)
    {
        // `false` is the answer of something that was asked and does not.
        let does = !one.is_false();
        let heard = (one.at, does, crate::say::seen(packs, one));
        let known = newest.entry(&one.via).or_insert_with(|| heard.clone());
        *known = heard.max(known.clone());
    }
    newest
        .into_values()
        .filter(|(_, does, _)| *does)
        .max()
        .map(|(_, _, says)| says)
}
