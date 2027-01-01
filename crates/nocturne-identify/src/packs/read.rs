//! Reads the entries of a sheet and refuses what could never work.
//!
//! Everything that can be told from the text alone is told here: words nobody
//! knows, makers and kinds that are in no list, places that nothing fills in,
//! questions that carry a login. Whether the rules do what their examples say
//! is found out in [`super::check`].

use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::sync::Arc;

use serde_yaml_ng::Value;

use super::sheet::{Node, Sheet, nearest};
use super::{
    Case, Expect, FieldSource, Maker, Mark, ModelNames, PATTERNS_MAX, Parts, RULES_MAX, Source,
};
use crate::finder::{
    Answer as AnswerForm, AnswerExample, As, Ask, Finder, Form, Head, Hear, Spot, StateWords, Take,
    To, WebQuestion, mac,
};
use crate::identity::{Family, Question, Strength, Word};
use crate::kind::Kind;
use crate::rule::{Answer, Example, Give, Pattern, Rule, Template, Test, arcs};

/// Where a sheet comes from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum From<'a> {
    Bundled,
    /// A person's own, or one from elsewhere, with the finders and questions
    /// of it that a person switched on.
    Own {
        name: &'a str,
        asks_on: &'a [String],
    },
}

impl From<'_> {
    fn pack(&self) -> &str {
        match self {
            From::Bundled => "bundled",
            From::Own { name, .. } => name,
        }
    }

    fn is_on(&self, id: &str) -> bool {
        match self {
            From::Bundled => true,
            From::Own { asks_on, .. } => asks_on.iter().any(|on| on == id),
        }
    }
}

/// Reads every sheet into `parts`. What others lean on is read first, from all
/// sheets, so that no file has to stand before another: fields and sources,
/// then makers, finders and questions, then rules, and whole devices last.
pub(super) fn all(parts: &mut Parts, sheets: &[Sheet], trees: &[Value], from: From<'_>) {
    let tops: Vec<Node<'_>> = sheets
        .iter()
        .zip(trees)
        .map(|(sheet, tree)| Node::top(sheet, tree))
        .filter(|top| is_pack(top, from))
        .collect();
    let passes: [fn(&mut Parts, &Node<'_>, From<'_>); 5] = [
        fields_and_sources,
        |parts, top, from| {
            each(top, "makers", |node| maker(parts, node, from));
        },
        |parts, top, from| {
            each(top, "finders", |node| finder(parts, node, from));
            each(top, "questions", |node| web_question(parts, node, from));
        },
        |parts, top, _| rules(parts, top),
        |parts, top, _| {
            each(top, "cases", |node| {
                let case = case(parts, node);
                parts.cases.extend(case.map(Arc::new));
            });
        },
    ];
    for pass in passes {
        for top in &tops {
            pass(parts, top, from);
        }
    }
}

/// Whether a sheet holds a pack: only what is known, or nothing at all.
fn is_pack(top: &Node<'_>, from: From<'_>) -> bool {
    let mut known = vec![
        "name",
        "version",
        "note",
        "sources",
        "nothing",
        "makers",
        "rules",
        "finders",
        "questions",
        "cases",
    ];
    match from {
        From::Bundled => known.extend(["from", "words", "reads_like", "first_only"]),
        From::Own { .. } => known.push("off"),
    }
    if top.value.is_null() {
        return false;
    }
    top.has_only("a pack", &known) || top.value.is_mapping()
}

fn each(top: &Node<'_>, key: &str, mut read: impl FnMut(&Node<'_>)) {
    if let Some(list) = top.get(key) {
        for node in list.entries(&format!("`{key}`")) {
            read(&node);
        }
    }
}

fn fields_and_sources(parts: &mut Parts, top: &Node<'_>, _: From<'_>) {
    if let Some(words) = top.get("words") {
        for (field, node) in words.pairs("`words`") {
            if let Some(text) = node.text("what a field says") {
                parts.words.insert(field, text);
            }
        }
    }
    if let Some(list) = top.get("reads_like") {
        for (field, node) in list.pairs("`reads_like`") {
            let Some(like) = node.text("a field") else {
                continue;
            };
            for field in [&field, &like] {
                parts.is_field(&node, field);
            }
            parts.reads_like.insert(field, like);
        }
    }
    if let Some(list) = top.get("from") {
        for (id, node) in list.pairs("`from`") {
            if let Some(source) = field_source(&id, &node, parts) {
                parts.from.insert(id, source);
            }
        }
    }
    if let Some(list) = top.get("nothing") {
        for (id, node) in list.pairs("`nothing`") {
            let Some(question) = Question::from_id(&id) else {
                node.wrong(format!("nobody asks for `{id}`"));
                continue;
            };
            let values = node.texts("a value that says nothing");
            parts
                .nothing
                .entry(question)
                .or_default()
                .extend(values.iter().map(|value| crate::spelling::plain(value)));
        }
    }
    if let Some(list) = top.get("sources") {
        for (id, node) in list.pairs("`sources`") {
            source(parts, id, &node);
        }
    }
}

fn field_source(id: &str, node: &Node<'_>, parts: &Parts) -> Option<FieldSource> {
    let known = &[
        "called",
        "family",
        "strength",
        "login",
        "answers",
        "brand_in",
        "holds_while",
        "else",
    ];
    if !node.has_only("a source of fields", known) {
        return None;
    }
    let Some(called) = node.get("called").and_then(|node| node.text("`called`")) else {
        node.wrong("a source has a name a person reads: `called` is missing");
        return None;
    };
    let Some(at) = node.get("family") else {
        node.wrong("a source belongs to a family: `family` is missing");
        return None;
    };
    let family = at.text("a family")?;
    let Some(family) = Family::from_id(&family) else {
        at.wrong(format!("there is no family `{family}`"));
        return None;
    };
    let strength = |key: &str| {
        let node = node.get(key)?;
        strength(&node)
    };
    let field = |node: &Node<'_>, rest: &str| {
        let field = format!("{id}.{rest}");
        if !parts.words.contains_key(&field) {
            node.wrong(format!("`words` does not say what {field} is"));
        }
        field
    };
    let (plain, login) = (strength("strength"), strength("login"));
    let mut answers = HashMap::new();
    if let Some(list) = node.get("answers") {
        for (rest, node) in list.pairs("`answers`") {
            let field = field(&node, &rest);
            let question = node.text("a question")?;
            match Question::from_id(&question) {
                Some(question) => {
                    answers.insert(field, question);
                }
                None => node.wrong(format!("nobody asks for `{question}`")),
            }
        }
        if plain.is_none() {
            node.wrong("it answers questions and does not say how strongly: `strength` is missing");
        }
    }
    let holds_while = match (node.get("holds_while"), strength("else")) {
        (Some(at), Some(weaker)) => Some((field(&at, &at.text("a field")?), weaker)),
        (None, None) => None,
        _ => {
            node.wrong(
                "`holds_while` names a field and `else` the strength without it: both or neither",
            );
            None
        }
    };
    let mut brand_in = HashSet::new();
    if let Some(list) = node.get("brand_in") {
        for entry in list.one_or_more("`brand_in`") {
            brand_in.insert(field(&entry, &entry.text("a field")?));
        }
    }
    Some(FieldSource {
        called,
        family,
        strength: plain,
        login,
        answers,
        brand_in,
        holds_while,
    })
}

