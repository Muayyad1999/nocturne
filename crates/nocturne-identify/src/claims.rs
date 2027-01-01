//! What each observation claims: the first three steps.
//!
//! 1. A field may answer a question as it stands (`from` in `fields.yaml`), a
//!    registered name or number names a maker, and rules read what is left. A
//!    maker's name also says what it mostly makes; that is a habit (E) and
//!    never enough alone.
//! 2. Makers' names are put into one spelling. A maker that sells only what it
//!    builds names the builder with the brand.
//! 3. A model name gives the kind, by the way its maker names models: the
//!    makers any other sign claims, or, when there is none, all who say that
//!    nothing else is named so. Where only one maker names its models so, the
//!    name is a trace of the builder too.

use std::borrow::Cow;
use std::cmp::Ordering;

use crate::identity::{Family, Question, Strength};
use crate::kind::Kind;
use crate::observation::{Observation, SEEN_MAX, State};
use crate::packs::{Found, Maker, Packs};
use crate::rule::Rule;
use crate::spelling::{plain, tidy};

/// Fields of one answer carry one time. This much apart they are still taken
/// for one, so that a caller who asks the clock for each of them loses
/// nothing: no channel of a recorder gets another camera within a minute.
const ONE_ANSWER_MS: u64 = 60_000;

/// One observation's answer to one question: one of `answers`, and which of
/// them is left open.
#[derive(Clone, Debug)]
pub(crate) struct Claim<'a> {
    pub question: Question,
    pub answers: Vec<Cow<'a, str>>,
    pub strength: Strength,
    pub family: Family,
    pub seen: &'a Observation,
    /// The parts of the value that count.
    pub shown: Vec<String>,
    pub how: How<'a>,
    /// It comes from a device that keeps a list of others and does not say
    /// that it checked this entry.
    pub unchecked: bool,
}

/// How a claim follows from what was seen.
#[derive(Clone, Copy, Debug)]
pub(crate) enum How<'a> {
    /// It says so itself.
    Says,
    /// The name is a maker's, or begins with one.
    NamesMaker,
    /// The MAC block or the number belongs to it.
    Belongs,
    /// What this maker makes above all.
    Mostly(&'a Maker),
    /// The brand sells only what it builds itself.
    OwnBrand,
    /// The way models are named: by this maker, or by whoever names them so.
    ModelNames(Option<&'a Maker>),
    Rule(&'a Rule),
}

impl How<'_> {
    /// Whether these are a person's own words and not what follows from them.
    fn is_said(&self) -> bool {
        matches!(self, How::Says)
    }
}

impl Claim<'_> {
    /// A word a person typed for exactly this question.
    pub fn by_person(&self) -> bool {
        self.family == Family::Person && self.how.is_said()
    }

    pub fn rule(&self) -> Option<&Rule> {
        match self.how {
            How::Rule(rule) => Some(rule),
            _ => None,
        }
    }
}

/// Everything the observations of one thing amount to.
#[derive(Debug, Default)]
pub(crate) struct Claims<'a> {
    pub claims: Vec<Claim<'a>>,
    /// Observations with a value that count, in an order of their own.
    pub values: Vec<&'a Observation>,
    /// What was asked for and gave no value, or was not asked for.
    pub silent: Vec<&'a Observation>,
    /// Answers that say nothing: "General", "localhost".
    pub idle: Vec<(Question, &'a Observation)>,
    /// A rule says that this wants care.
    pub careful: bool,
}

pub(crate) fn claims<'a>(packs: &'a Packs, seen: &'a [Observation]) -> Claims<'a> {
    let mut all = Claims::default();
    sort_out(seen, &mut all);
    for seen in all.values.clone() {
        let begin = all.claims.len();
        plain_statement(packs, seen, &mut all);
        registers(packs, seen, &mut all);
        rules(packs, seen, &mut all);
        if let Some(weaker) = unchecked(packs, seen, &all.values) {
            for claim in &mut all.claims[begin..] {
                claim.strength = claim.strength.max(weaker);
                claim.unchecked = true;
            }
        }
    }
    own_brands(packs, &mut all);
    model_names(packs, &mut all);
    all
}

/// What a rule by itself claims from a value: for trying its examples.
/// Nothing when it does not match.
pub(crate) fn of_rule<'a>(
    packs: &'a Packs,
    rule: &Rule,
    seen: &'a Observation,
) -> Option<Vec<Claim<'a>>> {
    let mut all = Claims::default();
    let mut matched = false;
    for text in seen.texts() {
        for found in packs.matching(&seen.field, &text) {
            if found.rule.id == rule.id {
                matched = true;
                answers(packs, seen, &found, &mut all);
            }
        }
    }
    own_brands(packs, &mut all);
    matched.then_some(all.claims)
}

