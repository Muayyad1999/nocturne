//! Which rules can match a text, and which maker a name means, found without
//! trying three thousand patterns one after the other.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};

use regex::{RegexSet, RegexSetBuilder};

use super::Parts;
use crate::identity::{Family, Question};
use crate::rule::{Hit, Rule, Test, arcs, is_under};
use crate::spelling::{company, plain};

/// Fewer patterns than this are quicker tried one by one.
const SET_FROM: usize = 4;

/// How large the common automaton of one field's patterns may grow. The
/// longest list of the bundled packs, what devices write about themselves over
/// SNMP, takes a twentieth of it. A person's pack that would need more is
/// still used, pattern by pattern.
const SET_MAX: usize = 256 * 1024 * 1024;

/// How much of it is kept worked out, so that a text is read letter by letter
/// without going back. The default of the library is made for a handful of
/// patterns and is thrown away and begun anew all the time with hundreds.
const SET_KEPT: usize = 32 * 1024 * 1024;

#[derive(Clone, Debug)]
pub(crate) struct Index {
    makers: Arc<MakerIndex>,
    /// The bundled rules, and one layer more for every pack laid over them. A
    /// layer never changes, so its worked-out patterns are kept when another
    /// is added.
    layers: Vec<Arc<HashMap<String, FieldRules>>>,
    /// Which family can say anything to which question.
    could: Arc<HashSet<(Family, Question)>>,
}

#[derive(Debug, Default)]
struct MakerIndex {
    ids: HashMap<String, usize>,
    spelled: HashMap<String, usize>,
    registered: HashMap<String, usize>,
    numbers: HashMap<u64, usize>,
    /// Object numbers that stand before the public list, the longest first.
    arcs: Vec<(Vec<String>, usize)>,
}

/// The rules that look at one field.
#[derive(Debug, Default)]
struct FieldRules {
    /// In the order they were written.
    rules: Vec<Arc<Rule>>,
    /// Tests of a whole text, by that text: letters as they are, and small.
    whole: HashMap<String, Vec<usize>>,
    whole_any_case: HashMap<String, Vec<usize>>,
    /// The rules whose test is one pattern, in the order of the set.
    patterns: Vec<usize>,
    set: OnceLock<Option<RegexSet>>,
    /// All others are simply tried.
    others: Vec<usize>,
}

/// A rule that matched, and what it found.
pub(crate) struct Found<'a> {
    pub rule: &'a Rule,
    pub hit: Hit,
}

impl Index {
    pub fn new(parts: &Parts) -> Index {
        Index {
            makers: Arc::new(MakerIndex::new(parts)),
            layers: vec![Arc::new(layer(&parts.rules))],
            could: Arc::new(could(parts)),
        }
    }

    /// The same with the makers of `parts` and the rules it has beyond the
    /// first `already`.
    pub fn with(&self, parts: &Parts, already: usize) -> Index {
        let mut layers = self.layers.clone();
        layers.push(Arc::new(layer(&parts.rules[already..])));
        Index {
            makers: Arc::new(MakerIndex::new(parts)),
            layers,
            could: Arc::new(could(parts)),
        }
    }

    pub fn could_answer(&self, family: Family, question: Question) -> bool {
        self.could.contains(&(family, question))
    }

    pub fn maker(&self, id: &str) -> Option<usize> {
        self.makers.ids.get(id).copied()
    }

    /// The maker with one of these spellings, whatever the case and with or
    /// without its legal form.
    pub fn spelled(&self, name: &str) -> Option<usize> {
        let spelled = &self.makers.spelled;
        spelled
            .get(&plain(name))
            .or_else(|| spelled.get(&company(name)))
            .copied()
    }

    /// The maker a MAC block is registered to. Only the whole name counts:
    /// "Shanghai Dahua Scale Factory" makes scales.
    pub fn registered(&self, owner: &str) -> Option<usize> {
        self.makers.registered.get(&company(owner)).copied()
    }

    /// The maker an object number belongs to. What the packs know of a
    /// maker's devices goes before the public list, because some answer with a
    /// number nobody registered or with somebody else's.
    pub fn numbered(&self, object: &str) -> Option<usize> {
        let object_arcs = arcs(object);
        let known = self
            .makers
            .arcs
            .iter()
            .find(|(above, _)| is_under(object, above));
        if let Some((_, maker)) = known {
            return Some(*maker);
        }
        let [one, three, six, one_, four, one__, number, ..] = object_arcs.as_slice() else {
            return None;
        };
        let private = [one, three, six, one_, four, one__];
        if private
            .iter()
            .map(|arc| arc.as_str())
            .ne(["1", "3", "6", "1", "4", "1"])
        {
            return None;
        }
        self.enterprise(number.parse().ok()?)
    }

    /// The maker with this enterprise number.
    pub fn enterprise(&self, number: u64) -> Option<usize> {
        self.makers.numbers.get(&number).copied()
    }

    pub fn compile(&self) {
        for field in self.layers.iter().flat_map(|layer| layer.values()) {
            if field.set().is_none() {
                for at in &field.patterns {
                    field.rules[*at].test.compile();
                }
            }
            for at in &field.others {
                field.rules[*at].test.compile();
            }
        }
    }

    pub fn is_compiled(&self) -> bool {
        let mut fields = self.layers.iter().flat_map(|layer| layer.values());
        fields.all(|field| field.patterns.len() < SET_FROM || field.set.get().is_some())
    }