fn strength(node: &Node<'_>) -> Option<Strength> {
    let text = node.text("a strength")?;
    let strength = Strength::from_id(&text);
    if strength.is_none() {
        node.wrong(format!(
            "there is no strength `{text}`: it is A, B, C, D or E"
        ));
    }
    strength
}

fn source(parts: &mut Parts, id: String, node: &Node<'_>) {
    if !node.has_only("a source", &["mark", "licence", "what", "link"]) {
        return;
    }
    let text = |key: &str| node.get(key).and_then(|node| node.text(key));
    let mark = match text("mark").as_deref() {
        Some("doc") => Mark::Doc,
        Some("std") => Mark::Std,
        Some("seen") => Mark::Seen,
        Some("known") => Mark::Known,
        Some("idea") => Mark::Idea,
        Some(other) => {
            node.wrong(format!(
                "there is no mark `{other}`: it is doc, std, seen, known or idea"
            ));
            return;
        }
        None => {
            node.wrong("a source says of which sort it is: `mark` is missing");
            return;
        }
    };
    let Some(what) = text("what") else {
        node.wrong("a source says what it is: `what` is missing");
        return;
    };
    let source = Source {
        id: id.clone(),
        mark,
        what,
        licence: text("licence"),
        link: text("link"),
    };
    if parts.sources.iter().any(|known| known.id == id) {
        node.wrong(format!("there is already a source `{id}`"));
        return;
    }
    parts.sources.push(source);
}

/// A name that is written in rules, switches and stored conclusions, so it has
/// to survive all of them.
fn id_of(node: &Node<'_>, what: &str) -> Option<String> {
    let Some(at) = node.get("id") else {
        node.wrong(format!("{what} has a name of its own: `id` is missing"));
        return None;
    };
    let id = at.text("a name")?;
    let fits = !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_');
    if !fits {
        at.wrong(format!(
            "`{id}` is no name: small letters, digits and _ only, at most 64"
        ));
        return None;
    }
    Some(id)
}

fn maker(parts: &mut Parts, node: &Node<'_>, from: From<'_>) {
    let clean = node.has_only(
        "a maker",
        &[
            "id", "name", "says", "mac", "numbers", "arcs", "mostly", "models", "own", "module",
            "remark",
        ],
    );
    if !clean {
        return;
    }
    let Some(id) = id_of(node, "a maker") else {
        return;
    };
    let text = |key: &str| node.get(key).and_then(|node| node.text(key));
    let texts = |key: &str| {
        node.get(key)
            .map(|node| node.texts(key))
            .unwrap_or_default()
    };
    let flag = |key: &str| {
        node.get(key)
            .and_then(|node| node.flag(key))
            .unwrap_or_default()
    };

    let mut numbers = Vec::new();
    if let Some(list) = node.get("numbers") {
        for entry in list.one_or_more("`numbers`") {
            if let Some(number) = entry.whole_number("an enterprise number") {
                numbers.push(number);
            }
        }
    }
    let mut below = Vec::new();
    if let Some(list) = node.get("arcs") {
        for entry in list.one_or_more("`arcs`") {
            let Some(number) = entry.text("an object number") else {
                continue;
            };
            let arcs = arcs(&number);
            if arcs.is_empty() {
                entry.wrong(format!("`{number}` is no object number"));
            } else {
                below.push(arcs);
            }
        }
    }
    let mostly = node
        .get("mostly")
        .map(|node| kinds(&node))
        .unwrap_or_default();
    let mut models = Vec::new();
    if let Some(list) = node.get("models") {
        for entry in list.entries("`models`") {
            if !entry.has_only(
                "a pattern of model names",
                &["re", "kind", "only_this_maker", "anywhere", "match"],
            ) {
                continue;
            }
            let kind = entry
                .get("kind")
                .map(|node| kinds(&node))
                .unwrap_or_default();
            let flag = |key: &str| {
                entry
                    .get(key)
                    .and_then(|node| node.flag(&format!("`{key}`")))
                    .unwrap_or_default()
            };
            let (only, anywhere) = (flag("only_this_maker"), flag("anywhere"));
            if kind.is_empty() && !only {
                entry
                    .wrong("it says neither what these are nor that only this maker names them so");
            }
            if kind.is_empty() && anywhere {
                entry.wrong("`anywhere` lets it say the kind of a thing, and it has none: `kind` is missing");
            }
            let matches = entry
                .get("match")
                .map(|node| node.texts("a model it is meant for"))
                .unwrap_or_default();
            let Some(at) = entry.get("re") else {
                entry.wrong("it has no pattern: `re` is missing");
                continue;
            };
            if let Some(pattern) = pattern(&at, false) {
                models.push(ModelNames {
                    pattern,
                    kind,
                    only,
                    anywhere,
                    matches,
                });
            }
        }
    }

    if let Some(at) = parts.makers.iter().position(|known| known.id == id) {
        if from == From::Bundled {
            node.wrong(format!("there is already a maker `{id}`"));
            return;
        }
        for key in ["name", "own", "module", "remark"] {
            if let Some(at) = node.get(key) {
                at.wrong(format!(
                    "`{id}` is in the bundled list: names, numbers and models can be added to it, `{key}` stays"
                ));
            }
        }
        let known = &parts.makers[at];
        let mut more = Maker {
            models: Vec::new(),
            ..known.as_ref().clone()
        };
        more.says.extend(texts("says"));
        more.mac.extend(texts("mac"));
        more.numbers.extend(numbers);
        more.arcs.extend(below);
        more.mostly.extend(mostly);
        // A person's own pattern is asked before the bundled ones, because of
        // several that fit only the first says the kind.
        more.models = models;
        more.models.extend(known.models.iter().cloned());
        parts.makers[at] = Arc::new(more);
        return;
    }
    let Some(name) = text("name") else {
        node.wrong(format!(
            "`{id}` is a new maker: `name` says how it is written"
        ));
        return;
    };
    parts.makers.push(Arc::new(Maker {
        id,
        name,
        says: texts("says"),
        mac: texts("mac"),
        numbers,
        arcs: below,
        mostly,
        models,
        own: flag("own"),
        module: flag("module"),
        remark: text("remark"),
    }));
}

