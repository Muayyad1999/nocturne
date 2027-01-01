//! One rule: a trace somebody learnt, what it gives and how strong it is.
//!
//! A rule looks at one field with one test. It cannot compute, call or send
//! anything, so the worst a pack from elsewhere can do is to be wrong, and
//! its own examples find that out before it is used.

use std::collections::HashMap;
use std::sync::OnceLock;

use regex::{Regex, RegexBuilder};
use serde_json::Value;

use crate::identity::{Question, Strength};

/// How large one compiled pattern may grow. `(?:a{999}){999}` is thirteen
/// letters and would otherwise be a gigabyte. The longest pattern of the
/// bundled packs stays below a third of it.
const PATTERN_MAX: usize = 4 * 1024 * 1024;

/// The sizes a pattern is measured in: the library tells only whether one
/// stays below a limit.
const SIZES: &[usize] = &[16 * 1024, 64 * 1024, 256 * 1024, 1024 * 1024, PATTERN_MAX];

/// One rule of a pack.
#[derive(Debug)]
pub struct Rule {
    /// Its name: what it is switched off by, and what a reason names.
    pub id: String,
    /// The field it looks at.
    pub see: String,
    pub strength: Strength,
    /// Where it was learnt: the name of a source of the packs.
    pub from: String,
    pub note: Option<String>,
    /// On which device it was seen to be right. Nothing bundled has one yet.
    pub verified: Option<String>,
    pub(crate) test: Test,
    pub(crate) gives: Vec<Give>,
    pub(crate) careful: bool,
    /// Fields of the same thing which, when they hold one of these values,
    /// take the ground from under this rule.
    pub(crate) unless: Vec<(String, Vec<String>)>,
    pub(crate) matches: Vec<Example>,
    pub(crate) rejects: Vec<Value>,
    /// One of an imported collection, of which only the first that matches
    /// counts.
    pub(crate) first_only: bool,
}

/// An answer of a rule to one question.
#[derive(Debug, Clone)]
pub(crate) struct Give {
    pub question: Question,
    pub answer: Answer,
}

#[derive(Debug, Clone)]
pub(crate) enum Answer {
    /// What the table says for the value seen.
    Table,
    /// One of these.
    OneOf(Vec<Template>),
}

/// An answer's text, with places to fill in: `${model}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Template(Vec<Part>);

#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    Text(String),
    Name(String),
}

/// A value that must match, and what must come out for it.
#[derive(Debug)]
pub(crate) struct Example {
    pub value: Value,
    pub gives: Vec<(Question, Vec<String>)>,
}

/// The one test of a rule. Each is applied to every entry of a list.
#[derive(Debug)]
pub(crate) enum Test {
    /// `is`, `in`, `contains` and `any`: the whole text is one of these.
    Whole { texts: Vec<String>, any_case: bool },
    /// `table`: the whole text is a row of it.
    Table {
        rows: HashMap<String, Vec<String>>,
        any_case: bool,
    },
    /// `has`.
    Has { text: String, any_case: bool },
    /// `re`.
    Pattern(Pattern),
    /// `line`: the same on every line.
    Line(Pattern),
    /// `re_table`: the first row whose pattern matches.
    PatternTable(Vec<(Pattern, Vec<String>)>),
    /// `min` and `max`.
    Range { min: Option<f64>, max: Option<f64> },
    /// `under`: an object number below one of these, arc by arc.
    Under(Vec<Vec<String>>),
}

/// What a test found.
#[derive(Debug, Default, Clone)]
pub(crate) struct Hit {
    /// The named groups of the pattern.
    groups: Vec<(String, String)>,
    /// What the table says.
    table: Vec<String>,
    /// The part of the value that counts, for the reason.
    pub shown: String,
}

/// A pattern, compiled when it is first needed: of three thousand bundled ones
/// a network needs a few dozen.
#[derive(Clone, Debug)]
pub(crate) struct Pattern {
    pub text: String,
    pub any_case: bool,
    compiled: OnceLock<Option<Regex>>,
}

impl Pattern {
    pub fn new(text: &str, any_case: bool) -> Pattern {
        Pattern {
            text: text.to_owned(),
            any_case,
            compiled: OnceLock::new(),
        }
    }

