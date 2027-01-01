//! The packs: makers, rules, finders and whole devices, all of them data.
//!
//! The bundled ones are the files of `data/`. A person's own, and one from
//! elsewhere, is laid over them ([`Packs::lay_over`], [`Shelf`]). A pack is
//! taken as a whole or not at all: when one line of it is wrong it is refused
//! with every mistake named, and what was in use before stays in use.
//!
//! | File | Holds |
//! |---|---|
//! | `fields.yaml` | which family a source counts in, how strong its plain statements are and what they answer; every field in plain words; values that say nothing |
//! | `sources.yaml` | where all of this was learnt, with its licence |
//! | `makers.yaml` | a maker's names, registered names and numbers, what it mostly makes, how it names its models |
//! | `rules/*.yaml` | the rules, by hand; `recog.yaml` is made by `examples/import_recog.rs` |
//! | `asks.yaml` | the makers' own questions |
//! | `cases/*.yaml` | whole devices, and what must come out |

mod check;
mod index;
mod read;
pub(crate) mod sheet;
mod shelf;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use serde::Serialize;
use serde_json::Value as Json;
use sha2::{Digest, Sha256};

use crate::finder::{Finder, WebQuestion};
use crate::identity::{Family, Identity, Question, Strength, Word};
use crate::kind::Kind;
use crate::observation::Observation;
use crate::rule::{Pattern, Rule};
pub(crate) use index::Found;
use index::Index;
use read::From;
pub use sheet::Mistake;
use sheet::{Node, Sheet};
pub use shelf::Shelf;

/// The largest pack that is read: twice the bundled collection.
pub const PACK_MAX: usize = 2 * 1024 * 1024;

/// The most rules one pack may hold.
pub const RULES_MAX: usize = 20_000;

/// How much memory the patterns of one pack may take together when all of
/// them are in use, in bytes. One alone is held small, and thousands of small
/// ones would still fill a machine. The bundled ones stay below a tenth.
pub const PATTERNS_MAX: usize = 512 * 1024 * 1024;

/// The bundled files, by the names they have in `data/`.
const BUNDLED: &[(&str, &str)] = &[
    ("fields.yaml", include_str!("../../data/fields.yaml")),
    ("sources.yaml", include_str!("../../data/sources.yaml")),
    ("makers.yaml", include_str!("../../data/makers.yaml")),
    ("asks.yaml", include_str!("../../data/asks.yaml")),
    (
        "rules/cameras.yaml",
        include_str!("../../data/rules/cameras.yaml"),
    ),
    (
        "rules/things.yaml",
        include_str!("../../data/rules/things.yaml"),
    ),
    (
        "rules/recog.yaml",
        include_str!("../../data/rules/recog.yaml"),
    ),
    (
        "cases/plan.yaml",
        include_str!("../../data/cases/plan.yaml"),
    ),
    (
        "cases/published.yaml",
        include_str!("../../data/cases/published.yaml"),
    ),
];

/// The licences of the projects something was taken from, word for word: they
/// all ask that their text goes with it.
const LICENCES: &[(&str, &str)] = &[
    ("retina", include_str!("../../data/licences/retina.txt")),
    ("go2rtc", include_str!("../../data/licences/go2rtc.txt")),
    ("recog", include_str!("../../data/licences/recog.txt")),
    ("nuclei", include_str!("../../data/licences/nuclei.txt")),
    ("ha", include_str!("../../data/licences/ha.txt")),
    ("unifi", include_str!("../../data/licences/unifi.txt")),
];

/// Packs that were read, checked and are ready for use.
#[derive(Clone)]
pub struct Packs {
    parts: Parts,
    index: Index,
    /// Names of rules a person switched off.
    off: HashSet<String>,
    version: String,
}

/// Which packs these are, and not what stands in them: that is eight megabytes
/// of text in the message of a failed test, or in a log.
impl fmt::Debug for Packs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Packs")
            .field("version", &self.version)
            .field("makers", &self.parts.makers.len())
            .field("rules", &self.parts.rules.len())
            .field("off", &self.off)
            .finish_non_exhaustive()
    }
}

