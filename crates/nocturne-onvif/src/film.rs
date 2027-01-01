//! Looking back: which recordings a camera's card or a recorder holds, where
//! in them there is film and where there is not, and the address that plays one.
//!
//! The standard answers such questions in pieces: a search is begun, asked for
//! what it has found so far until it says that it is done, and ended.

use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::address::Address;
use crate::answer::Answer;
use crate::ask::Args;
use crate::clock::{read_moment, truth};
use crate::events::{Event, Names, event};
use crate::failure::{Failure, Word};
use crate::fault::Fault;
use crate::media::{address, own};
use crate::op::{Op, Purpose};
use crate::session::Device;
use crate::xml::Element;

/// How long a search may stand still between two of our questions. The
/// standard promises ten seconds and no more.
const KEPT: Duration = Duration::from_secs(10);
/// How long the device may look before it answers with what it has. Well below
/// [`KEPT`], or the search would end while we wait for it.
const LOOKS: Duration = Duration::from_secs(5);
/// How many results are taken at once.
const AT_ONCE: u32 = 100;
/// How many are taken at all. A day of a busy camera has a few thousand
/// stretches; what stands behind this is asked for by a shorter time.
const MOST: usize = 20_000;
/// How often in a row a search may come back with nothing and say that it goes
/// on. Each time it may have looked for five seconds.
const PATIENCE: u32 = 12;
/// How long a search goes on in all. A device that gives one result at a time
/// would be asked 20,000 times otherwise, with somebody waiting for the answer.
const LONGEST: Duration = Duration::from_secs(120);

/// Where the gaps in a recording are kept, among its events.
const TRACKS: &str = "tns1:RecordingHistory/Track/State";
/// What may have moved in the picture, by whichever topic the camera uses.
const PICTURE: &str = "tns1:VideoSource//.|tns1:RuleEngine//.";

/// From when to when there is anything at all.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Holdings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recordings: Option<u32>,
}

pub(crate) fn holdings(answer: &Element) -> Holdings {
    let told = answer.child("Summary").unwrap_or(answer);
    Holdings {
        from: told.said("DataFrom").and_then(read_moment),
        to: told.said("DataUntil").and_then(read_moment),
        recordings: told
            .said("NumberRecordings")
            .and_then(|number| number.parse().ok()),
    }
}

/// One recording: on a recorder mostly one camera, on a card all there is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Recording {
    /// The device's own mark, which [`Device::replay_address`] takes.
    pub token: String,
    /// What the device calls the camera it is from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    /// Its first and its last picture, by the device's clock. What lies between
    /// them may have gaps: [`Device::film_of`] tells them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<DateTime<Utc>>,
    /// It is being written to right now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running: Option<bool>,
    pub tracks: Vec<Track>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub token: String,
    /// `video`, `audio`, `metadata`.
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<DateTime<Utc>>,
}

fn recording(entry: &Element) -> Option<Recording> {
    let text = |path: &str| entry.said(path).map(str::to_owned);
    Some(Recording {
        token: text("RecordingToken")?,
        name: text("Source/Name"),
        place: text("Source/Location"),
        from: entry.said("EarliestRecording").and_then(read_moment),
        to: entry.said("LatestRecording").and_then(read_moment),
        running: match entry.said("RecordingStatus") {
            Some("Recording") => Some(true),
            Some("Stopped" | "Initiated" | "Removing" | "Removed") => Some(false),
            _ => None,
        },
        tracks: entry
            .each("Track")
            .filter_map(|track| {
                Some(Track {
                    token: track.said("TrackToken")?.to_owned(),
                    kind: track.said("TrackType")?.to_ascii_lowercase(),
                    from: track.said("DataFrom").and_then(read_moment),
                    to: track.said("DataTo").and_then(read_moment),
                })
            })
            .collect(),
    })
}

pub(crate) fn recordings(answer: &Element) -> Vec<Recording> {
    answer
        .child("ResultList")
        .unwrap_or(answer)
        .each("RecordingInformation")
        .filter_map(recording)
        .collect()
}

/// What a search found.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Search<T> {
    pub found: Vec<T>,
    /// `false` when there may be more: the device had not finished, or there
    /// was more than is taken at once.
    pub whole: bool,
}

/// How a search ended.
#[derive(Clone, Copy, PartialEq)]
enum End {
    /// The device said that this is all.
    Whole,
    /// It found nothing more for a minute and did not say that it is done.
    Still,
    /// In the middle: too many, too slow, or a line that broke. What comes
    /// after the last result nobody has looked at.
    Cut,
}