/// Kinds of the closed list. The two that no evidence can give are refused.
fn kinds(node: &Node<'_>) -> Vec<Kind> {
    node.one_or_more("a kind")
        .iter()
        .filter_map(|entry| {
            let text = entry.text("a kind")?;
            kind(entry, &text)
        })
        .collect()
}

fn kind(node: &Node<'_>, text: &str) -> Option<Kind> {
    match Kind::from_id(text) {
        Some(Kind::Unknown) => {
            node.wrong("`unknown` is what remains when nothing is known, and no answer");
            None
        }
        Some(Kind::UnmanagedSwitch) => {
            node.wrong("a switch without management says nothing, so nothing seen can mean it");
            None
        }
        Some(kind) => Some(kind),
        None => {
            let near = nearest(text, Kind::ALL.iter().map(|kind| kind.id()));
            node.wrong(match near {
                Some(near) => format!("there is no kind `{text}`; did you mean `{near}`?"),
                None => format!("there is no kind `{text}`, and a pack cannot add one"),
            });
            None
        }
    }
}

fn pattern(node: &Node<'_>, any_case: bool) -> Option<Pattern> {
    let text = node.text("a pattern")?;
    usable(node, Pattern::new(&text, any_case))
}

fn usable(node: &Node<'_>, pattern: Pattern) -> Option<Pattern> {
    if node.is_proven() {
        return Some(pattern);
    }
    if node.patterns() > PATTERNS_MAX {
        // Told once; the rest would only take the time to find it out again.
        return None;
    }
    match pattern.check() {
        Ok(size) => {
            if node.add_pattern(size) > PATTERNS_MAX {
                node.wrong(format!(
                    "up to here its patterns take more than {} MiB together: write them shorter, `[a-z]` takes \
                     a hundredth of `\\w`",
                    PATTERNS_MAX / 1024 / 1024
                ));
                return None;
            }
            Some(pattern)
        }
        Err(why) => {
            node.wrong(format!("the pattern cannot be used: {why}"));
            None
        }
    }
}

// --------------------------------------------------------------------- rules

fn rules(parts: &mut Parts, top: &Node<'_>) {
    let first_only = top
        .get("first_only")
        .and_then(|node| node.flag("`first_only`"))
        .unwrap_or_default();
    let Some(list) = top.get("rules") else {
        return;
    };
    let entries = list.entries("`rules`");
    if entries.len() > RULES_MAX {
        list.wrong(format!(
            "it has {} rules, and a pack has at most {RULES_MAX}",
            entries.len()
        ));
        return;
    }
    for node in &entries {
        let Some(rule) = rule(parts, node, first_only) else {
            continue;
        };
        if parts.rule_names.insert(rule.id.clone()) {
            parts.rules.push(Arc::new(rule));
        } else {
            node.wrong(format!(
                "there is already a rule `{}`; a bundled one that is wrong here is switched off with \
                 `off: [{}]`, and yours gets a name of its own",
                rule.id, rule.id
            ));
        }
    }
}

const TESTS: &[&str] = &[
    "is", "in", "has", "re", "line", "table", "re_table", "contains", "any", "min", "max", "under",
];

fn rule(parts: &Parts, node: &Node<'_>, first_only: bool) -> Option<Rule> {
    let mut known = vec![
        "id", "see", "gives", "case", "strength", "from", "note", "verified", "match", "reject",
        "unless",
    ];
    known.extend(TESTS);
    let mut clean = node.has_only("a rule", &known);
    if !node.value.is_mapping() {
        return None;
    }
    let id = id_of(node, "a rule");
    let missing = |key: &str, why: &str| node.wrong(format!("{why}: `{key}` is missing"));

    let see = match node.get("see") {
        Some(at) => at
            .text("a field")
            .filter(|field| parts.is_field(&at, field)),
        None => {
            missing("see", "a rule looks at one field");
            None
        }
    };
    let strength = match node.get("strength") {
        Some(at) => strength(&at),
        None => {
            missing("strength", "a rule says how strong its trace is");
            None
        }
    };
    let from = match node.get("from") {
        Some(at) => at
            .text("a source")
            .filter(|source| parts.is_source(&at, source)),
        None => {
            missing("from", "a rule says where it was learnt");
            None
        }
    };
    let any_case = match node.get("case") {
        None => false,
        Some(at) => match at.text("`case`").as_deref() {
            Some("any") => true,
            Some(other) => {
                at.wrong(format!("`case` can only be `any`, and this is `{other}`"));
                false
            }
            None => false,
        },
    };
    let test = test(node, any_case);
    let before = node.told();
    let (gives, careful) = match (node.get("gives"), &test) {
        (Some(at), Some(test)) => gives(parts, &at, test, strength),
        (Some(_), None) => (Vec::new(), false),
        (None, _) => {
            missing("gives", "a rule gives an answer");
            clean = false;
            (Vec::new(), false)
        }
    };
    if gives.is_empty()
        && !careful
        && !first_only
        && clean
        // An answer that was refused has been told.
        && node.told() == before
        && test.is_some()
        && node.get("gives").is_some()
    {
        node.wrong("this rule gives nothing");
    }

    let mut unless = Vec::new();
    if let Some(list) = node.get("unless") {
        for (field, at) in list.pairs("`unless`") {
            if parts.is_field(&at, &field) {
                unless.push((field, at.texts("a value")));
            }
        }
    }

    let mut matches = Vec::new();
    match node.get("match") {
        Some(list) => {
            for entry in list.entries("`match`") {
                matches.extend(example(parts, &entry));
            }
        }
        None => missing("match", "a rule shows at least one value it is meant for"),
    }
    let mut rejects = Vec::new();
    match node.get("reject") {
        Some(list) => {
            for entry in list.entries("`reject`") {
                rejects.extend(entry.seen("a counter-example"));
            }
        }
        None if first_only => {}
        None => missing(
            "reject",
            "a rule shows at least one value it must not be taken in by",
        ),
    }
    if node
        .get("match")
        .is_some_and(|list| list.value.as_sequence().is_some_and(Vec::is_empty))
    {
        missing("match", "a rule shows at least one value it is meant for");
    }
    if !first_only && node.get("reject").is_some() && rejects.is_empty() {
        missing(
            "reject",
            "a rule shows at least one value it must not be taken in by",
        );
    }

    let text = |key: &str| node.get(key).and_then(|node| node.text(key));
    let (note, verified) = (text("note"), text("verified"));
    if !clean {
        return None;
    }
    Some(Rule {
        id: id?,
        see: see?,
        strength: strength?,
        from: from?,
        note,
        verified,
        test: test?,
        gives,
        careful,
        unless,
        matches,
        rejects,
        first_only,
    })
}