    /// The rules that match this text of a field, in the order of the packs.
    /// Of an imported collection only the first counts.
    pub fn matching(&self, field: &str, text: &str, off: &HashSet<String>) -> Vec<Found<'_>> {
        let mut found = Vec::new();
        for layer in &self.layers {
            if let Some(rules) = layer.get(field) {
                rules.matching(text, off, &mut found);
            }
        }
        found
    }
}

impl MakerIndex {
    fn new(parts: &Parts) -> MakerIndex {
        let mut index = MakerIndex::default();
        for (at, maker) in parts.makers.iter().enumerate() {
            index.ids.insert(maker.id.clone(), at);
            for number in &maker.numbers {
                index.numbers.entry(*number).or_insert(at);
            }
            for owner in &maker.mac {
                index.registered.entry(company(owner)).or_insert(at);
            }
            for above in &maker.arcs {
                index.arcs.push((above.clone(), at));
            }
        }
        index
            .arcs
            .sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(a.0.cmp(&b.0)));
        // First every maker's own spelling, then what follows from it: "poly"
        // must stay Poly although somebody is registered as "Poly Ltd".
        for (at, maker) in parts.makers.iter().enumerate() {
            for name in maker.says.iter().chain([&maker.name, &maker.id]) {
                index.spelled.entry(plain(name)).or_insert(at);
            }
        }
        for (at, maker) in parts.makers.iter().enumerate() {
            for name in maker.says.iter().chain(&maker.mac) {
                index.spelled.entry(company(name)).or_insert(at);
            }
        }
        index
    }
}

/// What each family could answer: by a plain statement, a rule, a register, or
/// the way a maker names its models.
fn could(parts: &Parts) -> HashSet<(Family, Question)> {
    let mut could = HashSet::new();
    let mut add = |family, question| {
        could.insert((family, question));
        if question == Question::Model {
            could.insert((family, Question::Kind));
        }
    };
    for source in parts.from.values() {
        for question in source.answers.values() {
            add(source.family, *question);
        }
    }
    for rule in &parts.rules {
        let like = parts.reads_like.iter();
        let fields = like.filter(|(_, like)| **like == rule.see);
        for field in fields.map(|(field, _)| field).chain([&rule.see]) {
            let source = field.split('.').next().unwrap_or_default();
            if let Some(source) = parts.from.get(source) {
                for give in &rule.gives {
                    add(source.family, give.question);
                }
            }
        }
    }
    for family in [Family::Mac, Family::Snmp] {
        add(family, Question::Brand);
        add(family, Question::Builder);
    }
    could
}

fn layer(rules: &[Arc<Rule>]) -> HashMap<String, FieldRules> {
    let mut fields: HashMap<String, FieldRules> = HashMap::new();
    for rule in rules {
        let field = fields.entry(rule.see.clone()).or_default();
        let at = field.rules.len();
        field.rules.push(Arc::clone(rule));
        match &rule.test {
            Test::Whole {
                texts,
                any_case: false,
            } => {
                for text in texts {
                    field.whole.entry(text.clone()).or_default().push(at);
                }
            }
            Test::Whole {
                texts,
                any_case: true,
            } => {
                for text in texts {
                    field
                        .whole_any_case
                        .entry(text.to_lowercase())
                        .or_default()
                        .push(at);
                }
            }
            Test::Table {
                rows,
                any_case: false,
            } => {
                for text in rows.keys() {
                    field.whole.entry(text.clone()).or_default().push(at);
                }
            }
            Test::Pattern(_) => field.patterns.push(at),
            _ => field.others.push(at),
        }
    }
    fields
}

impl FieldRules {
    fn matching<'a>(&'a self, text: &str, off: &HashSet<String>, found: &mut Vec<Found<'a>>) {
        let mut tried: Vec<usize> = self.others.clone();
        tried.extend(self.whole.get(text).into_iter().flatten());
        if !self.whole_any_case.is_empty() {
            tried.extend(
                self.whole_any_case
                    .get(&text.to_lowercase())
                    .into_iter()
                    .flatten(),
            );
        }
        match self.set() {
            Some(set) => tried.extend(set.matches(text).into_iter().map(|at| self.patterns[at])),
            None => tried.extend(&self.patterns),
        }
        tried.sort_unstable();
        tried.dedup();
        let mut first_found = false;
        for at in tried {
            let rule = &self.rules[at];
            if off.contains(&rule.id) || (rule.first_only && first_found) {
                continue;
            }
            if let Some(hit) = rule.test.on(text) {
                first_found |= rule.first_only;
                found.push(Found { rule, hit });
            }
        }
    }

    /// The common automaton of the patterns, made when the first text comes.
    /// Three or fewer are as quick one by one.
    fn set(&self) -> Option<&RegexSet> {
        if self.patterns.len() < SET_FROM {
            return None;
        }
        self.set
            .get_or_init(|| {
                let patterns = self.patterns.iter().map(|at| match &self.rules[*at].test {
                    Test::Pattern(pattern) if pattern.any_case => format!("(?i:{})", pattern.text),
                    Test::Pattern(pattern) => format!("(?:{})", pattern.text),
                    _ => unreachable!("only patterns are listed as patterns"),
                });
                RegexSetBuilder::new(patterns)
                    .size_limit(SET_MAX)
                    .dfa_size_limit(SET_KEPT)
                    .build()
                    .ok()
            })
            .as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packs::Packs;

    #[test]
    fn what_was_compiled_ahead_is_not_compiled_when_the_first_thing_is_looked_at() {
        let index = Index::new(Packs::built_in().parts());
        assert!(!index.is_compiled(), "the large fields wait");
        index.compile();
        assert!(index.is_compiled());
    }
}
