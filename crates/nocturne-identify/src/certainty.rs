//! From claims to words of certainty: steps four and five, and the table.
//!
//! | Word | When |
//! |---|---|
//! | confirmed | one A, or B from two families |
//! | sure | one B; or C from two families; or, for brand and builder, C and D that name the same maker |
//! | likely | one C |
//! | possible | D alone, for brand and builder; E from two families, for the kind |
//! | unknown | anything less |
//!
//! Of each family its strongest claim counts, once. What does not fit lowers
//! an answer by one word when it is C or better, never below *possible*; D and
//! E are only listed. An answer is lowered before the answers are compared:
//! two that speak against each other both lose by it, and one that nothing
//! speaks against stands before them.
//!
//! Model, serial number and firmware are told and never worked out, so only A
//! and B count there. A person's word wins its question whatever else is said.

use std::cmp::Reverse;
use std::collections::BTreeSet;

use crate::claims::{Claim, Claims, How, claims};
use crate::identity::{
    By, Family, Identity, NotAsked, PlaceTold, Question, Reason, Said, Strength, Word,
};
use crate::kind::Kind;
use crate::observation::{Observation, State};
use crate::packs::Packs;
use crate::spelling::{Fit, Text, plain};
use crate::{next, say};

/// What was seen this long ago or later counts before what was seen earlier:
/// of two claims of one strength the fresh one wins. A box can be exchanged,
/// and nobody tells the network.
pub const FRESH_MS: i64 = 7 * 24 * 60 * 60 * 1000;

pub(crate) fn identify(packs: &Packs, seen: &[Observation], now: i64) -> Identity {
    let all = claims(packs, seen);
    let conclude = |question| Conclusion::new(question, &all, now).said(packs, &all);
    let kind = conclude(Question::Kind);
    let serial = conclude(Question::Serial);
    let (brand, builder) = (conclude(Question::Brand), conclude(Question::Builder));
    let mut identity = Identity {
        model: conclude(Question::Model),
        firmware: conclude(Question::Firmware),
        label: label(packs, &all, [&brand, &builder], &serial, now),
        brand,
        builder,
        place_told: place_told(&all),
        careful: careful(&kind, &all),
        not_asked: not_asked(&all),
        next: None,
        pack: packs.version().to_owned(),
        kind,
        serial,
    };
    identity.next = next::step(packs, &identity, &all);
    identity
}

/// An answer in the form it is compared in.
enum Key {
    /// A kind, or a maker: the same or another.
    Word(String),
    /// A model, a serial number, a version: a part may stand for the whole.
    Text(Text),
}

impl Key {
    fn new(question: Question, answer: &str) -> Key {
        match question {
            Question::Model | Question::Serial | Question::Firmware => {
                Key::Text(Text::new(question, answer))
            }
            _ => Key::Word(plain(answer)),
        }
    }

    /// What this answer says about another.
    fn about(&self, other: &Key) -> Fit {
        match (self, other) {
            (Key::Text(text), Key::Text(other)) => text.about(other),
            (Key::Word(word), Key::Word(other)) if word == other => Fit::For,
            _ => Fit::Against,
        }
    }
}

/// A claim beside the others of its question.
struct Voice<'c, 'a> {
    claim: &'c Claim<'a>,
    keys: Vec<Key>,
    /// Something fresher of at least its strength says otherwise.
    outweighed: bool,
}

impl Voice<'_, '_> {
    /// What it says about one answer. A claim of several answers speaks for
    /// each of them.
    fn about(&self, answer: &Key) -> Fit {
        let mut fit = Fit::Against;
        for key in &self.keys {
            match key.about(answer) {
                Fit::For => return Fit::For,
                Fit::More => fit = Fit::More,
                Fit::Against => {}
            }
        }
        fit
    }

    fn fits(&self, other: &Voice<'_, '_>) -> bool {
        self.keys.iter().any(|key| other.about(key) != Fit::Against)
    }

    /// Whether it can speak against an answer.
    fn excludes(&self) -> bool {
        self.claim.strength.excludes() && !self.outweighed
    }
}

/// One possible answer, and what speaks for it.
struct Candidate<'v> {
    answer: &'v str,
    key: &'v Key,
    word: Word,
    strongest: Strength,
    families: usize,
}

/// Everything said about one question, and what follows from it.
struct Conclusion<'c, 'a> {
    question: Question,
    voices: Vec<Voice<'c, 'a>>,
}