fn test(node: &Node<'_>, any_case: bool) -> Option<Test> {
    let present: Vec<&str> = TESTS
        .iter()
        .copied()
        .filter(|key| node.get(key).is_some())
        .collect();
    match present.as_slice() {
        ["min"] | ["max"] | ["min", "max"] => {
            let end = |key: &str| {
                let at = node.get(key)?;
                let number = at.value.as_f64();
                if number.is_none() {
                    at.wrong(format!("`{key}` is a number"));
                }
                number
            };
            let (min, max) = (end("min"), end("max"));
            (min.is_some() || max.is_some()).then_some(Test::Range { min, max })
        }
        [one] => one_test(&node.get(one)?, one, any_case),
        [] => {
            node.wrong(format!("a rule has one test: one of {}", TESTS.join(", ")));
            None
        }
        several => {
            node.wrong(format!(
                "a rule has one test, and this has {}: make a rule of each",
                several.join(", ")
            ));
            None
        }
    }
}

fn one_test(at: &Node<'_>, name: &str, any_case: bool) -> Option<Test> {
    let low = |text: String| if any_case { text.to_lowercase() } else { text };
    Some(match name {
        "is" | "contains" => Test::Whole {
            texts: vec![at.text("what it is compared with")?],
            any_case,
        },
        "in" | "any" => {
            let texts = at.texts("what it is compared with");
            if texts.is_empty() {
                at.wrong(format!("`{name}` lists at least one value"));
                return None;
            }
            Test::Whole { texts, any_case }
        }
        "has" => {
            let text = at.text("what it looks for")?;
            if text.is_empty() {
                at.wrong("nothing is in every text: `has` needs a word to look for");
                return None;
            }
            Test::Has { text, any_case }
        }
        "re" => Test::Pattern(pattern(at, any_case)?),
        "line" => Test::Line(pattern(at, any_case)?),
        "table" => {
            let rows: HashMap<String, Vec<String>> = at
                .pairs("a table")
                .iter()
                .map(|(seen, row)| (low(seen.clone()), row.texts("an answer")))
                .collect();
            if rows.is_empty() {
                at.wrong("a table has at least one row");
                return None;
            }
            Test::Table { rows, any_case }
        }
        "re_table" => {
            let mut rows = Vec::new();
            for (text, row) in at.pairs("a table of patterns") {
                if let Some(pattern) = usable(&row, Pattern::new(&text, any_case)) {
                    rows.push((pattern, row.texts("an answer")));
                }
            }
            if rows.is_empty() {
                at.wrong("a table has at least one row");
                return None;
            }
            Test::PatternTable(rows)
        }
        "under" => {
            let mut numbers = Vec::new();
            for entry in at.one_or_more("`under`") {
                let text = entry.text("an object number")?;
                let arcs = arcs(&text);
                if arcs.is_empty() {
                    entry.wrong(format!("`{text}` is no object number"));
                } else {
                    numbers.push(arcs);
                }
            }
            Test::Under(numbers)
        }
        _ => return None,
    })
}

fn gives(
    parts: &Parts,
    node: &Node<'_>,
    test: &Test,
    strength: Option<Strength>,
) -> (Vec<Give>, bool) {
    let mut gives = Vec::new();
    let mut careful = false;
    let groups = test.groups();
    for (key, at) in node.pairs("`gives`") {
        if key == "careful" {
            match at.flag("`careful`") {
                Some(true) => careful = true,
                Some(false) => {
                    at.wrong("a rule can say that a thing wants care, never that it does not")
                }
                None => {}
            }
            continue;
        }
        let Some(question) = Question::from_id(&key) else {
            let near = nearest(&key, Question::ALL.iter().map(|question| question.id()));
            at.wrong(match near {
                Some(near) => format!("nobody asks for `{key}`; did you mean `{near}`?"),
                None => format!("nobody asks for `{key}`"),
            });
            continue;
        };
        if question.is_only_told() && strength.is_some_and(|strength| strength > Strength::B) {
            at.wrong(format!(
                "a {key} is told by the device or by a person and never worked out: a rule that gives one is A or B"
            ));
            continue;
        }
        if let Some(answer) = answer(parts, &at, question, test, &groups) {
            gives.push(Give { question, answer });
        }
    }
    (gives, careful)
}

fn answer(
    parts: &Parts,
    node: &Node<'_>,
    question: Question,
    test: &Test,
    groups: &[String],
) -> Option<Answer> {
    if node.value.as_str() == Some("${table}") {
        let rows = test.rows();
        if rows.is_empty() {
            node.wrong("`${table}` is the answer of a table, and this rule has none");
            return None;
        }
        for row in rows {
            for text in row {
                fixed(parts, node, question, text)?;
            }
        }
        return Some(Answer::Table);
    }
    let mut templates = Vec::new();
    for entry in node.one_or_more("an answer") {
        let text = entry.text("an answer")?;
        let template = match Template::read(&text) {
            Ok(template) => template,
            Err(why) => {
                entry.wrong(why);
                return None;
            }
        };
        if let Some(text) = template.fixed() {
            fixed(parts, &entry, question, text)?;
        }
        for name in template.names() {
            if name == "table" {
                entry.wrong("`${table}` stands alone: it is the whole answer");
                return None;
            }
            let named =
                name == "group" && !groups.is_empty() || groups.iter().any(|group| group == name);
            if !named {
                entry.wrong(format!(
                    "nothing fills in `${{{name}}}`: the pattern has no group of that name"
                ));
                return None;
            }
            // `(?P<cisco>Cisco-)|(?P<h3c>Comware-)`: the names of the groups are
            // the answers, so each has to be one.
            if name == "group" {
                for group in groups {
                    fixed(parts, &entry, question, group)?;
                }
            } else if question == Question::Kind {
                entry.wrong("a kind is a word of the list and cannot be cut out of a text");
                return None;
            }
        }
        templates.push(template);
    }
    Some(Answer::OneOf(templates))
}