/// A piece of film without a gap.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stretch {
    pub from: DateTime<Utc>,
    pub to: DateTime<Utc>,
}

/// One change in a recording: from here on a track has film, or has none.
struct Turned {
    at: DateTime<Utc>,
    track: String,
    film: bool,
}

fn turned(result: &Element, _: &Answer) -> Option<Turned> {
    let message = result.child("Event")?;
    let told = event(message, &Names::standard()).pop()?;
    let film = truth(told.data.get("IsDataPresent")?)?;
    Some(Turned {
        at: result.said("Time").and_then(read_moment).or(told.at)?,
        track: result
            .said("TrackToken")
            .or_else(|| told.source.get("Track").map(String::as_str))
            .unwrap_or("")
            .to_owned(),
        film,
    })
}

/// Makes stretches of the changes between two moments, all tracks together:
/// where one of them has film, there is film.
///
/// A track whose first change is an end had film before it, for as long as we
/// look. One without an end goes on until `known` and no further: what is still
/// being filmed was not filmed yet for the rest of the day.
fn stretches(
    mut turns: Vec<Turned>,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    known: DateTime<Utc>,
) -> Vec<Stretch> {
    turns.sort_by_key(|turn| turn.at);
    let mut open: BTreeMap<String, Option<DateTime<Utc>>> = BTreeMap::new();
    let mut all: Vec<Stretch> = Vec::new();
    let mut add = |start: DateTime<Utc>, end: DateTime<Utc>| {
        let (start, end) = (start.max(from), end.min(to));
        if start < end {
            all.push(Stretch {
                from: start,
                to: end,
            });
        }
    };
    for turn in turns {
        let since = open
            .entry(turn.track)
            .or_insert((!turn.film).then_some(from));
        if turn.film {
            since.get_or_insert(turn.at);
        } else if let Some(start) = since.take() {
            add(start, turn.at);
        }
    }
    for start in open.into_values().flatten() {
        add(start, known);
    }
    all.sort_by_key(|stretch| stretch.from);
    let mut joined: Vec<Stretch> = Vec::new();
    for stretch in all {
        match joined.last_mut() {
            Some(last) if stretch.from <= last.to => last.to = last.to.max(stretch.to),
            _ => joined.push(stretch),
        }
    }
    joined
}

impl Device {
    /// From when to when the device has anything, and how many recordings.
    pub async fn holdings(&self) -> Result<Holdings, Failure> {
        let answer = self
            .answer(Op::GetRecordingSummary, Args::none(), Purpose::Read)
            .await?;
        Ok(holdings(&answer))
    }

    /// The recordings, with their first and last moment.
    pub async fn recordings(&self) -> Result<Search<Recording>, Failure> {
        let args = Args::none().lasting("kept_s", KEPT);
        self.search(
            Op::FindRecordings,
            args,
            Op::GetRecordingSearchResults,
            "RecordingInformation",
            |entry, _| recording(entry),
        )
        .await
        .map(|(found, _)| found)
    }

    /// Where between two moments a recording has pictures. `None` when this
    /// device does not tell: then only its first and its last moment are
    /// known, and that is no solid bar. What is being filmed right now ends at
    /// the time the device's own clock shows; where the search was cut off in
    /// the middle, film is told up to the last change it gave.
    pub async fn film_of(
        &self,
        recording: &Recording,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
    ) -> Result<Option<Search<Stretch>>, Failure> {
        let (found, end) = self.look(recording, from, to, TRACKS, turned).await?;
        let pictures: HashSet<&str> = recording
            .tracks
            .iter()
            .filter(|track| track.kind == "video")
            .map(|track| track.token.as_str())
            .collect();
        let is_picture = |track: &str| {
            // Without a word about which track it is, it is the only one.
            pictures.is_empty() || track.is_empty() || pictures.contains(track)
        };
        // Nobody looked behind the last one, so nothing is known from there on.
        let last = found.found.iter().map(|turn| turn.at).max();
        let known = last.filter(|_| end == End::Cut);
        let turns: Vec<Turned> = found
            .found
            .into_iter()
            .filter(|turn| is_picture(&turn.track))
            .collect();
        // One that has a state to tell tells it for the beginning as well. A
        // word about the sound alone is none about the picture.
        if turns.is_empty() {
            return Ok(None);
        }
        Ok(Some(Search {
            found: stretches(turns, from, to, known.unwrap_or_else(|| self.its_time())),
            whole: found.whole,
        }))
    }