impl<'c, 'a> Conclusion<'c, 'a> {
    fn new(question: Question, all: &'c Claims<'a>, now: i64) -> Self {
        let mut voices: Vec<Voice<'c, 'a>> = all
            .claims
            .iter()
            .filter(|claim| claim.question == question)
            .map(|claim| Voice {
                claim,
                keys: claim
                    .answers
                    .iter()
                    .map(|answer| Key::new(question, answer))
                    .collect(),
                outweighed: false,
            })
            .collect();
        voices.sort_by(|a, b| in_order(a.claim, b.claim));
        let outweighed: Vec<bool> = voices
            .iter()
            .map(|voice| {
                let old = !voice.claim.by_person() && !is_fresh(voice.claim, now);
                old && voices.iter().any(|other| {
                    is_fresh(other.claim, now)
                        && age_strength(question, other.claim)
                            <= age_strength(question, voice.claim)
                        && !voice.fits(other)
                        && !other.fits(voice)
                })
            })
            .collect();
        for (voice, outweighed) in voices.iter_mut().zip(outweighed) {
            voice.outweighed = outweighed;
        }
        Conclusion { question, voices }
    }

    /// The word one answer gets: the table, and one less when something
    /// speaks against it.
    fn weigh<'v>(&self, answer: &'v str, key: &'v Key) -> Candidate<'v> {
        // The strongest of each family. The voices are sorted by strength, so
        // the first of a family is its strongest.
        let mut best: Vec<(Family, Strength)> = Vec::new();
        let mut excluded = false;
        for voice in &self.voices {
            match voice.about(key) {
                Fit::For if !voice.outweighed => {
                    let claim = voice.claim;
                    if !best.iter().any(|(family, _)| *family == claim.family) {
                        best.push((claim.family, claim.strength));
                    }
                }
                Fit::Against => excluded |= voice.excludes(),
                Fit::For | Fit::More => {}
            }
        }
        let word = word(self.question, &best);
        Candidate {
            answer,
            key,
            word: if excluded { lower(word) } else { word },
            strongest: best.first().map_or(Strength::E, |(_, strength)| *strength),
            families: best.len(),
        }
    }

    /// The answers that remain when all are compared, and the word they get.
    fn best(&self) -> (Vec<Candidate<'_>>, Word) {
        let mut candidates: Vec<Candidate<'_>> = Vec::new();
        for voice in self.voices.iter().filter(|voice| !voice.outweighed) {
            for (answer, key) in voice.claim.answers.iter().zip(&voice.keys) {
                // The same in other letters: the first stands for both, and
                // that is the one of the strongest claim.
                let known = candidates.iter().any(|known| {
                    known.key.about(key) == Fit::For && key.about(known.key) == Fit::For
                });
                if !known {
                    candidates.push(self.weigh(answer, key));
                }
            }
        }
        let rank = |candidate: &Candidate<'_>| {
            (
                candidate.word,
                Reverse(candidate.strongest),
                candidate.families,
            )
        };
        let Some(first) = candidates.iter().map(rank).max() else {
            return (Vec::new(), Word::Unknown);
        };
        if first.0 == Word::Unknown {
            return (Vec::new(), Word::Unknown);
        }
        candidates.retain(|candidate| rank(candidate) == first);
        // A name and a longer form of it are one answer and no choice: of
        // `IPC-HFW2431S` and `DH-IPC-HFW2431S-S-S2` the longer stays.
        let is_part: Vec<bool> = candidates
            .iter()
            .map(|one| {
                candidates
                    .iter()
                    .any(|whole| whole.key.about(one.key) == Fit::More)
            })
            .collect();
        let mut is_part = is_part.into_iter();
        candidates.retain(|_| is_part.next() == Some(false));
        // "A camera or a recorder" may be sure when every sign says just that.
        // Where a sign speaks for one of them and against another, nothing is
        // more than possible, and somebody should have a look.
        let split = self
            .voices
            .iter()
            .filter(|voice| voice.excludes())
            .any(|voice| {
                let about = |fit| {
                    candidates
                        .iter()
                        .any(|candidate| voice.about(candidate.key) == fit)
                };
                about(Fit::For) && about(Fit::Against)
            });
        let word = if split {
            first.0.min(Word::Possible)
        } else {
            first.0
        };
        (candidates, word)
    }

    /// The newest word a person typed for this question.
    fn person(&self) -> Option<&Voice<'c, 'a>> {
        self.voices
            .iter()
            .filter(|voice| voice.claim.by_person())
            .max_by(|a, b| {
                (a.claim.seen.at, &a.claim.seen.via, &a.claim.answers).cmp(&(
                    b.claim.seen.at,
                    &b.claim.seen.via,
                    &b.claim.answers,
                ))
            })
    }

    fn said(&self, packs: &Packs, all: &Claims<'_>) -> Said {
        let mut by = None;
        let (answers, word) = if let Some(person) = self.person() {
            let seen = person.claim.seen;
            by = Some(By {
                who: seen.via.clone(),
                at: seen.at,
            });
            let key = &person.keys[0];
            let excluded = self.voices.iter().any(|voice| {
                voice.excludes() && !voice.claim.by_person() && voice.about(key) == Fit::Against
            });
            let word = if excluded {
                lower(Word::Confirmed)
            } else {
                Word::Confirmed
            };
            (vec![(person.claim.answers[0].as_ref(), key)], word)
        } else {
            let (candidates, word) = self.best();
            let answers = candidates
                .iter()
                .map(|candidate| (candidate.answer, candidate.key));
            (answers.collect::<Vec<_>>(), word)
        };
        if answers.is_empty() {
            return Said {
                why: self.nothing_known(packs, all),
                ..Said::default()
            };
        }
        let mut said = Said {
            word,
            by,
            ..Said::default()
        };
        for voice in &self.voices {
            let fits = answers
                .iter()
                .any(|(_, key)| voice.about(key) != Fit::Against);
            let reason = say::reason(packs, voice.claim, voice.outweighed);
            let list = if fits {
                &mut said.why
            } else {
                &mut said.against
            };
            add(list, reason);
        }
        let mut names: Vec<String> = answers
            .iter()
            .map(|(answer, _)| (*answer).to_owned())
            .collect();
        if names.len() == 1 {
            said.value = names.pop();
        } else {
            names.sort();
            said.or = Some(names);
        }
        said
    }

    /// Under an answer nobody has: the signs that are too weak, what was said
    /// and says nothing, and what was asked and did not say.
    fn nothing_known(&self, packs: &Packs, all: &Claims<'_>) -> Vec<Reason> {
        let mut why: Vec<Reason> = Vec::new();
        for voice in &self.voices {
            add(&mut why, say::reason(packs, voice.claim, voice.outweighed));
        }
        for (question, seen) in &all.idle {
            if *question == self.question {
                why.push(say::idle(packs, seen));
            }
        }
        for seen in &all.silent {
            // Who was not asked stands in a list of its own.
            if seen.state != State::NotAsked && packs.could_answer(&seen.field, self.question) {
                why.push(say::silence(packs, seen));
            }
        }
        why
    }
}

