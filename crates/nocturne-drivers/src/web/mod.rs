//! Cameras and recorders: a make is a file.
//!
//! A device type with a `kind` says how a maker's interface is asked and what
//! its answers mean in the [common words](crate::camera). This module checks
//! such a file, writes its requests and reads the answers. It sends nothing:
//! whoever has a connection hands it in.
//!
//! * [`spec`] is the file as types, [`merge`] lays a child over its parent and
//!   [`check`] refuses what would harm somebody;
//! * [`fill`] writes a request and holds the finished line against the policy,
//!   [`answer`] judges what came back, [`tree`] reads the three languages;
//! * [`field`] and [`forms`] turn a maker's value into ours and back,
//!   [`time`] a device's own time, [`seal`] a password where a make wants it
//!   written with its key;
//! * [`ask`] reads whole topics, [`setting`] settings both ways, [`deed`] says
//!   what an operation, a use or a stream is made of, [`events`] reads what a
//!   device reports by itself.
//!
//! Nothing in the files that ship has met a device in our hands: see
//! `maturity` and `proven` in `docs/profiles.md`.

pub mod answer;
pub mod ask;
mod check;
pub mod deed;
pub mod events;
pub mod field;
pub mod fill;
pub mod forms;
mod merge;
mod read;
pub mod seal;
pub mod setting;
pub mod spec;
pub mod standard;
pub mod time;
pub mod tree;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use serde_yaml_ng::{Mapping, Value as Yaml};

use crate::camera::Class;
use crate::profile::Origin;

pub use answer::{Heard, Outcome, Reply};
pub use ask::{Device, Gap, Question, Reading, Refusals, Span, Standard, Visit};
pub use deed::{Acted, Deed, Told, Wish};
pub use field::Target;
pub use fill::{Ask, Hidden, Know, Rendered, Unasked};
pub use spec::Make;

/// Whether a file describes a camera or a recorder and not a command line.
pub(crate) fn is_one(file: &Yaml) -> bool {
    file.get("kind").is_some()
}

pub(crate) use merge::merge;

/// What a file with a `kind` shares with every other profile; the rest of it
/// belongs to [`Make`].
const SHARED: [&str; 6] = ["id", "name", "vendor", "description", "extends", "maturity"];

pub(crate) fn shared(file: &Yaml) -> Yaml {
    let mut shared = Mapping::new();
    for key in SHARED {
        if let Some(value) = file.get(key) {
            shared.insert(key.into(), value.clone());
        }
    }
    Yaml::Mapping(shared)
}

/// Reads and checks a whole file, its parents already under it.
pub(crate) fn load(file: &Yaml, origin: Origin) -> Result<Arc<Make>, Vec<String>> {
    let problems = read::Problems::default();
    let make = spec::make(file, &problems);
    if let Some(make) = &make {
        check::check(make, origin, &problems);
    }
    let problems = problems.into_list();
    match make {
        Some(make) if problems.is_empty() => Ok(Arc::new(make)),
        _ => Err(problems),
    }
}

impl Make {
    /// Whether a field of this name holds a secret of the device.
    pub fn is_secret(&self, name: &str) -> bool {
        self.api
            .secrets
            .iter()
            .any(|pattern| pattern.is_match(name))
    }

    /// An answer without what is on the list of secrets. Everything that is
    /// kept, shown or recorded goes through here.
    pub fn without_secrets(&self, tree: &tree::Node) -> tree::Node {
        tree.without(&|name| self.is_secret(name))
    }

    /// Every line this file can send, with what it does to a device, for the
    /// person who decides whether a file that is not ours may be used.
    /// Operations of the standard stand in it by their name.
    pub fn lines(&self) -> Vec<(Class, String)> {
        let mut lines: Vec<(Class, String)> = self
            .api
            .requests
            .values()
            .map(|request| {
                (
                    request.class,
                    format!("{} {}", request.verb.as_str(), request.line),
                )
            })
            .collect();
        for name in self.standards() {
            if let Some(operation) = standard::operation(&name) {
                lines.push((operation.class, format!("ONVIF {name}")));
            }
        }
        lines.sort_by_key(|(class, _)| std::cmp::Reverse(*class));
        lines.dedup();
        lines
    }

    /// The operations of the standard this file names, each once.
    pub fn standards(&self) -> Vec<String> {
        use spec::{Asks, By, EventsBy, Recordings, StreamBy, UseBy};
        let mut names: Vec<String> = Vec::new();
        let reads = self
            .reads
            .values()
            .flatten()
            .chain(self.channels.iter().flat_map(|channels| &channels.steps));
        for read in reads {
            if let Asks::Standard(name) = &read.asks {
                names.push(name.clone());
            }
        }
        let ways = self.settings.values().map(Vec::as_slice).chain(
            self.operations
                .values()
                .map(|operation| operation.ways.as_slice()),
        );
        for step in ways.flat_map(check::steps) {
            if let By::Standard(name) = &step.by {
                names.extend(
                    standard::operation(name)
                        .and_then(|operation| operation.reads_back)
                        .map(str::to_string),
                );
                names.push(name.clone());
            }
        }
        for stream in self.streams.values().flatten() {
            if let StreamBy::Standard(name) = &stream.by {
                names.push(name.clone());
            }
        }
        for way in self.uses.values().flatten() {
            if let UseBy::Standard(name) = &way.by {
                names.push(name.clone());
            }
        }
        for way in &self.recordings {
            if let Recordings::Standard { op, .. } = way {
                names.push(op.clone());
            }
        }
        if self
            .events
            .iter()
            .any(|way| matches!(way, EventsBy::PullPoint { .. }))
        {
            names.push("PullPoint".into());
        }
        names.sort_unstable();
        names.dedup();
        names
    }
}