/// An answer that stands in the pack itself: a kind and a maker have to be in
/// their lists.
fn fixed(parts: &Parts, node: &Node<'_>, question: Question, text: &str) -> Option<()> {
    match question {
        Question::Kind => kind(node, text).map(|_| ()),
        Question::Brand | Question::Builder => {
            if parts.makers.iter().any(|maker| maker.id == text) {
                return Some(());
            }
            let near = nearest(text, parts.makers.iter().map(|maker| maker.id.as_str()));
            node.wrong(match near {
                Some(near) => format!("there is no maker `{text}`; did you mean `{near}`?"),
                None => format!("there is no maker `{text}`: write it under `makers` first"),
            });
            None
        }
        _ if text.is_empty() => {
            node.wrong("an empty text is no answer");
            None
        }
        _ => Some(()),
    }
}

/// An example is a value, or `{v: value, model: …}` with what must come out.
fn example(parts: &Parts, node: &Node<'_>) -> Option<Example> {
    if !node.value.is_mapping() {
        return Some(Example {
            value: node.seen("an example")?,
            gives: Vec::new(),
        });
    }
    let Some(value) = node.get("v") else {
        node.wrong("an example with answers names its value: `v` is missing");
        return None;
    };
    let value = value.seen("an example")?;
    let mut gives = Vec::new();
    for (key, at) in node.pairs("an example") {
        if key == "v" {
            continue;
        }
        let Some(question) = Question::from_id(&key) else {
            at.wrong(format!("nobody asks for `{key}`"));
            continue;
        };
        let texts = at.texts("an answer");
        if question == Question::Kind {
            for text in &texts {
                kind(&at, text)?;
            }
        }
        gives.push((question, parts.spelled(question, &texts)));
    }
    Some(Example { value, gives })
}

impl Parts {
    /// Whether there is such a field. One that nothing ever fills in makes a
    /// rule that never matches, and nobody would notice.
    fn is_field(&self, node: &Node<'_>, field: &str) -> bool {
        let asked = || {
            let (id, rest) = field.strip_prefix("ask.")?.rsplit_once('.')?;
            let known = self.questions.iter().any(|question| question.id == id);
            (known && matches!(rest, "status" | "realm" | "body")).then_some(())
        };
        if self.words.contains_key(field) || asked().is_some() {
            return true;
        }
        let near = nearest(field, self.words.keys().map(String::as_str));
        node.wrong(match near {
            Some(near) => format!("there is no field `{field}`; did you mean `{near}`?"),
            None => format!("there is no field `{field}`"),
        });
        false
    }

    fn is_source(&self, node: &Node<'_>, id: &str) -> bool {
        let known = self.sources.iter().any(|source| source.id == id);
        if !known {
            node.wrong(format!(
                "no source is called `{id}`: name it under `sources`"
            ));
        }
        known
    }

    /// Makers' names in an example, in the spelling an answer has.
    fn spelled(&self, question: Question, texts: &[String]) -> Vec<String> {
        if !question.is_maker() {
            return texts.to_vec();
        }
        texts
            .iter()
            .map(|text| {
                self.makers
                    .iter()
                    .find(|maker| maker.id == *text)
                    .map_or_else(|| text.clone(), |maker| maker.id.clone())
            })
            .collect()
    }
}

// ------------------------------------------------------- finders and questions

fn finder(parts: &mut Parts, node: &Node<'_>, from: From<'_>) {
    let clean = node.has_only(
        "a finder",
        &[
            "id",
            "name",
            "finds",
            "from",
            "ask",
            "hear",
            "head",
            "text",
            "answer",
            "one_is",
            "fields",
            "state",
            "empty_when",
            "bytes_are",
            "example",
            "note",
            "verified",
        ],
    );
    if !clean {
        return;
    }
    let Some(finder) = read_finder(parts, node, from) else {
        return;
    };
    if parts.finders.iter().any(|known| known.id == finder.id) {
        node.wrong(format!("there is already a finder `{}`", finder.id));
        return;
    }
    for wrong in finder.check() {
        node.wrong(wrong);
    }
    parts.finders.push(Arc::new(finder));
}

fn read_finder(parts: &Parts, node: &Node<'_>, from: From<'_>) -> Option<Finder> {
    let id = id_of(node, "a finder")?;
    let needed = |key: &str| {
        let text = node.get(key).and_then(|at| at.text(key));
        if text.is_none() {
            node.wrong(format!("a finder says it: `{key}` is missing"));
        }
        text
    };
    let (name, finds, source) = (needed("name")?, needed("finds")?, needed("from")?);
    parts.is_source(&node.get("from")?, &source).then_some(())?;

    let ask = match node.get("ask") {
        Some(at) => ask(&at)?,
        None => {
            node.wrong("a finder says to whom it speaks: `ask` is missing");
            return None;
        }
    };
    let hear = match node.get("hear") {
        Some(at) => Some(hear(&at)?),
        None => None,
    };
    let head = match node.get("head") {
        Some(at) => head(&at)?,
        None => Vec::new(),
    };
    let text = match node.get("text") {
        Some(at) => {
            let text = at.text("the words of the question")?;
            if let Some(why) = not_to_be_asked(&text) {
                at.wrong(why);
                return None;
            }
            text
        }
        None => String::new(),
    };
    let Some(at) = node.get("answer") else {
        node.wrong("a finder says how an answer is read: `answer` is missing");
        return None;
    };
    let answer = answer_form(&at)?;
    let tlv = matches!(answer.form, Form::Tlv { .. });

    let mut fields = Vec::new();
    match node.get("fields") {
        Some(list) => {
            for (field, at) in list.pairs("`fields`") {
                if !parts.is_field(&at, &field) {
                    continue;
                }
                fields.push((field.clone(), take(&at, &field, tlv)?));
            }
        }
        None => node.wrong("a finder says what it reads from an answer: `fields` is missing"),
    }
    let one_is = needed("one_is")?;
    if !fields.iter().any(|(field, _)| *field == one_is) {
        node.get("one_is")?.wrong(format!(
            "`{one_is}` is not among the fields it reads, so nothing would tell two devices at one address apart"
        ));
        return None;
    }
    let state = match node.get("state") {
        Some(at) => Some(state_words(&at)?),
        None => None,
    };
    let mut empty_when = Vec::new();
    if let Some(list) = node.get("empty_when") {
        for (field, at) in list.pairs("`empty_when`") {
            empty_when.push((field, at.text("a field")?));
        }
    }
    let Some(at) = node.get("bytes_are") else {
        node.wrong(
            "a finder shows its question byte by byte, so that nobody sends what he has not seen: \
             `bytes_are` is missing",
        );
        return None;
    };
    let bytes_are = bytes(&at)?;
    // The whole packet and not only its `text`: `head` is bytes as well, and
    // nobody reads a password in them, least of all one with a zero behind
    // every letter, as Windows writes them.
    let plain = String::from_utf8_lossy(&bytes_are);
    let mut narrow = String::new();
    let mut letters = plain.chars().peekable();
    while let Some(letter) = letters.next() {
        narrow.push(letter);
        letters.next_if(|next| letter != '\0' && *next == '\0');
    }
    let login = carries_a_login(&plain).or_else(|| carries_a_login(&narrow));
    if let Some(word) = login {
        at.wrong(format!(
            "a question carries no login, and this one holds `{word}`"
        ));
        return None;
    }
    let Some(at) = node.get("example") else {
        node.wrong("a finder shows an answer and what is read from it: `example` is missing");
        return None;
    };
    let example = answer_example(&at)?;
    let verified = node.get("verified").and_then(|at| at.text("`verified`"));
    Some(Finder {
        on: from.is_on(&id),
        id,
        name,
        finds,
        from: source,
        pack: from.pack().to_owned(),
        verified,
        ask,
        hear,
        one_is,
        head,
        text,
        answer,
        fields,
        state,
        empty_when,
        bytes_are,
        example,
    })
}