    /// Compiles it and says what is wrong with it, or how much memory it takes
    /// at most.
    pub fn check(&self) -> Result<usize, String> {
        for size in SIZES {
            match self.build(*size) {
                Ok(_) => return Ok(*size),
                Err(regex::Error::CompiledTooBig(_)) => {}
                Err(_) => break,
            }
        }
        self.compile().map(|_| PATTERN_MAX)
    }

    fn build(&self, limit: usize) -> Result<Regex, regex::Error> {
        RegexBuilder::new(&self.text)
            .case_insensitive(self.any_case)
            .size_limit(limit)
            .build()
    }

    fn compile(&self) -> Result<Regex, String> {
        self.build(PATTERN_MAX).map_err(|error| match error {
            regex::Error::CompiledTooBig(_) => "it would grow too large".to_owned(),
            other => {
                // The reader draws the pattern with a mark below it; its
                // last line is the sentence.
                let text = other.to_string();
                let last = text.lines().last().unwrap_or_default();
                last.trim().trim_start_matches("error: ").to_owned()
            }
        })
    }

    /// Ready for use. A pattern that does not compile never gets past the
    /// loading of its pack.
    pub fn regex(&self) -> Option<&Regex> {
        self.compiled.get_or_init(|| self.compile().ok()).as_ref()
    }

    pub fn is_match(&self, text: &str) -> bool {
        self.regex().is_some_and(|regex| regex.is_match(text))
    }

    fn hit(&self, text: &str) -> Option<Hit> {
        let regex = self.regex()?;
        let found = regex.captures(text)?;
        let groups = regex
            .capture_names()
            .flatten()
            .map(|name| {
                let text = found.name(name).map_or("", |group| group.as_str());
                (name.to_owned(), text.trim().to_owned())
            })
            .collect();
        Some(Hit {
            groups,
            table: Vec::new(),
            shown: text.to_owned(),
        })
    }
}

impl Test {
    pub fn compile(&self) {
        match self {
            Test::Pattern(pattern) | Test::Line(pattern) => {
                pattern.regex();
            }
            Test::PatternTable(rows) => {
                for (pattern, _) in rows {
                    pattern.regex();
                }
            }
            _ => {}
        }
    }

    /// Whether this one text passes, and what was found in it.
    pub fn on(&self, text: &str) -> Option<Hit> {
        let shown = |shown: &str| Hit {
            shown: shown.to_owned(),
            ..Hit::default()
        };
        match self {
            Test::Whole { texts, any_case } => texts
                .iter()
                .any(|wanted| same(wanted, text, *any_case))
                .then(|| shown(text)),
            Test::Table { rows, any_case } => {
                let row = if *any_case {
                    rows.get(&text.to_lowercase())
                } else {
                    rows.get(text)
                }?;
                Some(Hit {
                    table: row.clone(),
                    ..shown(text)
                })
            }
            Test::Has {
                text: wanted,
                any_case,
            } => {
                let found = if *any_case {
                    text.to_lowercase().contains(&wanted.to_lowercase())
                } else {
                    text.contains(wanted.as_str())
                };
                // Of a page of text the words that count, not the page.
                found.then(|| shown(wanted))
            }
            Test::Pattern(pattern) => pattern.hit(text),
            Test::Line(pattern) => text
                .split('\n')
                .map(|line| line.trim_end_matches(['\r', ' ']))
                .find_map(|line| pattern.hit(line)),
            Test::PatternTable(rows) => {
                let (_, row) = rows.iter().find(|(pattern, _)| pattern.is_match(text))?;
                Some(Hit {
                    table: row.clone(),
                    ..shown(text)
                })
            }
            Test::Range { min, max } => {
                let number: f64 = text.trim().parse().ok()?;
                let inside =
                    min.is_none_or(|min| number >= min) && max.is_none_or(|max| number <= max);
                inside.then(|| shown(text))
            }
            Test::Under(numbers) => numbers
                .iter()
                .any(|above| is_under(text, above))
                .then(|| shown(text)),
        }
    }

    /// The pattern whose named groups an answer may use.
    pub fn groups(&self) -> Vec<String> {
        let (Test::Pattern(pattern) | Test::Line(pattern)) = self else {
            return Vec::new();
        };
        group_names(&pattern.text)
    }