/// Two rules often know the same trace, one of ours and one of the imported
/// collection. A person reads its sentence once, from the stronger.
fn add(list: &mut Vec<Reason>, reason: Reason) {
    let same = |known: &Reason| {
        (&known.says, &known.field, &known.via, known.at)
            == (&reason.says, &reason.field, &reason.via, reason.at)
    };
    if !list.iter().any(same) {
        list.push(reason);
    }
}

/// The table.
fn word(question: Question, best: &[(Family, Strength)]) -> Word {
    let count = |wanted| {
        best.iter()
            .filter(|(_, strength)| *strength == wanted)
            .count()
    };
    let (a, b) = (count(Strength::A), count(Strength::B));
    if a >= 1 || b >= 2 {
        return Word::Confirmed;
    }
    if b == 1 {
        return Word::Sure;
    }
    if question.is_only_told() {
        return Word::Unknown;
    }
    let (c, d, e) = (count(Strength::C), count(Strength::D), count(Strength::E));
    if c >= 2 || (question.is_maker() && c >= 1 && d >= 1) {
        Word::Sure
    } else if c == 1 {
        Word::Likely
    } else if (question.is_maker() && d >= 1) || (question == Question::Kind && e >= 2) {
        Word::Possible
    } else {
        Word::Unknown
    }
}

/// One word less, but what there are signs of stays possible.
fn lower(word: Word) -> Word {
    match word {
        Word::Confirmed => Word::Sure,
        Word::Sure => Word::Likely,
        Word::Likely | Word::Possible => Word::Possible,
        Word::Unknown => Word::Unknown,
    }
}

fn is_fresh(claim: &Claim<'_>, now: i64) -> bool {
    now.saturating_sub(claim.seen.at) <= FRESH_MS
}

/// How strong a claim is where age decides. A device gets new firmware without
/// becoming another device, so there what it says openly this week counts as
/// much as what it said months ago to somebody signed in.
fn age_strength(question: Question, claim: &Claim<'_>) -> Strength {
    match (question, claim.strength) {
        (Question::Firmware, Strength::A) => Strength::B,
        (_, strength) => strength,
    }
}