/// Everything that stands in the packs.
#[derive(Clone, Debug, Default)]
pub(crate) struct Parts {
    /// Every field there is, and what it says in plain words.
    pub words: BTreeMap<String, String>,
    /// Fields whose text is tried against the rules of another field when none
    /// of their own knows it.
    pub reads_like: BTreeMap<String, String>,
    pub from: HashMap<String, FieldSource>,
    /// Values that say nothing, by the question they do not answer.
    pub nothing: HashMap<Question, HashSet<String>>,
    pub sources: Vec<Source>,
    pub makers: Vec<Arc<Maker>>,
    pub rules: Vec<Arc<Rule>>,
    pub rule_names: HashSet<String>,
    pub finders: Vec<Arc<Finder>>,
    pub questions: Vec<Arc<WebQuestion>>,
    pub cases: Vec<Arc<Case>>,
}

/// How the fields of one source count: `onvif` for `onvif.model`.
#[derive(Clone, Debug)]
pub(crate) struct FieldSource {
    /// What a person calls it: "its page", "the open camera standard (ONVIF)".
    pub called: String,
    pub family: Family,
    /// How strong a plain statement of it is; `None` when only rules read it.
    pub strength: Option<Strength>,
    /// The same when it was asked with a login.
    pub login: Option<Strength>,
    /// Which of its fields answer a question as they stand.
    pub answers: HashMap<String, Question>,
    /// Where the maker's name stands until somebody gives the thing a name of
    /// its own: a name of a maker found there is the brand and no name.
    pub brand_in: HashSet<String>,
    /// What it says holds only while this other field of the same answer says
    /// `true`; else it is worth no more than the strength beside it.
    pub holds_while: Option<(String, Strength)>,
}

/// Where something in the packs was learnt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Source {
    pub id: String,
    pub mark: Mark,
    pub what: String,
    /// The licence of what was taken from it. Its text stands in
    /// `data/licences/`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub licence: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

/// What sort of source it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    /// The maker's published text.
    Doc,
    /// A standard.
    Std,
    /// Recorded answers of real devices, published by independent projects.
    Seen,
    /// Common knowledge, without a source at hand.
    Known,
    /// Our own idea, to be proven.
    Idea,
}

/// A maker, with everything it is known by.
#[derive(Clone, Debug)]
pub struct Maker {
    pub id: String,
    /// As a person writes it.
    pub name: String,
    /// The ways its devices spell it.
    pub says: Vec<String>,
    /// The names its MAC blocks are registered under, whole.
    pub mac: Vec<String>,
    /// Its enterprise numbers.
    pub numbers: Vec<u64>,
    /// Object numbers its devices answer with although they belong to nobody,
    /// or to somebody else.
    pub(crate) arcs: Vec<Vec<String>>,
    /// What it makes above all. Never more than a habit: who makes cameras
    /// also makes recorders, switches and door stations.
    pub mostly: Vec<Kind>,
    pub(crate) models: Vec<ModelNames>,
    /// Whether what carries its name was also built by it.
    pub own: bool,
    /// It makes parts that others build in, so its MAC names nobody.
    pub module: bool,
    pub remark: Option<String>,
}

/// How a maker names its models.
#[derive(Clone, Debug)]
pub(crate) struct ModelNames {
    pub pattern: Pattern,
    pub kind: Vec<Kind>,
    /// Nobody else names them so, whatever label is on the box.
    pub only: bool,
    /// It says the kind also of a thing whose maker nobody knows. "S3008" is a
    /// recorder of one maker and a switch of another, so most do not.
    pub anywhere: bool,
    /// Models it is meant for.
    pub matches: Vec<String>,
}

/// A whole device: what is seen of it, and what must come out.
#[derive(Clone, Debug)]
pub(crate) struct Case {
    pub name: String,
    pub from: Option<String>,
    pub sees: Vec<(String, Json)>,
    /// Which of these were read after signing in.
    pub login: Vec<String>,
    pub expect: Vec<(Question, Expect)>,
    pub careful: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Expect {
    pub word: Word,
    pub values: Vec<String>,
}

/// A pack that is no part of the application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Own {
    /// What it is called where it is stored; its mistakes are told under this
    /// name.
    pub name: String,
    pub text: String,
    /// The finders and questions of it that a person switched on. All others
    /// of it stay off: a pack from elsewhere must not make Nocturne send
    /// anything nobody has looked at.
    pub asks_on: Vec<String>,
}