/// Whatever a printer hears on these it prints. No question goes there, not
/// even one that is no TCP.
const PRINTERS: std::ops::RangeInclusive<u16> = 9100..=9107;

fn port(node: &Node<'_>) -> Option<u16> {
    let number = node.whole_number("a port")?;
    match u16::try_from(number) {
        Ok(port) if PRINTERS.contains(&port) => {
            node.wrong(format!(
                "nothing is ever sent to port {port}: a printer prints whatever comes in there"
            ));
            None
        }
        Ok(port) if port > 0 => Some(port),
        _ => {
            node.wrong(format!("there is no port {number}"));
            None
        }
    }
}

fn group(node: &Node<'_>) -> Option<IpAddr> {
    let text = node.text("a group's address")?;
    let group = text.parse::<IpAddr>().ok().filter(IpAddr::is_multicast);
    if group.is_none() {
        node.wrong(format!(
            "`{text}` is not the address of a group: a question names no host"
        ));
    }
    group
}

fn ask(node: &Node<'_>) -> Option<Ask> {
    if !node.has_only("`ask`", &["udp", "to", "group", "again_ms", "for_s"]) {
        return None;
    }
    let Some(at) = node.get("udp") else {
        node.wrong("a question goes to a port: `udp` is missing");
        return None;
    };
    let udp = port(&at)?;
    let mut to = Vec::new();
    if let Some(list) = node.get("to") {
        for entry in list.one_or_more("`to`") {
            match entry.text("`to`")?.as_str() {
                "group" => to.push(To::Group),
                "broadcast" => to.push(To::Broadcast),
                "one_address" => to.push(To::OneAddress),
                other => entry.wrong(format!(
                    "it goes to `group`, `broadcast` or `one_address`, not to `{other}`"
                )),
            }
        }
    }
    if to.is_empty() {
        node.wrong("a question goes to somebody: `to` is missing");
        return None;
    }
    let group = match node.get("group") {
        Some(at) => Some(group(&at)?),
        None if to.contains(&To::Group) => {
            node.wrong("it goes to a group and does not say which: `group` is missing");
            return None;
        }
        None => None,
    };
    let mut again_ms = Vec::new();
    if let Some(list) = node.get("again_ms") {
        for entry in list.one_or_more("`again_ms`") {
            again_ms.push(entry.whole_number("a time in milliseconds")?);
        }
        if again_ms.len() > 3 || again_ms.iter().any(|ms| !(100..=10_000).contains(ms)) {
            list.wrong("a question is asked again at most three times, 0.1 to 10 seconds apart");
            return None;
        }
    }
    let for_s = match node.get("for_s") {
        Some(at) => {
            let seconds = at.whole_number("a time in seconds")?;
            if !(1..=30).contains(&seconds) {
                at.wrong("answers are waited for 1 to 30 seconds");
                return None;
            }
            seconds
        }
        None => 5,
    };
    Some(Ask {
        udp,
        to,
        group,
        again_ms,
        for_s,
    })
}

fn hear(node: &Node<'_>) -> Option<Hear> {
    if !node.has_only("`hear`", &["udp", "join", "always"]) {
        return None;
    }
    let Some(at) = node.get("udp") else {
        node.wrong("it listens on a port: `udp` is missing");
        return None;
    };
    Some(Hear {
        udp: port(&at)?,
        join: match node.get("join") {
            Some(at) => Some(group(&at)?),
            None => None,
        },
        always: match node.get("always") {
            Some(at) => at.flag("`always`")?,
            None => false,
        },
    })
}

fn bytes(node: &Node<'_>) -> Option<Vec<u8>> {
    let text = node.text("bytes")?;
    let digits: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    match hex::decode(&digits) {
        Ok(bytes) => Some(bytes),
        Err(_) => {
            node.wrong("bytes are written as pairs of hexadecimal digits");
            None
        }
    }
}

fn head(node: &Node<'_>) -> Option<Vec<Head>> {
    let text = node.text("the bytes in front")?;
    let mut head = Vec::new();
    for piece in text.split_whitespace() {
        let length = piece
            .strip_prefix("{len:u")
            .and_then(|rest| rest.strip_suffix('}'));
        if let Some(form) = length {
            let little = form.ends_with("le");
            let bits = form.trim_end_matches("le").trim_end_matches("be");
            let bytes = match bits {
                "16" => 2,
                "32" => 4,
                "64" => 8,
                _ => 0,
            };
            if bytes == 0 || !(little || form.ends_with("be")) {
                node.wrong(format!(
                    "`{piece}` is no length: it is u16, u32 or u64, with le or be behind it"
                ));
                return None;
            }
            head.push(Head::Length { bytes, little });
        } else {
            match hex::decode(piece) {
                Ok(bytes) => head.push(Head::Bytes(bytes)),
                Err(_) => {
                    node.wrong(format!("`{piece}` is neither bytes nor a length"));
                    return None;
                }
            }
        }
    }
    Some(head)
}