    /// What was seen between two moments and is kept beside the film.
    pub async fn seen_in(
        &self,
        recording: &Recording,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        names: &Names,
    ) -> Result<Search<Event>, Failure> {
        let read = |result: &Element, answer: &Answer| {
            let mut found = event(result.child("Event")?, names);
            let standing = result.said("StartStateEvent").and_then(truth) == Some(true);
            for event in &mut found {
                event.standing |= standing;
                event.at = result.said("Time").and_then(read_moment).or(event.at);
            }
            let found = found.into_iter().map(|event| event.cleaned(answer));
            Some(found.collect::<Vec<Event>>())
        };
        let (found, _) = self.look(recording, from, to, PICTURE, read).await?;
        Ok(Search {
            found: found.found.into_iter().flatten().collect(),
            whole: found.whole,
        })
    }

    /// Where a recording is played from, by the RTSP of the standard with its
    /// own header for the time. Like a stream's it leads to this device and
    /// holds no login.
    pub async fn replay_address(&self, recording: &str) -> Result<Address, Failure> {
        let args = Args::none().with("recording", recording);
        let answer = self.answer(Op::GetReplayUri, args, Purpose::Read).await?;
        let address = address(&answer)
            .ok_or_else(|| Failure::Fault(Fault::broken("it names no address that can be read")))?;
        own(address, &self.call().reached())
    }

    async fn look<T>(
        &self,
        recording: &Recording,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        topics: &str,
        read: impl Fn(&Element, &Answer) -> Option<T>,
    ) -> Result<(Search<T>, End), Failure> {
        let args = Args::none()
            .moment("from", from)
            .moment("to", to)
            .with("recordings", vec![recording.token.as_str()])
            .with("topics", topics)
            .with("with_state", true)
            .lasting("kept_s", KEPT);
        self.search(
            Op::FindEvents,
            args,
            Op::GetEventSearchResults,
            "Result",
            read,
        )
        .await
    }

    /// Begins a search, takes what it finds and ends it, whatever happens in
    /// between: a device has room for a few.
    async fn search<T>(
        &self,
        find: Op,
        args: Args,
        results: Op,
        entry: &str,
        read: impl Fn(&Element, &Answer) -> Option<T>,
    ) -> Result<(Search<T>, End), Failure> {
        let begun = self.answer(find, args, Purpose::Read).await?;
        let Some(token) = begun.said("SearchToken") else {
            return Err(Failure::Fault(Fault::broken("it names no search to ask")));
        };
        let found = self.results(token, results, entry, read).await;
        if !matches!(&found, Err(Failure::NoAnswer(_))) {
            let args = Args::none().with("search", token);
            // One that has run to its end is gone already on many devices.
            let _ = self.answer(Op::EndSearch, args, Purpose::Read).await;
        }
        found
    }

    async fn results<T>(
        &self,
        token: &str,
        results: Op,
        entry: &str,
        read: impl Fn(&Element, &Answer) -> Option<T>,
    ) -> Result<(Search<T>, End), Failure> {
        let mut found = Vec::new();
        let mut end = End::Cut;
        let mut seen = 0;
        let mut nothing = 0;
        let begun = self.call().now().steady;
        let goes_on = || self.call().now().steady.saturating_sub(begun) < LONGEST;
        while seen < MOST && goes_on() {
            let args = Args::none()
                .with("search", token)
                .with("least", 1)
                .with("most", AT_ONCE)
                .lasting("wait_s", LOOKS);
            let answer: Answer = match self.answer(results, args, Purpose::Read).await {
                Ok(answer) => answer,
                // What was found before is as true as it was; only the end is
                // missing.
                Err(failure) if seen > 0 && failure.word() != Word::NotAsked => break,
                Err(failure) => return Err(failure),
            };
            let list = answer.child("ResultList").unwrap_or(&answer);
            let entries: Vec<&Element> = list.each(entry).collect();
            nothing = if entries.is_empty() { nothing + 1 } else { 0 };
            seen += entries.len();
            found.extend(entries.into_iter().filter_map(|entry| read(entry, &answer)));
            if list.said("SearchState") == Some("Completed") {
                end = End::Whole;
                break;
            }
            if nothing == PATIENCE {
                end = End::Still;
                break;
            }
        }
        let whole = end == End::Whole;
        Ok((Search { found, whole }, end))
    }
}