/// A pack that was not taken, and all that is wrong with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Refused {
    pub pack: String,
    pub mistakes: Vec<Mistake>,
    /// How many mistakes there are beyond those told.
    pub more: usize,
}

impl Refused {
    fn whole(pack: &str, says: String) -> Refused {
        Refused {
            pack: pack.to_owned(),
            mistakes: vec![Mistake {
                file: pack.to_owned(),
                line: None,
                says,
            }],
            more: 0,
        }
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the pack `{}` was not taken into use", self.pack)?;
        for mistake in &self.mistakes {
            write!(f, "\n{mistake}")?;
        }
        if self.more > 0 {
            write!(f, "\nand {} more", self.more)?;
        }
        Ok(())
    }
}

impl std::error::Error for Refused {}

/// Reads and checks the packs of a folder that is laid out as `data/` is:
/// every `.yaml` file in it and one folder down.
pub fn load(folder: &Path) -> Result<Packs, Refused> {
    let name = folder.display().to_string();
    let unreadable = |path: &Path, error: std::io::Error| {
        Refused::whole(&name, format!("{} cannot be read: {error}", path.display()))
    };
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    let mut folders = vec![(String::new(), folder.to_path_buf())];
    while let Some((above, here)) = folders.pop() {
        let entries = std::fs::read_dir(&here).map_err(|error| unreadable(&here, error))?;
        for entry in entries {
            let path = entry.map_err(|error| unreadable(&here, error))?.path();
            let Some(file) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let file = format!("{above}{file}");
            if path.is_dir() {
                if above.is_empty() {
                    folders.push((format!("{file}/"), path));
                }
            } else if file.ends_with(".yaml") {
                files.push((file, path));
            }
        }
    }
    // A folder gives its files in any order; the first rule of two that say
    // the same must be the same one on every machine.
    files.sort();
    if files.is_empty() {
        // The wrong folder, and not a pack with nothing in it: everything
        // would be unknown from here on, and nobody would be told why.
        let says = "it holds no pack: there is no `.yaml` file in it".to_owned();
        return Err(Refused::whole(&name, says));
    }
    let mut sheets = Vec::new();
    for (file, path) in files {
        let size = std::fs::metadata(&path)
            .map_err(|error| unreadable(&path, error))?
            .len();
        if size > PACK_MAX as u64 {
            return Err(Refused::whole(&name, too_large(&file, size)));
        }
        let text = std::fs::read_to_string(&path).map_err(|error| unreadable(&path, error))?;
        sheets.push(Sheet::new(&file, &text));
    }
    let packs = bundled(&name, &sheets)?;
    check::all(&packs, &sheets, &name, |source| {
        std::fs::read_to_string(folder.join(format!("licences/{source}.txt")))
            .is_ok_and(|text| !text.trim().is_empty())
    })?;
    Ok(packs)
}

fn too_large(file: &str, size: u64) -> String {
    format!("{file} has {size} bytes, and a pack has at most {PACK_MAX}")
}

/// Reads the sheets of a whole set of packs, without trying their examples.
fn bundled(name: &str, sheets: &[Sheet]) -> Result<Packs, Refused> {
    let mut parts = Parts::default();
    let trees = trees(name, sheets)?;
    read::all(&mut parts, sheets, &trees, From::Bundled);
    clean(name, sheets)?;
    let index = Index::new(&parts);
    Ok(Packs {
        version: version(
            sheets
                .iter()
                .map(|sheet| (sheet.file.as_str(), sheet.text.as_str())),
        ),
        parts,
        index,
        off: HashSet::new(),
    })
}

fn trees(name: &str, sheets: &[Sheet]) -> Result<Vec<serde_yaml_ng::Value>, Refused> {
    let mut trees = Vec::new();
    let mut mistakes = Vec::new();
    for sheet in sheets {
        match sheet.tree() {
            Ok(tree) => trees.push(tree),
            Err(mistake) => mistakes.push(mistake),
        }
    }
    if mistakes.is_empty() {
        Ok(trees)
    } else {
        Err(Refused {
            pack: name.to_owned(),
            mistakes,
            more: 0,
        })
    }
}