// ------------------------------------------------------- which of them count

/// Takes the newest of what one way said about one field, in an order that
/// does not depend on the one they came in.
fn sort_out<'a>(seen: &'a [Observation], all: &mut Claims<'a>) {
    // What a person said is counted by itself: a device that is seen a thousand
    // times must not make anybody say it again.
    let (by_person, others): (Vec<&Observation>, Vec<&Observation>) =
        seen.iter().partition(|seen| seen.source() == "person");
    let mut seen = Vec::new();
    for mut some in [by_person, others] {
        if some.len() > SEEN_MAX {
            some.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| in_order(a, b)));
            some.truncate(SEEN_MAX);
        }
        seen.append(&mut some);
    }
    seen.sort_by(|a, b| in_order(a, b));
    let same_way = |a: &&Observation, b: &&Observation| way(a) == way(b);
    for group in seen.chunk_by(same_way) {
        // The newest that says something about the value. That nobody
        // answered this time takes nothing back.
        let last = group.iter().find(|seen| {
            matches!(
                seen.state,
                State::Value | State::Empty | State::NotSupported
            )
        });
        let mut has_value = false;
        if let Some(last) = last {
            for seen in group {
                if seen.at == last.at && seen.state == State::Value {
                    has_value = true;
                    all.values.push(seen);
                }
            }
        }
        if !has_value {
            all.silent.extend(group.first());
        }
    }
}

fn way(seen: &Observation) -> (&str, &str, bool) {
    (&seen.field, &seen.via, seen.login.is_some())
}

/// By field and way, the newest first.
fn in_order(a: &Observation, b: &Observation) -> Ordering {
    way(a)
        .cmp(&way(b))
        .then(b.at.cmp(&a.at))
        .then((a.state as u8).cmp(&(b.state as u8)))
        .then((a.asked as u8).cmp(&(b.asked as u8)))
        .then_with(|| a.value.to_string().cmp(&b.value.to_string()))
        .then_with(|| a.note.cmp(&b.note))
        .then_with(|| a.login.cmp(&b.login))
}

// ------------------------------------------------ step one: fields and lists

fn plain_statement<'a>(packs: &'a Packs, seen: &'a Observation, all: &mut Claims<'a>) {
    let Some(source) = packs.parts().from.get(seen.source()) else {
        return;
    };
    let Some(question) = source.answers.get(&seen.field) else {
        return;
    };
    let strength = match (&seen.login, source.login) {
        (Some(_), Some(signed_in)) => signed_in,
        _ => match source.strength {
            Some(strength) => strength,
            None => return,
        },
    };
    let texts: Vec<String> = seen.texts().iter().map(|text| tidy(text)).collect();
    say(
        packs,
        *question,
        texts,
        strength,
        source.family,
        seen,
        How::Says,
        all,
    );
}

/// What an entry of another device's list is worth at most, as long as that
/// device does not say in the same answer that it is connected.
fn unchecked(packs: &Packs, seen: &Observation, values: &[&Observation]) -> Option<Strength> {
    let source = packs.parts().from.get(seen.source())?;
    let (field, weaker) = source.holds_while.as_ref()?;
    (!holds(seen, field, values)).then_some(*weaker)
}

/// Whether two observations of one way are parts of one answer.
pub(crate) fn is_one_answer(a: &Observation, b: &Observation) -> bool {
    a.at.abs_diff(b.at) <= ONE_ANSWER_MS
}

/// Whether another field of the same answer says `true`.
fn holds(seen: &Observation, field: &str, values: &[&Observation]) -> bool {
    values.iter().any(|other| {
        other.field == field
            && other.via == seen.via
            && is_one_answer(other, seen)
            && other.is_true()
    })
}