    /// Every answer its table can give.
    pub fn rows(&self) -> Vec<&Vec<String>> {
        match self {
            Test::Table { rows, .. } => rows.values().collect(),
            Test::PatternTable(rows) => rows.iter().map(|(_, row)| row).collect(),
            _ => Vec::new(),
        }
    }
}

/// The names of the groups of a pattern that compiles, read off its text:
/// compiling it for that is most of the work of loading a pack.
fn group_names(pattern: &str) -> Vec<String> {
    let (mut escaped, mut class) = (false, false);
    let mut names = Vec::new();
    for (at, letter) in pattern.char_indices() {
        match letter {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '[' => class = true,
            ']' => class = false,
            '(' if !class => {
                let rest = &pattern[at + 1..];
                let name = rest.strip_prefix("?P<").or(rest.strip_prefix("?<"));
                if let Some((name, _)) = name.and_then(|name| name.split_once('>')) {
                    names.push(name.to_owned());
                }
            }
            _ => {}
        }
    }
    names
}

fn same(wanted: &str, text: &str, any_case: bool) -> bool {
    if any_case {
        wanted.to_lowercase() == text.to_lowercase()
    } else {
        wanted == text
    }
}

/// The arcs of an object number: `1.3.6.1.4.1.9.1.516`, with or without the
/// dot some agents write in front.
pub(crate) fn arcs(number: &str) -> Vec<String> {
    let arcs: Vec<String> = number
        .trim()
        .trim_start_matches('.')
        .split('.')
        .map(str::to_owned)
        .collect();
    let numbers = arcs
        .iter()
        .all(|arc| !arc.is_empty() && arc.bytes().all(|byte| byte.is_ascii_digit()));
    if numbers { arcs } else { Vec::new() }
}

/// Whether a number stands under another, arc by arc: `…4.1.99.1` is not
/// under `…4.1.9`, though it begins with the same letters.
pub(crate) fn is_under(number: &str, above: &[String]) -> bool {
    !above.is_empty() && arcs(number).starts_with(above)
}

impl Template {
    /// Reads `${name}` places. An opening without its end is a mistake.
    pub fn read(text: &str) -> Result<Template, String> {
        let mut parts = Vec::new();
        let mut rest = text;
        while let Some(at) = rest.find("${") {
            let (before, open) = rest.split_at(at);
            let Some(end) = open.find('}') else {
                return Err(format!("`{open}` opens a place and does not close it"));
            };
            let name = &open[2..end];
            if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return Err(format!("`{}` is no name", &open[..=end]));
            }
            if !before.is_empty() {
                parts.push(Part::Text(before.to_owned()));
            }
            parts.push(Part::Name(name.to_owned()));
            rest = &open[end + 1..];
        }
        if !rest.is_empty() {
            parts.push(Part::Text(rest.to_owned()));
        }
        Ok(Template(parts))
    }

    /// The names it needs.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.iter().filter_map(|part| match part {
            Part::Name(name) => Some(name.as_str()),
            Part::Text(_) => None,
        })
    }

    /// Its text, when it has no place to fill in.
    pub fn fixed(&self) -> Option<&str> {
        match self.0.as_slice() {
            [Part::Text(text)] => Some(text),
            [] => Some(""),
            _ => None,
        }
    }

    fn fill(&self, hit: &Hit) -> String {
        let mut text = String::new();
        for part in &self.0 {
            match part {
                Part::Text(fixed) => text.push_str(fixed),
                Part::Name(name) => text.push_str(hit.group(name)),
            }
        }
        text.trim().to_owned()
    }
}

impl Hit {
    /// What a named group matched. `group` is the name of the first one that
    /// matched anything, for patterns that list makers side by side.
    fn group(&self, name: &str) -> &str {
        if name == "group" {
            return self
                .groups
                .iter()
                .find(|(_, text)| !text.is_empty())
                .map_or("", |(name, _)| name);
        }
        self.groups
            .iter()
            .find(|(group, _)| group == name)
            .map_or("", |(_, text)| text)
    }
}