/// Every mistake noted on the sheets so far, as the reason to refuse them.
fn clean(name: &str, sheets: &[Sheet]) -> Result<(), Refused> {
    if sheets.iter().all(Sheet::is_clean) {
        return Ok(());
    }
    let mut mistakes = Vec::new();
    let mut more = 0;
    for sheet in sheets {
        let (told, untold) = sheet.mistakes();
        mistakes.extend(told);
        more += untold;
    }
    Err(Refused {
        pack: name.to_owned(),
        mistakes,
        more,
    })
}

/// Twelve letters that change when anything in the packs does. It is kept with
/// every conclusion, so that a new pack is known to be one.
fn version<'a>(texts: impl Iterator<Item = (&'a str, &'a str)>) -> String {
    let mut hash = Sha256::new();
    for (name, text) in texts {
        for part in [name, text] {
            hash.update((part.len() as u64).to_le_bytes());
            hash.update(part.as_bytes());
        }
    }
    hex::encode(&hash.finalize()[..6])
}

static BUILT_IN: LazyLock<Arc<Packs>> = LazyLock::new(|| {
    let sheets: Vec<Sheet> = BUNDLED
        .iter()
        .map(|(file, text)| Sheet::proven(file, text))
        .collect();
    // They are part of the program and a test reads them, so there is no
    // machine on which this fails and the tests passed.
    Arc::new(bundled("bundled", &sheets).unwrap_or_else(|refused| panic!("{refused}")))
});

impl Packs {
    /// The packs that come with the application, read once. Their examples
    /// are not tried here: the tests of this crate do that, and nothing can
    /// change them afterwards.
    pub fn built_in() -> Arc<Packs> {
        Arc::clone(&BUILT_IN)
    }

    /// These packs with a person's own laid over them: checked against its own
    /// examples, against what is there already, and against every whole device
    /// known. Refused as a whole when anything is wrong; `self` stays as it is
    /// either way.
    pub fn lay_over(&self, own: &Own) -> Result<Packs, Refused> {
        if own.text.len() > PACK_MAX {
            let size = own.text.len() as u64;
            return Err(Refused::whole(&own.name, too_large(&own.name, size)));
        }
        let sheets = [Sheet::new(&own.name, &own.text)];
        let trees = trees(&own.name, &sheets)?;
        let mut parts = self.parts.clone();
        let already = parts.rules.len();
        let from = From::Own {
            name: &own.name,
            asks_on: &own.asks_on,
        };
        read::all(&mut parts, &sheets, &trees, from);
        let top = Node::top(&sheets[0], &trees[0]);
        let mut off = self.off.clone();
        if let Some(list) = top.get("off") {
            for entry in list.one_or_more("`off`") {
                let Some(id) = entry.text("the name of a rule") else {
                    continue;
                };
                if self.parts.rule_names.contains(&id) {
                    off.insert(id);
                } else {
                    entry.wrong(format!("there is no rule `{id}` to switch off"));
                }
            }
        }
        clean(&own.name, &sheets)?;
        let index = self.index.with(&parts, already);
        // The whole devices of the application are tried with every rule on:
        // that a rule was switched off is no mistake of a pack.
        let packs = Packs {
            version: version(
                [
                    ("", self.version.as_str()),
                    (own.name.as_str(), sheets[0].text.as_str()),
                ]
                .into_iter(),
            ),
            parts,
            index,
            off: HashSet::new(),
        };
        check::own(&packs, self, &sheets[0], &trees[0], already)?;
        Ok(Packs { off, ..packs })
    }

    /// Works every pattern out now, so that the first thing that is looked at
    /// waits for none of them. For a thread of its own when the application
    /// starts: it takes as long as the first few answers would, and who asks
    /// for an answer meanwhile gets it.
    pub fn compile(&self) {
        self.index.compile();
    }

    /// Whether nothing is left to work out when a thing is looked at.
    pub fn is_compiled(&self) -> bool {
        self.index.is_compiled()
    }

    /// Changes when anything in the packs does.
    pub fn version(&self) -> &str {
        &self.version
    }