/// The strongest first, and from there an order that is the same however the
/// observations came in.
fn in_order(a: &Claim<'_>, b: &Claim<'_>) -> std::cmp::Ordering {
    let key = |claim: &Claim<'_>| (claim.strength, claim.family, Reverse(claim.seen.at));
    key(a)
        .cmp(&key(b))
        .then_with(|| a.seen.field.cmp(&b.seen.field))
        .then_with(|| a.seen.via.cmp(&b.seen.via))
        .then_with(|| {
            a.rule()
                .map(|rule| &rule.id)
                .cmp(&b.rule().map(|rule| &rule.id))
        })
        .then_with(|| a.answers.cmp(&b.answers))
        .then_with(|| a.shown.cmp(&b.shown))
}

/// The name it gives itself. The one a person typed stands before all.
fn label(
    packs: &Packs,
    all: &Claims<'_>,
    makers: [&Said; 2],
    serial: &Said,
    now: i64,
) -> Option<String> {
    // Many call themselves as their maker is called until somebody names them.
    // Another maker's name is one somebody gave: a computer called "zebra". And
    // what a rule makes a name of was chosen by who wrote the rule.
    let is_makers = |claim: &Claim<'_>| {
        matches!(claim.how, How::Says)
            && packs
                .maker_of(&claim.answers[0])
                .is_some_and(|maker| makers.iter().any(|said| said.values().contains(&maker.id)))
    };
    let letters = |text: &str| -> String {
        text.chars()
            .filter(|letter| letter.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    let serials: Vec<String> = serial
        .values()
        .iter()
        .map(|serial| letters(serial))
        .collect();
    let labels: Vec<&Claim<'_>> = all
        .claims
        .iter()
        .filter(|claim| claim.question == Question::Label)
        // From the works many carry their serial number as a name: nobody
        // named them.
        .filter(|claim| {
            claim.by_person()
                || !(serials.contains(&letters(&claim.answers[0])) || is_makers(claim))
        })
        .collect();
    labels
        .iter()
        .min_by(|a, b| {
            let rank = |claim: &Claim<'_>| {
                let others = labels
                    .iter()
                    .filter(|other| other.answers == claim.answers)
                    .count();
                // A person's word ages like any other where facts are weighed.
                // A name is none: it was given, and it holds until the person
                // gives another.
                let given = claim.by_person().then_some(Reverse(claim.seen.at));
                (
                    given.is_none(),
                    given,
                    claim.strength,
                    !is_fresh(claim, now),
                    Reverse(others),
                )
            };
            rank(a).cmp(&rank(b)).then_with(|| in_order(a, b))
        })
        .map(|claim| claim.answers[0].clone().into_owned())
}

/// Where it says it stands: the strongest and newest word of it.
fn place_told(all: &Claims<'_>) -> Option<PlaceTold> {
    all.claims
        .iter()
        .filter(|claim| claim.question == Question::PlaceTold)
        .min_by(|a, b| {
            let key = |claim: &Claim<'_>| (claim.strength, Reverse(claim.seen.at));
            key(a).cmp(&key(b)).then_with(|| in_order(a, b))
        })
        .map(|claim| PlaceTold {
            text: claim.answers[0].clone().into_owned(),
            at: claim.seen.at,
            via: claim.seen.via.clone(),
        })
}

/// Whether it has to be left alone. One sign is enough, whatever it is worth:
/// a question too many can stop a machine, and one too few costs nothing. A
/// person who says what it is settles it.
fn careful(kind: &Said, all: &Claims<'_>) -> bool {
    let is_careful = |kind: &str| Kind::from_id(kind).is_some_and(Kind::careful);
    if kind.by.is_some() {
        return kind.values().iter().any(|kind| is_careful(kind));
    }
    all.careful
        || all
            .claims
            .iter()
            .filter(|claim| claim.question == Question::Kind)
            .any(|claim| claim.answers.iter().any(|kind| is_careful(kind)))
}

fn not_asked(all: &Claims<'_>) -> Vec<NotAsked> {
    let list: BTreeSet<(&str, &str)> = all
        .silent
        .iter()
        .filter(|seen| seen.state == State::NotAsked)
        .map(|seen| {
            (
                seen.source(),
                seen.note.as_deref().unwrap_or("nobody has asked yet"),
            )
        })
        .collect();
    list.into_iter()
        .map(|(source, why)| NotAsked {
            source: source.to_owned(),
            why: why.to_owned(),
        })
        .collect()
}