/// One plain answer, with everything that follows from its letters alone.
fn say<'a>(
    packs: &'a Packs,
    question: Question,
    texts: Vec<String>,
    strength: Strength,
    family: Family,
    seen: &'a Observation,
    how: How<'a>,
    all: &mut Claims<'a>,
) {
    let mut answers: Vec<Cow<'a, str>> = Vec::new();
    let mut shown = Vec::new();
    for text in texts {
        if text.is_empty() {
            continue;
        }
        // A camera called "Camera" was not named. One a person calls so was.
        let is_given = question == Question::Label && family == Family::Person;
        if !is_given && says_nothing(packs, question, &text) {
            all.idle.push((question, seen));
            continue;
        }
        let mut claim = |question, answer: Cow<'a, str>| {
            all.claims.push(Claim {
                question,
                answers: vec![answer],
                strength,
                family,
                seen,
                shown: vec![text.clone()],
                how: How::NamesMaker,
                unchecked: false,
            });
        };
        let answer: Cow<'a, str> = match question {
            Question::Kind => match Kind::from_id(&text) {
                // "Unknown" is no answer, not even a person's: it would stand
                // there as confirmed, and nobody would look any further.
                Some(Kind::Unknown) | None => continue,
                Some(kind) => Cow::Borrowed(kind.id()),
            },
            Question::Brand | Question::Builder => match packs.maker_of(&text) {
                Some(maker) => Cow::Borrowed(maker.id.as_str()),
                None => Cow::Owned(text.clone()),
            },
            // "HP LaserJet M507": the first words are the brand.
            Question::Model => match maker_in_front(packs, &text) {
                Some((maker, rest)) => {
                    claim(Question::Brand, Cow::Borrowed(maker.id.as_str()));
                    if rest.is_empty() {
                        continue;
                    }
                    Cow::Owned(rest.to_owned())
                }
                None => Cow::Owned(text.clone()),
            },
            // Only where the packs say so: somebody may well have called a
            // computer "zebra".
            Question::Label if names_brand(packs, seen) => match packs.maker_of(&text) {
                Some(maker) => {
                    claim(Question::Brand, Cow::Borrowed(maker.id.as_str()));
                    continue;
                }
                None => Cow::Owned(text.clone()),
            },
            _ => Cow::Owned(text.clone()),
        };
        if !answers.contains(&answer) {
            answers.push(answer);
        }
        if !shown.contains(&text) {
            shown.push(text);
        }
    }
    // A list that gives a brand or a model twice in different words names one
    // of them, and nothing tells which.
    if !answers.is_empty() {
        all.claims.push(Claim {
            question,
            answers,
            strength,
            family,
            seen,
            shown,
            how,
            unchecked: false,
        });
    }
}

/// Whether this field holds the maker's name until the thing is given one.
fn names_brand(packs: &Packs, seen: &Observation) -> bool {
    packs
        .parts()
        .from
        .get(seen.source())
        .is_some_and(|source| source.brand_in.contains(&seen.field))
}

pub(crate) fn says_nothing(packs: &Packs, question: Question, text: &str) -> bool {
    let question = if question == Question::Builder {
        Question::Brand
    } else {
        question
    };
    // "000000000000" is what a box says that was never given a number. Two of
    // them would be one thing.
    let mut letters = text.chars().filter(|letter| letter.is_alphanumeric());
    let first = letters.next();
    if question == Question::Serial && letters.all(|letter| Some(letter) == first) {
        return true;
    }
    packs
        .parts()
        .nothing
        .get(&question)
        .is_some_and(|nothing| nothing.contains(&plain(text)))
}

/// The maker a model name begins with, and what is left of it. When next to
/// nothing is left the words belong together: "Apple TV" is a model.
fn maker_in_front<'a, 't>(packs: &'a Packs, text: &'t str) -> Option<(&'a Maker, &'t str)> {
    /// The longest name of a maker in front of a model has this many words.
    const WORDS: usize = 4;
    let ends: Vec<usize> = text
        .match_indices(' ')
        .map(|(at, _)| at)
        .take(WORDS)
        .collect();
    let whole = packs.maker_of(text);
    if let Some(maker) = whole {
        return Some((maker, ""));
    }
    ends.iter().rev().find_map(|end| {
        let maker = packs.maker_of(&text[..*end])?;
        let rest = text[*end..].trim();
        let letters = rest
            .chars()
            .filter(|letter| letter.is_alphanumeric())
            .count();
        Some((maker, if letters < 3 { text } else { rest }))
    })
}