fn answer_form(node: &Node<'_>) -> Option<AnswerForm> {
    if !node.has_only(
        "`answer`",
        &["starts", "skip", "form", "same", "type", "length"],
    ) {
        return None;
    }
    let text = |key: &str| node.get(key).and_then(|at| at.text(key));
    let form = match text("form").as_deref() {
        Some("json") => Form::Json,
        Some("xml") => Form::Xml,
        Some("tlv") => {
            let form = Form::tlv(
                &text("type").unwrap_or_default(),
                &text("length").unwrap_or_default(),
            );
            if form.is_none() {
                node.wrong("numbered pieces need `type` and `length`: each is u8 or u16be");
            }
            form?
        }
        _ => {
            node.wrong("an answer has a form: json, xml or tlv");
            return None;
        }
    };
    let starts = match node.get("starts") {
        Some(at) => bytes(&at)?,
        None => Vec::new(),
    };
    let skip = match node.get("skip") {
        Some(at) => usize::try_from(at.whole_number("the length of the head")?).ok()?,
        None => 0,
    };
    let mut same = Vec::new();
    if let Some(list) = node.get("same") {
        for (at, wanted) in list.pairs("`same`") {
            same.push((at, wanted.text("what comes back")?));
        }
    }
    Some(AnswerForm {
        starts,
        skip,
        form,
        same,
    })
}

/// A field's place in the answer: a path, `{at: path, as: number}`, or for
/// numbered pieces `{type: 21, else: 20, as: mac}`.
fn take(node: &Node<'_>, field: &str, tlv: bool) -> Option<Take> {
    // A MAC is a key, and a key has one spelling.
    let own = if field.ends_with(".mac") {
        As::Mac
    } else {
        As::Text
    };
    if !node.value.is_mapping() {
        let path = node.text("a place in the answer")?;
        if tlv {
            node.wrong("a piece is named by its number: `{type: 1}`");
            return None;
        }
        return Some(Take {
            from: Spot::Path(path),
            as_: own,
        });
    }
    if !node.has_only("a place in the answer", &["at", "type", "else", "as"]) {
        return None;
    }
    let as_ = match node.get("as") {
        None => own,
        Some(at) => match at.text("`as`")?.as_str() {
            "mac" => As::Mac,
            "number" => As::Number,
            "flag" => As::Flag,
            other => {
                at.wrong(format!(
                    "a field is read as mac, number or flag, not as `{other}`"
                ));
                return None;
            }
        },
    };
    let number = |key: &str| -> Option<u16> {
        let at = node.get(key)?;
        let number = u16::try_from(at.whole_number("the number of a piece")?).ok();
        if number.is_none() {
            at.wrong("the number of a piece is at most 65535");
        }
        number
    };
    let from = if tlv {
        let Some(kind) = number("type") else {
            node.wrong("a piece is named by its number: `type` is missing");
            return None;
        };
        Spot::Piece(kind, number("else"))
    } else {
        let Some(at) = node.get("at") else {
            node.wrong("a place in the answer is a path: `at` is missing");
            return None;
        };
        Spot::Path(at.text("a path")?)
    };
    Some(Take { from, as_ })
}

fn state_words(node: &Node<'_>) -> Option<StateWords> {
    if !node.has_only("`state`", &["at", "keep_bits", "words"]) {
        return None;
    }
    let (Some(at), Some(words)) = (node.get("at"), node.get("words")) else {
        node.wrong("a state says where it stands and what each value means: `at` and `words`");
        return None;
    };
    let keep_bits = match node.get("keep_bits") {
        Some(bits) => Some(bits.whole_number("`keep_bits`")?),
        None => None,
    };
    let mut list = Vec::new();
    for (said, at) in words.pairs("`words`") {
        let word = at.text("a state")?;
        if !matches!(word.as_str(), "new" | "set_up" | "old") {
            at.wrong(format!("a state is new, set_up or old, not `{word}`"));
            return None;
        }
        list.push((said, word));
    }
    Some(StateWords {
        at: at.text("a path")?,
        keep_bits,
        words: list,
    })
}

fn answer_example(node: &Node<'_>) -> Option<AnswerExample> {
    if !node.has_only("an example answer", &["in", "hex", "gives"]) {
        return None;
    }
    let bytes = match (node.get("hex"), node.get("in")) {
        (Some(at), None) => Ok(bytes(&at)?),
        (None, Some(at)) => Err(at.text("an answer")?),
        _ => {
            node.wrong("an example is either text (`in`) or bytes (`hex`)");
            return None;
        }
    };
    let Some(list) = node.get("gives") else {
        node.wrong("an example says what is read from it: `gives` is missing");
        return None;
    };
    let mut gives = Vec::new();
    for (field, at) in list.pairs("`gives`") {
        let value = at.seen("a value")?;
        // A MAC written in another spelling would never be equal.
        let value = match value.as_str() {
            Some(text) if field.ends_with(".mac") => mac(text).map_or(value.clone(), Into::into),
            _ => value,
        };
        gives.push((field, value));
    }
    Some(AnswerExample { bytes, gives })
}

fn web_question(parts: &mut Parts, node: &Node<'_>, from: From<'_>) {
    let clean = node.has_only(
        "a question",
        &[
            "id", "for", "get", "post", "body", "form", "fields", "from", "note",
        ],
    );
    if !clean {
        return;
    }
    let Some(question) = read_web_question(parts, node, from) else {
        return;
    };
    if parts.questions.iter().any(|known| known.id == question.id) {
        node.wrong(format!("there is already a question `{}`", question.id));
        return;
    }
    parts.questions.push(Arc::new(question));
}

fn read_web_question(parts: &Parts, node: &Node<'_>, from: From<'_>) -> Option<WebQuestion> {
    let id = id_of(node, "a question")?;
    let Some(at) = node.get("for") else {
        node.wrong("a question is for one maker's firmware: `for` is missing");
        return None;
    };
    let maker = at.text("a maker")?;
    fixed(parts, &at, Question::Builder, &maker)?;
    let Some(at) = node.get("from") else {
        node.wrong("a question says where it was learnt: `from` is missing");
        return None;
    };
    let source = at.text("a source")?;
    parts.is_source(&at, &source).then_some(())?;
    let (post, at) = match (node.get("get"), node.get("post")) {
        (Some(at), None) => (false, at),
        (None, Some(at)) => (true, at),
        _ => {
            node.wrong("a question is either `get` or `post` to one path");
            return None;
        }
    };
    let path = at.text("a path")?;
    if let Err(why) = is_harmless_path(&path) {
        at.wrong(why);
        return None;
    }
    let body = match node.get("body") {
        Some(at) => {
            let body = at.text("a body")?;
            if let Some(why) = not_to_be_asked(&body) {
                at.wrong(why);
                return None;
            }
            if !post {
                at.wrong("only `post` has a body");
                return None;
            }
            Some(body)
        }
        None => None,
    };
    let mut fields = Vec::new();
    if let Some(list) = node.get("fields") {
        if node.get("form").and_then(|at| at.text("`form`")).as_deref() != Some("json") {
            node.wrong("fields are read from an answer in JSON: `form: json`");
            return None;
        }
        for (field, at) in list.pairs("`fields`") {
            if parts.is_field(&at, &field) {
                fields.push((field.clone(), take(&at, &field, false)?));
            }
        }
    }
    Some(WebQuestion {
        on: from.is_on(&id),
        id,
        maker,
        post,
        path,
        body,
        from: source,
        pack: from.pack().to_owned(),
        fields,
    })
}