impl Give {
    /// The answers for what was found, empty ones left out.
    pub fn fill(&self, hit: &Hit) -> Vec<String> {
        match &self.answer {
            Answer::Table => hit.table.clone(),
            Answer::OneOf(templates) => templates
                .iter()
                .map(|template| template.fill(hit))
                .filter(|text| !text.is_empty())
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn re(text: &str) -> Test {
        Test::Pattern(Pattern::new(text, false))
    }

    #[test]
    fn an_object_number_is_compared_arc_by_arc() {
        let cisco = Test::Under(vec![arcs("1.3.6.1.4.1.9")]);
        assert!(cisco.on("1.3.6.1.4.1.9.1.516").is_some());
        assert!(
            cisco.on(".1.3.6.1.4.1.9.1.516").is_some(),
            "with a dot in front"
        );
        assert!(cisco.on("1.3.6.1.4.1.9").is_some());
        assert!(cisco.on("1.3.6.1.4.1.99.1").is_none());
        assert!(cisco.on("1.3.6.1.4.1").is_none());
        assert!(cisco.on("iso.3.6.1.4.1.9").is_none());
    }

    #[test]
    fn a_range_takes_its_ends_and_no_letters() {
        let range = Test::Range {
            min: Some(10.0),
            max: Some(20.0),
        };
        for inside in ["10", "20", "15.5"] {
            assert!(range.on(inside).is_some(), "{inside}");
        }
        for outside in ["9", "21", "abc", "", "15 W"] {
            assert!(range.on(outside).is_none(), "{outside}");
        }
        let open = Test::Range {
            min: Some(10.0),
            max: None,
        };
        assert!(open.on("4000").is_some());
    }

    #[test]
    fn a_line_is_looked_at_by_itself_and_without_what_ends_it() {
        let line = Test::Line(Pattern::new("^a=x:DH$", false));
        assert!(line.on("v=0\r\na=x:DH \r\nm=video").is_some());
        assert!(line.on("v=0\na=x:DHX").is_none());
        assert_eq!(line.on("v=0\na=x:DH\nm=video").unwrap().shown, "a=x:DH");
    }

    #[test]
    fn letters_count_unless_the_rule_says_they_do_not() {
        let strict = Test::Whole {
            texts: vec!["WEB SERVICE".into()],
            any_case: false,
        };
        assert!(strict.on("Web Service").is_none());
        let loose = Test::Whole {
            texts: vec!["WEB SERVICE".into()],
            any_case: true,
        };
        assert!(loose.on("Web Service").is_some());
        let has = |any_case| Test::Has {
            text: "www.UI.com".into(),
            any_case,
        };
        assert!(has(false).on("Media Server (www.ui.com)").is_none());
        let found = has(true).on("Media Server (www.ui.com)").unwrap();
        assert_eq!(found.shown, "www.UI.com");
        let row = Test::Table {
            rows: HashMap::from([("ipc".to_owned(), vec!["camera".to_owned()])]),
            any_case: true,
        };
        assert_eq!(row.on("IPC").unwrap().table, ["camera"]);
        let pattern = Test::Pattern(Pattern::new("^abc", true));
        assert!(pattern.on("ABCD").is_some());
    }

    #[test]
    fn answers_are_filled_from_the_names_of_the_pattern() {
        let test = re("^(?:(?P<cisco>Cisco-)|(?P<h3c>Comware-))(?P<rest> \\S+ )?");
        let hit = test.on("Comware- 7.1 x").unwrap();
        let fill = |text: &str| Template::read(text).unwrap().fill(&hit);
        assert_eq!(fill("${group}"), "h3c");
        assert_eq!(fill("${rest}"), "7.1", "without the spaces round it");
        assert_eq!(fill("${cisco}"), "", "what did not match is nothing");
        assert_eq!(fill("v${rest}-${group}"), "v7.1-h3c");
        assert_eq!(fill("plain"), "plain");
        assert!(Template::read("${open").is_err());
        assert!(Template::read("${}").is_err());
        assert!(Template::read("${a b}").is_err());
    }

    #[test]
    fn a_pattern_that_would_grow_without_end_is_refused_in_a_moment() {
        let mistake = Pattern::new("(?:(?:a{999}){999}){999}", false).check();
        assert_eq!(mistake.unwrap_err(), "it would grow too large");
        let open = Pattern::new("^(abc", false).check().unwrap_err();
        assert_eq!(open, "unclosed group");
        let ahead = Pattern::new("a(?=b)", false).check().unwrap_err();
        assert!(ahead.contains("look-around"), "{ahead}");
    }
}