fn registers<'a>(packs: &'a Packs, seen: &'a Observation, all: &mut Claims<'a>) {
    let index = packs.index();
    let (family, maker_of): (Family, &dyn Fn(&str) -> Option<usize>) = match seen.field.as_str() {
        "mac.registry" => {
            // A private address was made up by the thing itself; whoever its
            // first letters are registered to has nothing to do with it.
            let private = all.values.iter().any(|other| {
                other.field == "mac.local" && other.via == seen.via && other.is_true()
            });
            if private {
                return;
            }
            (Family::Mac, &|owner| index.registered(owner))
        }
        "snmp.sys_object_id" => (Family::Snmp, &|object| index.numbered(object)),
        "snmp.engine_number" => (Family::Snmp, &|number| {
            index.enterprise(number.trim().parse().ok()?)
        }),
        _ => return,
    };
    for text in seen.texts() {
        let Some(at) = maker_of(&text) else {
            continue;
        };
        let maker = packs.parts().makers[at].as_ref();
        if maker.module {
            continue;
        }
        let shown = vec![tidy(&text)];
        for question in [Question::Brand, Question::Builder] {
            all.claims.push(Claim {
                question,
                answers: vec![Cow::Borrowed(maker.id.as_str())],
                strength: Strength::D,
                family,
                seen,
                shown: shown.clone(),
                how: How::Belongs,
                unchecked: false,
            });
        }
        if !maker.mostly.is_empty() && family == Family::Mac {
            all.claims.push(Claim {
                question: Question::Kind,
                answers: maker
                    .mostly
                    .iter()
                    .map(|kind| Cow::Borrowed(kind.id()))
                    .collect(),
                strength: Strength::E,
                family,
                seen,
                shown,
                how: How::Mostly(maker),
                unchecked: false,
            });
        }
    }
}

// ----------------------------------------------------------------- the rules

fn rules<'a>(packs: &'a Packs, seen: &'a Observation, all: &mut Claims<'a>) {
    let begin = all.claims.len();
    let mut imported = Claims::default();
    for text in seen.texts() {
        for found in packs.matching(&seen.field, &text) {
            if taken_back(found.rule, &all.values) {
                continue;
            }
            all.careful |= found.rule.careful;
            let into = if found.rule.first_only {
                &mut imported
            } else {
                &mut *all
            };
            answers(packs, seen, &found, into);
        }
    }
    // What was written by hand for this very text knows better than a
    // collection of thousands.
    let mut kept = imported.claims;
    kept.retain(|claim| {
        !all.claims[begin..].iter().any(|by_hand| {
            by_hand.question == claim.question
                && !by_hand
                    .answers
                    .iter()
                    .any(|answer| claim.answers.contains(answer))
        })
    });
    all.claims.extend(kept);
}

/// Whether something else seen takes the ground from under a rule.
fn taken_back(rule: &Rule, values: &[&Observation]) -> bool {
    rule.unless.iter().any(|(field, wanted)| {
        values.iter().any(|other| {
            other.field == *field
                && other
                    .texts()
                    .iter()
                    .any(|text| wanted.iter().any(|w| w == text))
        })
    })
}

fn answers<'a>(packs: &'a Packs, seen: &'a Observation, found: &Found<'a>, all: &mut Claims<'a>) {
    let rule = found.rule;
    let family = match packs.parts().from.get(seen.source()) {
        Some(source) => source.family,
        // A field of a question the packs do not have any more.
        None => return,
    };
    for give in &rule.gives {
        let texts: Vec<String> = give
            .fill(&found.hit)
            .iter()
            .map(|text| tidy(text))
            .collect();
        let begin = all.claims.len();
        let shown = tidy(&found.hit.shown);
        if give.question == Question::Kind || texts.len() > 1 {
            let answers: Vec<Cow<'a, str>> = texts
                .iter()
                .filter(|text| !text.is_empty())
                .map(|text| canonical(packs, give.question, text))
                .collect();
            if !answers.is_empty() {
                all.claims.push(Claim {
                    question: give.question,
                    answers,
                    strength: rule.strength,
                    family,
                    seen,
                    shown: Vec::new(),
                    how: How::Rule(rule),
                    unchecked: false,
                });
            }
        } else {
            say(
                packs,
                give.question,
                texts,
                rule.strength,
                family,
                seen,
                How::Rule(rule),
                all,
            );
        }
        for claim in &mut all.claims[begin..] {
            claim.how = How::Rule(rule);
            claim.shown = vec![shown.clone()];
        }
        merge(&mut all.claims, begin);
    }
}

fn canonical<'a>(packs: &'a Packs, question: Question, text: &str) -> Cow<'a, str> {
    match question {
        Question::Kind => Kind::from_id(text).map(|kind| Cow::Borrowed(kind.id())),
        _ if question.is_maker() => packs
            .maker_of(text)
            .map(|maker| Cow::Borrowed(maker.id.as_str())),
        _ => None,
    }
    .unwrap_or_else(|| Cow::Owned(text.to_owned()))
}