    /// What this is, worked out from everything seen of it. `now` is the
    /// caller's clock, in the same milliseconds as the observations.
    pub fn identify(&self, seen: &[Observation], now: i64) -> Identity {
        crate::certainty::identify(self, seen, now)
    }

    pub fn makers(&self) -> impl Iterator<Item = &Maker> {
        self.parts.makers.iter().map(Arc::as_ref)
    }

    /// The maker with this id.
    pub fn maker(&self, id: &str) -> Option<&Maker> {
        self.index
            .maker(id)
            .map(|at| self.parts.makers[at].as_ref())
    }

    /// The maker a device or a person means by this name, in any of its
    /// spellings.
    pub fn maker_of(&self, name: &str) -> Option<&Maker> {
        self.index
            .spelled(name)
            .map(|at| self.parts.makers[at].as_ref())
    }

    /// An answer as a person reads it: "door station" for `intercom`, "HP" for
    /// `hp`. What the packs do not know stands as it was said.
    pub fn name_of<'a>(&'a self, question: Question, answer: &'a str) -> &'a str {
        match question {
            Question::Kind => Kind::from_id(answer).map_or(answer, |kind| kind.name()),
            Question::Brand | Question::Builder => {
                self.maker(answer).map_or(answer, |maker| &maker.name)
            }
            _ => answer,
        }
    }

    pub fn finders(&self) -> impl Iterator<Item = &Finder> {
        self.parts.finders.iter().map(Arc::as_ref)
    }

    pub fn finder(&self, id: &str) -> Option<&Finder> {
        self.finders().find(|finder| finder.id == id)
    }

    /// The questions that go to one device over its web port.
    pub fn questions(&self) -> impl Iterator<Item = &WebQuestion> {
        self.parts.questions.iter().map(Arc::as_ref)
    }

    pub fn question(&self, id: &str) -> Option<&WebQuestion> {
        self.questions().find(|question| question.id == id)
    }

    pub fn rules(&self) -> impl Iterator<Item = &Rule> {
        self.parts.rules.iter().map(Arc::as_ref)
    }

    /// Whether a rule counts, or was switched off here.
    pub fn is_on(&self, rule: &str) -> bool {
        self.parts.rule_names.contains(rule) && !self.off.contains(rule)
    }

    pub fn sources(&self) -> &[Source] {
        &self.parts.sources
    }

    /// The text of the licence of a bundled source, for the page of licences.
    pub fn licence_text(&self, source: &str) -> Option<&'static str> {
        LICENCES
            .iter()
            .find(|(id, _)| *id == source)
            .map(|(_, text)| *text)
    }

    /// Every field there is.
    pub fn fields(&self) -> impl Iterator<Item = &str> {
        self.parts.words.keys().map(String::as_str)
    }

    pub(crate) fn parts(&self) -> &Parts {
        &self.parts
    }

    pub(crate) fn index(&self) -> &Index {
        &self.index
    }

    /// Whether anything of this field's family can answer a question at all.
    pub(crate) fn could_answer(&self, field: &str, question: Question) -> bool {
        let source = field.split('.').next().unwrap_or_default();
        self.parts
            .from
            .get(source)
            .is_some_and(|source| self.index.could_answer(source.family, question))
    }

    /// The rules that match one text of a field, in the order of the packs.
    pub(crate) fn matching(&self, field: &str, text: &str) -> Vec<Found<'_>> {
        let mut found = self.index.matching(field, text, &self.off);
        // Its own rules know better: a telephone exchange has the name of its
        // maker's telephones and is none.
        if found.is_empty()
            && let Some(like) = self.parts.reads_like.get(field)
        {
            found = self.index.matching(like, text, &self.off);
        }
        found
    }
}

impl fmt::Display for Case {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the device “{}”", self.name)?;
        match &self.from {
            Some(from) => write!(f, " (from {from})"),
            None => Ok(()),
        }
    }
}

impl Case {
    /// Its evidence as observations, each source over a way of its own.
    pub fn seen(&self) -> Vec<Observation> {
        self.sees
            .iter()
            .map(|(field, value)| {
                let source = field.split('.').next().unwrap_or_default();
                let seen = Observation::value(field, value.clone(), 0, source);
                if self.login.contains(field) {
                    seen.signed_in("a login")
                } else {
                    seen
                }
            })
            .collect()
    }
}