/// A path on the device that is asked and on no other, without a login in it.
fn is_harmless_path(path: &str) -> Result<(), String> {
    if !path.starts_with('/')
        || path.starts_with("//")
        || path.contains("://")
        || path.contains('\\')
    {
        return Err("a question names a path and no host: it begins with one `/`".to_owned());
    }
    if path.len() > 512 {
        return Err("a path has at most 512 letters".to_owned());
    }
    let odd = path
        .chars()
        .find(|letter| !letter.is_ascii_graphic() || matches!(letter, '#' | '@'));
    if let Some(odd) = odd {
        return Err(format!("a path does not hold {odd:?}"));
    }
    if let Some(hidden) = hides_letters(path) {
        return Err(format!(
            "a path is written so that a person can read what is asked: `{hidden}` hides a letter"
        ));
    }
    // Behind the question mark only: `/Security/users` is a page and no login.
    if let Some((_, query)) = path.split_once('?')
        && let Some(why) = not_to_be_asked(query)
    {
        return Err(why);
    }
    Ok(())
}

/// The word by which a login would be passed along, if there is one.
fn carries_a_login(text: &str) -> Option<String> {
    const WORDS: &[&str] = &[
        "user",
        "username",
        "usr",
        "login",
        "loginuse",
        "loginpas",
        "account",
        "password",
        "passwd",
        "pass",
        "pwd",
        "psw",
        "passphrase",
        "userpwd",
        "auth",
        "authorization",
        "authentication",
        "credential",
        "credentials",
        "secret",
        "token",
        "apikey",
        "session",
        "sessionid",
        "cookie",
    ];
    text.split(|letter: char| !letter.is_ascii_alphanumeric())
        .map(str::to_ascii_lowercase)
        .find(|word| WORDS.contains(&word.as_str()))
}

/// What the other end reads otherwise than a person who looks a question over:
/// `%70`, `\u0070` and `&#112;` are all a `p`. Nothing a question needs has to
/// be written so, and a login could hide behind it.
fn hides_letters(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let hidden = bytes.iter().enumerate().find_map(|(at, _)| {
        let rest = &bytes[at..];
        match rest {
            [b'%', high, low, ..] => {
                let letter = *hex::decode([*high, *low]).ok()?.first()?;
                (letter.is_ascii_alphanumeric() || matches!(letter, b'%' | b'?'))
                    .then_some(&rest[..3])
            }
            [b'\\', b'u' | b'x', ..] => Some(&rest[..2]),
            [b'&', b'#', ..] => Some(&rest[..2]),
            _ => None,
        }
    })?;
    Some(String::from_utf8_lossy(hidden).into_owned())
}

/// Why this must not be sent to a device nobody chose a login for.
fn not_to_be_asked(text: &str) -> Option<String> {
    if let Some(word) = carries_a_login(text) {
        return Some(format!(
            "a question carries no login, and this one holds `{word}`"
        ));
    }
    hides_letters(text).map(|hidden| {
        format!("a question is written so that a person can read what is asked: `{hidden}` hides a letter")
    })
}

// ------------------------------------------------------------- whole devices

fn case(parts: &Parts, node: &Node<'_>) -> Option<Case> {
    if !node.has_only(
        "a whole device",
        &["name", "sees", "login", "expect", "note", "from"],
    ) {
        return None;
    }
    let Some(name) = node.get("name").and_then(|at| at.text("a name")) else {
        node.wrong("a whole device has a name: `name` is missing");
        return None;
    };
    let from = match node.get("from") {
        Some(at) => {
            let id = at.text("a source")?;
            parts.is_source(&at, &id).then_some(())?;
            Some(id)
        }
        None => None,
    };
    let Some(sees) = node.get("sees") else {
        node.wrong("a whole device says what is seen of it: `sees` is missing");
        return None;
    };
    let mut seen = Vec::new();
    for (field, at) in sees.pairs("`sees`") {
        if parts.is_field(&at, &field) {
            seen.push((field, at.seen("a value")?));
        }
    }
    let mut login = Vec::new();
    if let Some(list) = node.get("login") {
        for entry in list.one_or_more("`login`") {
            let field = entry.text("a field")?;
            if !seen.iter().any(|(name, _)| *name == field) {
                entry.wrong(format!("`{field}` is not among what is seen of it"));
            }
            login.push(field);
        }
    }
    let Some(list) = node.get("expect") else {
        node.wrong("a whole device says what must come out: `expect` is missing");
        return None;
    };
    let mut expect = Vec::new();
    let mut careful = None;
    for (key, at) in list.pairs("`expect`") {
        if key == "careful" {
            careful = Some(at.flag("`careful`")?);
            continue;
        }
        let Some(question) = Question::from_id(&key) else {
            at.wrong(format!("nobody asks for `{key}`"));
            continue;
        };
        expect.push((question, expected(&at, question)?));
    }
    Some(Case {
        name,
        from,
        sees: seen,
        login,
        expect,
        careful,
    })
}

/// `unknown`, or `[sure, camera]`, or `[likely, [camera, recorder]]`; for the
/// two that carry no word of certainty, the text alone.
fn expected(node: &Node<'_>, question: Question) -> Option<Expect> {
    if matches!(question, Question::Label | Question::PlaceTold) {
        return Some(Expect {
            word: Word::Unknown,
            values: vec![node.text("a text")?],
        });
    }
    if node.value.as_str() == Some(Word::Unknown.id()) {
        return Some(Expect {
            word: Word::Unknown,
            values: Vec::new(),
        });
    }
    let pair = node.entries("what must come out");
    let [word, value] = pair.as_slice() else {
        node.wrong("what must come out is `unknown` or a word and a value: `[sure, camera]`");
        return None;
    };
    let text = word.text("a word of certainty")?;
    let Some(certainty) = Word::from_id(&text).filter(|word| *word != Word::Unknown) else {
        word.wrong(format!(
            "`{text}` is no word of certainty: it is confirmed, sure, likely or possible"
        ));
        return None;
    };
    let mut values = value.texts("a value");
    if question == Question::Kind {
        for text in &values {
            kind(value, text)?;
        }
    }
    values.sort();
    Some(Expect {
        word: certainty,
        values,
    })
}