/// Ports 515, 631 and 9100 are one sign of a printer and not three.
fn merge(claims: &mut Vec<Claim<'_>>, begin: usize) {
    let fresh = claims.split_off(begin);
    for claim in fresh {
        let twin = claims.iter_mut().rev().find(|known| {
            std::ptr::eq(known.seen, claim.seen)
                && known.question == claim.question
                && known.answers == claim.answers
                && known.rule().map(|rule| &rule.id) == claim.rule().map(|rule| &rule.id)
                && known.rule().is_some()
        });
        match twin {
            Some(known) => {
                for shown in claim.shown {
                    if !known.shown.contains(&shown) {
                        known.shown.push(shown);
                    }
                }
            }
            None => claims.push(claim),
        }
    }
}

// ------------------------------------------------------ step two: own brands

fn own_brands<'a>(packs: &'a Packs, all: &mut Claims<'a>) {
    let builders: Vec<Claim<'a>> = all
        .claims
        .iter()
        .filter(|claim| claim.question == Question::Brand && claim.strength <= Strength::B)
        .filter_map(|claim| {
            let [answer] = claim.answers.as_slice() else {
                return None;
            };
            let maker = packs.maker(answer)?;
            maker.own.then(|| Claim {
                question: Question::Builder,
                how: How::OwnBrand,
                ..claim.clone()
            })
        })
        .collect();
    all.claims.extend(builders);
}

// ----------------------------------------------------- step three: the model

fn model_names<'a>(packs: &'a Packs, all: &mut Claims<'a>) {
    let models: Vec<Claim<'a>> = all
        .claims
        .iter()
        .filter(|claim| claim.question == Question::Model)
        .cloned()
        .collect();
    let named_by = |model: &Claim<'a>, maker: &'a Maker, question, strength, answers| Claim {
        question,
        answers,
        strength,
        how: How::ModelNames(Some(maker)),
        ..model.clone()
    };
    for model in &models {
        for maker in packs.makers() {
            let only = maker.models.iter().filter(|names| names.only);
            if matches(only, &model.answers).is_some() {
                let strength = model.strength.max(Strength::C);
                let answers = vec![Cow::Borrowed(maker.id.as_str())];
                all.claims
                    .push(named_by(model, maker, Question::Builder, strength, answers));
            }
        }
    }

    let mut known: Vec<&'a Maker> = Vec::new();
    for claim in all.claims.iter().filter(|claim| claim.question.is_maker()) {
        for maker in claim
            .answers
            .iter()
            .filter_map(|answer| packs.maker(answer))
        {
            if !maker.module && !known.iter().any(|other| other.id == maker.id) {
                known.push(maker);
            }
        }
    }
    let with_kind = |maker: &'a Maker| maker.models.iter().filter(|names| !names.kind.is_empty());
    for model in &models {
        let mut read = false;
        for maker in &known {
            if let Some(names) = matches(with_kind(maker), &model.answers) {
                let kinds = names
                    .kind
                    .iter()
                    .map(|kind| Cow::Borrowed(kind.id()))
                    .collect();
                all.claims.push(named_by(
                    model,
                    maker,
                    Question::Kind,
                    model.strength,
                    kinds,
                ));
                read = true;
            }
        }
        if read {
            continue;
        }
        // Whose model it is, nobody knows, or the label sells what others
        // build and keeps their model names, or something names the wrong
        // maker. Then it is a trace at most, and
        // only what all agree on who name models so; and under a label, only
        // what that label sells anyway: "SD-10" is a projector of Epson's.
        let mut agreed: Option<Vec<Kind>> = None;
        for maker in packs.makers() {
            let anywhere = with_kind(maker).filter(|names| names.anywhere);
            if let Some(names) = matches(anywhere, &model.answers) {
                agreed = Some(match agreed {
                    None => names.kind.clone(),
                    Some(kinds) => kinds
                        .into_iter()
                        .filter(|kind| names.kind.contains(kind))
                        .collect(),
                });
            }
        }
        let mut kinds = agreed.unwrap_or_default();
        if !known.is_empty() {
            kinds.retain(|kind| known.iter().any(|maker| maker.mostly.contains(kind)));
        }
        if !kinds.is_empty() {
            all.claims.push(Claim {
                question: Question::Kind,
                answers: kinds.iter().map(|kind| Cow::Borrowed(kind.id())).collect(),
                strength: model.strength.max(Strength::C),
                how: How::ModelNames(None),
                ..model.clone()
            });
        }
    }
}

/// The first way of naming that one of these models fits.
fn matches<'m>(
    mut names: impl Iterator<Item = &'m crate::packs::ModelNames>,
    models: &[Cow<'_, str>],
) -> Option<&'m crate::packs::ModelNames> {
    names.find(|names| models.iter().any(|model| names.pattern.is_match(model)))
}
