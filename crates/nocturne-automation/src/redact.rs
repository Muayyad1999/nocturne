//! What a device answered, without the secrets in it.
//!
//! `show running-config` is a read like any other, so a run of commands holds
//! whole configurations, and so do the steps of a playbook and the lines
//! Ansible prints. They are kept the way `nocturne-config` keeps a
//! configuration: as the device wrote them, in the database, and with every
//! password, key and community replaced when they are *read*. So what an
//! earlier version stored is hidden like what is stored today, a better rule
//! hides better in old runs as well, and nothing rewrites a record.
//!
//! One [`Hidden`] serves one answer. The same value is the same
//! `<secret:N>` all through it, which is how a comparison still sees that
//! a password changed while showing neither. Whoever may see a configuration
//! in clear may see this in clear, asked for in the same way
//! (`redact: false`) and written to the audit trail under the same name.
//!
//! What is written down for good, and read by everybody, is another matter: a
//! job's title and log, the error a schedule remembers, the name by which a
//! busy device says who holds it. There is no way to ask for those in clear,
//! so they never hold the value ([`written_down`], [`Spoken`]).

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{Arc, LazyLock};

use nocturne_ai::Redactor;
use nocturne_ai::redact::{begins_key, ends_key};
use nocturne_app::error::{AppError, AppResult};
use nocturne_app::jobs::Job;
use nocturne_app::{App, inventory, profiles};
use nocturne_drivers::profile::Registry;
use parking_lot::Mutex;
use regex::{Regex, RegexBuilder};
use serde_json::{Value, json};

use crate::model::{DeviceResult, Run};
use crate::runner::known_platform;

/// What stands for a secret in a text that is kept. It has no number: the
/// numbers of two texts have nothing to do with each other.
pub const HIDDEN: &str = "<hidden>";

static PLACEHOLDER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"<secret:\d+(?::weak)?>|<hidden>").expect("the placeholder's pattern compiles")
});

/// Names of columns whose value is a secret whatever it looks like.
static SECRET_COLUMN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:^|[_ .-])(?:password|passwd|passphrase|psk|secret|(?:encryption|auth|priv|private|pre-?shared|shared|secret|md5)[_ -]?key|(?:api|access|auth)[_ -]?token|(?:get|set|trap|snmp|ro|rw)[_ -]?community)$|^key$",
    )
    .expect("the columns' pattern compiles")
});

/// A name the engine may know as that of a field with a secret. Which ones it
/// does is its to say (`Redactor::redact_field`); this only saves asking it
/// about every cell of every table.
static MAY_NAME_A_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)pass|secret|psk|communi|key").expect("the names' pattern compiles")
});

/// A column that is an SNMP community's name or a BGP route's communities,
/// which are numbers and a few fixed words.
static COMMUNITY_COLUMN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^community$").expect("the column's pattern compiles"));
static OF_A_ROUTE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:(?:\S+:)?\d+(?::\d+)*|internet|local-as|no-(?:advertise|export|peer)|graceful-shutdown|blackhole|none|additive|[\s,])+$",
    )
    .expect("the pattern of a route's communities compiles")
});

// ------------------------------------------------------------------- rules

/// The rules of the device types, compiled once for each set of types asked
/// for and kept until a device type is added or changed.
#[derive(Default)]
pub struct Rules {
    kept: Mutex<Option<Kept>>,
}

struct Kept {
    /// Held, so that another registry cannot come to lie at its address.
    of: Arc<Registry>,
    by_types: HashMap<Option<Vec<String>>, Redactor>,
}

impl Rules {
    /// The rules of these device types, or of every one there is.
    fn of(app: &App, types: Option<Vec<String>>) -> Redactor {
        let registry = profiles::registry(app);
        let state = app.state::<Rules>();
        let mut kept = state.kept.lock();
        let kept = match &mut *kept {
            Some(kept) if Arc::ptr_eq(&kept.of, &registry) => kept,
            stale => stale.insert(Kept {
                of: registry.clone(),
                by_types: HashMap::new(),
            }),
        };
        kept.by_types
            .entry(types)
            .or_insert_with_key(|types| {
                let mut patterns: Vec<&str> = Vec::new();
                for platform in registry.platforms().filter(|platform| {
                    types
                        .as_ref()
                        .is_none_or(|types| types.contains(&platform.profile.id))
                }) {
                    for pattern in &platform.profile.config.secrets {
                        if !patterns.contains(&pattern.as_str()) {
                            patterns.push(pattern);
                        }
                    }
                }
                Redactor::with_usable(&patterns)
            })
            .anew()
    }
}

// -------------------------------------------------------------- one answer

/// Hides what one answer holds.
pub struct Hidden {
    redactor: Redactor,
}

impl Hidden {
    /// With the rules of every device type, for what belongs to no one device.
    pub fn everywhere(app: &App) -> Hidden {
        Hidden {
            redactor: Rules::of(app, None),
        }
    }

    /// With the rules of the types these devices were when they answered and of
    /// those they are now: a switch that was first taken for another make
    /// answered as what it is, and the run was read by what it was taken for.
    /// A result that does not say what its device was (an earlier version
    /// stored it), or names a type that is gone, may be of any: then it is
    /// every rule there is.
    pub fn for_results(app: &App, results: &[DeviceResult]) -> Hidden {
        let registry = profiles::registry(app);
        let mut types: Vec<String> = Vec::new();
        for result in results {
            let Some(then) = &result.device_type else {
                return Hidden::everywhere(app);
            };
            if registry.get(then).is_none() {
                return Hidden::everywhere(app);
            }
            // A device that is no longer in the inventory is what it was.
            let now = inventory::get(app, &result.device_id)
                .ok()
                .and_then(|device| known_platform(app, &device))
                .map(|platform| platform.profile.id.clone());
            for id in std::iter::once(then.clone()).chain(now) {
                if !types.contains(&id) {
                    types.push(id);
                }
            }
        }
        if types.is_empty() {
            return Hidden::everywhere(app);
        }
        types.sort();
        Hidden {
            redactor: Rules::of(app, Some(types)),
        }
    }

    /// How many different values have been hidden so far.
    pub fn count(&self) -> usize {
        self.redactor.export().entries.len()
    }

    /// What a device printed: as many lines as before, so that a line's number
    /// means the same line whether its secrets are shown or not.
    fn printed(&self, text: &mut String) {
        if !text.is_empty() {
            *text = self.redactor.redact_line_for_line(text);
        }
    }

    /// A sentence of ours that may quote a command or an answer.
    ///
    /// What it quotes is read by itself first. Read as a part of the sentence,
    /// a password that runs to the end of its line would take the rest of the
    /// sentence with it.
    pub fn said(&self, text: &str) -> String {
        let quoted: Vec<String> = text
            .split('`')
            .map(|piece| {
                let commands: Vec<String> = piece
                    .split("; ")
                    .map(|command| self.redactor.redact(command))
                    .collect();
                commands.join("; ")
            })
            .collect();
        self.redactor.redact(&quoted.join("`"))
    }

    /// The head of a run, when its results are not at hand: its name is usually
    /// its commands.
    pub fn run(&self, run: &mut Run) {
        run.name = self.said(&run.name);
        for command in &mut run.commands {
            *command = self.redactor.redact(command);
        }
    }

    /// A run with its results.
    ///
    /// The head is read first, so that its values have the numbers they have
    /// in every other answer about this run, and once more at the end: that
    /// `… | include Cedar-88` names a community only the answer shows.
    pub fn whole(&self, run: &mut Run, results: &mut [DeviceResult]) {
        self.run(run);
        let of_all = self.results(results);
        for text in std::iter::once(&mut run.name).chain(&mut run.commands) {
            self.without(text, &of_all);
        }
    }

    /// Every text of these results. Answers what their outputs turned out to
    /// hold.
    ///
    /// The outputs come first: beside `snmp-server community` a word is a
    /// community, and only by having read it there is it known in a column of
    /// a table and in the middle of an error.
    fn results(&self, results: &mut [DeviceResult]) -> OfAll {
        for result in results.iter_mut() {
            for output in outputs(result) {
                self.printed(&mut output.output);
            }
        }
        // Taken once: a run over the whole network has thousands.
        let table: HashMap<u32, String> = self.redactor.export().entries.into_iter().collect();
        let of_each: Vec<Known> = results
            .iter()
            .map(|result| Known::from(&table, result))
            .collect();
        let of_all = OfAll::from(&of_each);
        for (result, known) in results.iter_mut().zip(&of_each) {
            self.rest_of(result, known, &of_all);
        }
        of_all
    }

    fn rest_of(&self, result: &mut DeviceResult, known: &Known, of_all: &OfAll) {
        for output in outputs(result) {
            of_all.marks.replace(&mut output.output);
            // A command reads the same on every device it was sent to and in
            // the head of the run, or nobody could ask for its comparison.
            output.command = self.redactor.redact(&output.command);
            self.without(&mut output.command, of_all);
            if let Some(error) = &mut output.error {
                self.told(error, known, of_all);
            }
            for row in output.parsed.iter_mut().flatten() {
                self.row(None, row, known, of_all);
            }
        }
        for text in [&mut result.error, &mut result.reason]
            .into_iter()
            .flatten()
        {
            self.told(text, known, of_all);
        }
        for step in &mut result.steps {
            self.told(&mut step.name, known, of_all);
            self.told(&mut step.detail, known, of_all);
        }
    }

    fn told(&self, text: &mut String, known: &Known, of_all: &OfAll) {
        if text.is_empty() {
            return;
        }
        let mut told = self.said(text);
        of_all.marks.replace(&mut told);
        *text = self.without_words(told, &known.in_sentences);
    }

    /// `text` without anything any output of the run turned out to hold.
    fn without(&self, text: &mut String, of_all: &OfAll) {
        *text = self.without_words(std::mem::take(text), &of_all.in_sentences);
    }

    fn without_words(&self, mut text: String, words: &[String]) -> String {
        for value in words {
            if text.contains(value.as_str()) {
                text = self.redactor.redact_value(&text, value);
            }
        }
        text
    }

    /// One value of a parsed table, in the column `column`.
    fn row(&self, column: Option<&str>, value: &mut Value, known: &Known, of_all: &OfAll) {
        match value {
            Value::String(text) => {
                if let Some(hidden) = self.cell(column, text, known, of_all) {
                    *text = hidden;
                }
            }
            Value::Array(items) => {
                for item in items {
                    self.row(column, item, known, of_all);
                }
            }
            Value::Object(map) => {
                for (column, item) in map.iter_mut() {
                    self.row(Some(column), item, known, of_all);
                }
            }
            _ => {}
        }
    }

    fn cell(
        &self,
        column: Option<&str>,
        text: &str,
        known: &Known,
        of_all: &OfAll,
    ) -> Option<String> {
        if text.is_empty() {
            return None;
        }
        if column.is_some_and(|column| names_a_secret(column, text)) {
            let nothing = ["off", "on", "none", "no", "yes", "-"];
            if nothing.contains(&text.to_ascii_lowercase().as_str()) || is_masked(text) {
                return None;
            }
            let whole = self.redactor.redact_value(text, text);
            return Some(if whole == text { HIDDEN.into() } else { whole });
        }
        if let Some(placeholder) = known.cells.get(text) {
            return Some(placeholder.clone());
        }
        // A `community` that got here is a route's, whatever it looks like.
        if let Some(column) = column
            && MAY_NAME_A_SECRET.is_match(column)
            && !COMMUNITY_COLUMN.is_match(column)
        {
            let shown = self.redactor.redact_field(column, text);
            if shown != text {
                return Some(shown);
            }
        }
        let mut told = text.to_string();
        // A column of a template may take a whole line of a configuration.
        if text.contains(' ') {
            told = self.redactor.redact(text);
        }
        of_all.marks.replace(&mut told);
        (told != text).then_some(told)
    }
}

fn names_a_secret(column: &str, text: &str) -> bool {
    SECRET_COLUMN.is_match(column)
        || (COMMUNITY_COLUMN.is_match(column) && !OF_A_ROUTE.is_match(text))
}

/// `line` with every hidden value taken for the same one. `None` when there is
/// none in it.
pub fn but_for_the_hidden(line: &str) -> Option<String> {
    PLACEHOLDER
        .is_match(line)
        .then(|| without_numbers(line.trim()))
}

fn outputs(result: &mut DeviceResult) -> impl Iterator<Item = &mut crate::model::CommandResult> {
    result.outputs.iter_mut().chain(
        result
            .steps
            .iter_mut()
            .flat_map(|step| step.outputs.iter_mut()),
    )
}

/// Hidden by the device itself, or by an earlier pass.
fn is_masked(text: &str) -> bool {
    PLACEHOLDER.is_match(text) || text.chars().all(|c| c == '*')
}

/// The values one device's outputs turned out to hold, for the places where
/// nothing beside them says what they are.
#[derive(Default)]
struct Known {
    /// Told from every other word wherever they stand, with what stands for
    /// them.
    marks: HashMap<String, String>,
    /// In a sentence about this device, longest first: a shorter one may be
    /// the beginning of a longer one.
    in_sentences: Vec<String>,
    /// As the whole of a cell of a table.
    cells: HashMap<String, String>,
}

impl Known {
    fn from(table: &HashMap<u32, String>, result: &DeviceResult) -> Known {
        let mut found: BTreeMap<u32, &str> = BTreeMap::new();
        let outputs = result
            .outputs
            .iter()
            .chain(result.steps.iter().flat_map(|step| &step.outputs));
        for output in outputs {
            for placeholder in PLACEHOLDER.find_iter(&output.output) {
                let id = placeholder
                    .as_str()
                    .trim_start_matches("<secret:")
                    .bytes()
                    .take_while(u8::is_ascii_digit)
                    .fold(0u32, |id, digit| {
                        id.wrapping_mul(10).wrapping_add(u32::from(digit - b'0'))
                    });
                found.entry(id).or_insert(placeholder.as_str());
            }
        }
        let mut known = Known::default();
        for (id, placeholder) in found {
            let Some(value) = table.get(&id) else {
                continue;
            };
            if value.contains('\n') {
                // A private key, of which something may quote a line.
                for line in value
                    .lines()
                    .map(str::trim)
                    .filter(|line| line.len() >= 20 && !line.starts_with("-----"))
                {
                    known
                        .marks
                        .insert(line.to_string(), placeholder.to_string());
                }
                continue;
            }
            // Words everybody uses as a password are words everybody uses.
            let ordinary = placeholder.contains(":weak") || is_short_number(value);
            if !ordinary {
                known.cells.insert(value.clone(), placeholder.to_string());
                if value.len() >= 4 {
                    known.in_sentences.push(value.clone());
                }
                if stands_out(value) {
                    known.marks.insert(value.clone(), placeholder.to_string());
                }
            }
        }
        longest_first(&mut known.in_sentences);
        known
    }
}

fn longest_first(values: &mut Vec<String>) {
    values.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    values.dedup();
}

/// What the outputs of all devices of a run turned out to hold. The community
/// of one stands in the log of another that refused it.
struct OfAll {
    marks: Marks,
    /// For the commands, which are the same for all of them.
    in_sentences: Vec<String>,
}

impl OfAll {
    fn from(of_each: &[Known]) -> OfAll {
        let mut in_sentences: Vec<String> = of_each
            .iter()
            .flat_map(|known| known.in_sentences.iter().cloned())
            .collect();
        longest_first(&mut in_sentences);
        let marks = of_each
            .iter()
            .flat_map(|known| &known.marks)
            .map(|(value, placeholder)| (value.clone(), placeholder.clone()))
            .collect();
        OfAll {
            // Literals; the limit is for what people write.
            marks: Marks::new(marks, 64 << 20),
            in_sentences,
        }
    }
}

/// Values told from every other word, looked for where no rule recognised
/// them: a community in a line of the log, a key in an error.
struct Marks {
    placeholders: HashMap<String, String>,
    /// Longest first, so that one that contains another is found whole.
    values: Vec<String>,
    /// All of them in one pass over the text. `None` when they are too many
    /// for one pattern: then each is looked for by itself, which is slow and
    /// finds the same.
    together: Option<Regex>,
}

impl Marks {
    fn new(placeholders: HashMap<String, String>, limit: usize) -> Marks {
        let mut values: Vec<String> = placeholders.keys().cloned().collect();
        longest_first(&mut values);
        let any: Vec<String> = values.iter().map(|value| regex::escape(value)).collect();
        let together = RegexBuilder::new(&any.join("|"))
            .size_limit(limit)
            .build()
            .inspect_err(|_| {
                // How many, and not the error: one may quote its pattern.
                tracing::debug!(
                    values = values.len(),
                    "hidden values are looked for one by one"
                );
            })
            .ok();
        Marks {
            placeholders,
            values,
            together,
        }
    }

    fn replace(&self, text: &mut String) {
        if self.values.is_empty() {
            return;
        }
        match &self.together {
            Some(any) if any.is_match(text) => {
                *text = any
                    .replace_all(text, |found: &regex::Captures<'_>| {
                        self.placeholders[&found[0]].as_str()
                    })
                    .into_owned();
            }
            Some(_) => {}
            None => {
                for value in &self.values {
                    if text.contains(value.as_str()) {
                        *text = text.replace(value.as_str(), &self.placeholders[value]);
                    }
                }
            }
        }
    }
}

/// Is this value told from an ordinary word wherever it stands? At least eight
/// characters of at least two kinds, and not an address: the same measure the
/// assistant takes (`nocturne-assistant/src/redact.rs`).
fn stands_out(value: &str) -> bool {
    if value.chars().count() < 8 || value.parse::<std::net::IpAddr>().is_ok() {
        return false;
    }
    let kinds = [
        value.chars().any(|c| c.is_ascii_lowercase()),
        value.chars().any(|c| c.is_ascii_uppercase()),
        value.chars().any(|c| c.is_ascii_digit()),
        value.chars().any(|c| !c.is_ascii_alphanumeric()),
    ];
    kinds.into_iter().filter(|present| *present).count() >= 2
}

/// A PIN, and as likely a port, a VLAN or a year.
fn is_short_number(value: &str) -> bool {
    value.len() <= 5 && value.bytes().all(|byte| byte.is_ascii_digit())
}

// -------------------------------------------------------------- in clear

/// Write down that somebody read what a run holds with its secrets showing:
/// one entry for each device that had some, under the name a configuration's
/// reading has, so that whoever counts those counts these
/// (`nocturne-detect`). An answer with nothing to hide leaves no entry.
pub fn audit_unredacted<'a>(
    app: &App,
    run_id: &str,
    method: &str,
    devices: impl IntoIterator<Item = (&'a str, &'a str)>,
) {
    for (device_id, name) in devices {
        app.audit(
            "config.view_unredacted",
            Some(device_id).filter(|id| !id.is_empty()),
            format!("Viewed unredacted output of `{name}` in an automation run"),
            json!({"run_id": run_id, "method": method}),
        );
    }
}

/// The same for a run in which only the head holds something: a password typed
/// into a command that no device was asked or answered.
pub fn audit_unredacted_head(app: &App, run_id: &str, method: &str) {
    app.audit(
        "config.view_unredacted",
        None,
        "Viewed the unredacted commands of an automation run",
        json!({"run_id": run_id, "method": method}),
    );
}

/// A command that was copied out of an answer in which its secret was hidden.
pub fn refuse_placeholders<'a>(commands: impl IntoIterator<Item = &'a String>) -> AppResult<()> {
    for command in commands {
        if PLACEHOLDER.is_match(command) {
            return Err(AppError::invalid(format!(
                "`{command}` stands for a command whose password, key or community is hidden, \
                 and the device would take the placeholder for the value. Nothing was sent. \
                 Write the value itself, or show the secrets of the run it was copied from"
            )));
        }
    }
    Ok(())
}

// ----------------------------------------------------------- written down

fn without_numbers(text: &str) -> String {
    PLACEHOLDER.replace_all(text, HIDDEN).into_owned()
}

/// A text that is kept and shown to everybody.
pub fn written_down(app: &App, text: &str) -> String {
    without_numbers(&Hidden::everywhere(app).said(text))
}

/// The error of `result` as it may be written down. Its outputs are read for
/// it, on a thread of its own, because they may be long.
pub async fn told_error(app: &App, result: &DeviceResult) -> Option<String> {
    result.error.as_ref()?;
    let (app, mut whole) = (app.clone(), result.clone());
    tokio::task::spawn_blocking(move || {
        let hidden = Hidden::for_results(&app, std::slice::from_ref(&whole));
        hidden.results(std::slice::from_mut(&mut whole));
        whole.error.as_deref().map(without_numbers)
    })
    .await
    .unwrap_or_else(|_| {
        Some("the reason could not be read without its secrets; the run has it".into())
    })
}

/// What another program says line by line, each line written down as it comes.
///
/// A line is read below those before it: a key that runs over several lines is
/// recognised by its first, and a value may stand under the word that names it.
pub struct Spoken {
    hidden: Hidden,
    above: VecDeque<String>,
    above_bytes: usize,
    /// How many lines of a private key have gone by without its end.
    in_key: Option<usize>,
    /// The values found so far, which the next line may quote.
    found: Vec<String>,
}

impl Spoken {
    const LINES: usize = 24;
    const BYTES: usize = 3_000;
    /// No key is longer. One whose end never comes must not hide the rest.
    const KEY_LINES: usize = 200;

    pub fn new(app: &App) -> Spoken {
        Spoken {
            hidden: Hidden::everywhere(app),
            above: VecDeque::new(),
            above_bytes: 0,
            in_key: None,
            found: Vec::new(),
        }
    }

    /// `text` as it may be written down: one line, or several said at once.
    pub fn next(&mut self, text: &str) -> String {
        let lines: Vec<&str> = text.split('\n').collect();
        let said: Vec<String> = lines.iter().map(|line| self.line(line)).collect();
        said.join("\n")
    }

    fn line(&mut self, line: &str) -> String {
        if let Some(gone_by) = self.in_key {
            let ends = ends_key(line);
            self.in_key = (!ends && gone_by < Self::KEY_LINES).then_some(gone_by + 1);
            // The last line stays, so that whoever reads the kept lines again
            // finds the end of the key as well as its beginning.
            if ends && line.trim_start().starts_with("-----END") {
                return line.to_string();
            }
            return HIDDEN.to_string();
        }
        let redactor = &self.hidden.redactor;
        let mut window = String::with_capacity(self.above_bytes + line.len() + 32);
        for above in &self.above {
            window.push_str(above);
            window.push('\n');
        }
        window.push_str(line);
        let read = redactor.redact_line_for_line(&window);
        let mut said = read.rsplit('\n').next().unwrap_or_default().to_string();
        if said.trim().is_empty() && !line.trim().is_empty() {
            // All of it belongs to a value that began above.
            said = HIDDEN.to_string();
        }
        let table = redactor.export().entries;
        if table.len() > self.found.len() {
            self.found = table.into_iter().map(|(_, value)| value).collect();
        }
        for value in self.found.iter().filter(|value| stands_out(value)) {
            if said.contains(value.as_str()) {
                said = redactor.redact_value(&said, value);
            }
        }
        if begins_key(line) && !ends_key(line) {
            // What follows the key is read afresh: below its first line alone
            // everything would pass for more of the key.
            self.in_key = Some(1);
            self.above.clear();
            self.above_bytes = 0;
            return without_numbers(&said);
        }
        self.above_bytes += line.len() + 1;
        self.above.push_back(line.to_string());
        while self.above.len() > Self::LINES || self.above_bytes > Self::BYTES {
            let Some(gone) = self.above.pop_front() else {
                break;
            };
            self.above_bytes -= gone.len() + 1;
        }
        without_numbers(&said)
    }
}

/// A job of this feature as it is shown: see
/// [`nocturne_app::jobs::shown_through`].
pub fn job(app: &App, mut job: Job) -> Job {
    let hidden = Hidden::everywhere(app);
    for text in [
        Some(&mut job.title),
        Some(&mut job.message),
        job.error.as_mut(),
    ]
    .into_iter()
    .flatten()
    .filter(|text| !text.is_empty())
    {
        *text = without_numbers(&hidden.said(text));
    }
    if !job.log.is_empty() {
        let mut spoken = Spoken::new(app);
        for line in &mut job.log {
            let read = spoken.next(&line.message);
            line.message = without_numbers(&hidden.said(&read));
        }
    }
    job
}

#[cfg(test)]
#[path = "../../nocturne-ai/tests/secrets/mod.rs"]
mod secrets;

#[cfg(test)]
mod tests {
    use super::secrets::{
        PLACES, Place, Wanted, corpus, hides_what_routeros_prints, hold, hold_together,
        leaves_ordinary_lines,
    };
    use super::*;
    use crate::model::CommandResult;
    use pretty_assertions::assert_eq;

    fn app() -> App {
        let mut builder = nocturne_app::testing::builder();
        builder.state(Rules::default());
        builder.build()
    }

    fn answer(output: &str) -> DeviceResult {
        DeviceResult {
            outputs: vec![CommandResult {
                command: "show running-config".into(),
                output: output.into(),
                ..CommandResult::default()
            }],
            ..DeviceResult::default()
        }
    }

    fn as_shown(hidden: &Hidden, output: &str) -> String {
        let mut results = [answer(output)];
        hidden.results(&mut results);
        std::mem::take(&mut results[0].outputs[0].output)
    }

    #[test]
    fn what_a_device_of_any_maker_answered_is_shown_without_its_secrets_and_whole_otherwise() {
        let app = app();
        // Each is an answer of its own, as it is when somebody asks.
        let shown = |text: &str| as_shown(&Hidden::everywhere(&app), text);
        hold_together("an output", &corpus(), PLACES, shown);
        leaves_ordinary_lines("an output", shown);
        hides_what_routeros_prints("an output", shown);
    }

    #[test]
    fn a_line_written_down_as_it_comes_holds_no_value_of_any_maker() {
        let app = app();
        // Each line by itself, and only the line before it known: what a
        // program prints cannot be read to its end first.
        let places = [Place::Middle, Place::Log, Place::Alone];
        hold("a stream", &corpus(), &places, Wanted::NoValue, |text| {
            let mut spoken = Spoken::new(&app);
            let lines: Vec<String> = text.lines().map(|line| spoken.next(line)).collect();
            lines.join("\n")
        });
    }

    #[test]
    fn the_rules_are_compiled_once_and_again_when_a_device_type_is_added() {
        let app = app();
        let text = "squeak Wh1skers\n";
        assert_eq!(as_shown(&Hidden::everywhere(&app), text), text);
        let yaml = "id: cat\nname: Cat\nvendor: Test\nos: Cat\n\
                    cli:\n  prompt: '^cat# '\n\
                    config:\n  running: 'show run'\n  secrets: ['squeak (?P<secret>\\S+)']\n";
        profiles::save(&app, yaml).expect("the device type loads");
        assert_eq!(
            as_shown(&Hidden::everywhere(&app), text),
            "squeak <secret:1>\n"
        );
    }

    #[test]
    fn a_value_known_from_an_answer_is_hidden_where_nothing_says_what_it_is() {
        let app = app();
        let hidden = Hidden::everywhere(&app);
        let mut result = answer(
            "snmp-server community Cedar-Fallow-88 RO\n\
             snmp-server community public RO\n\
             line con 0\n password 2024\n password walnut\n\
             walk by Cedar-Fallow-88 at 10:00\nvlan 2024 walnut\n",
        );
        result.error = Some("no answer to walnut in 2024 (public)".into());
        result.outputs[0].parsed = Some(vec![json!({
            "NAME": "walnut", "VLAN": "2024", "TYPE": "public", "PASSWORD": "abc",
            "LINE": "password Cedar-Fallow-88", "KEY": "off",
        })]);
        hidden.results(std::slice::from_mut(&mut result));
        let shown = &result.outputs[0];
        // What is told from every other word is hidden in all of the answer, an
        // ordinary word only where something says that it is a password.
        assert!(shown.output.contains("walk by <secret:1> at 10:00\n"));
        assert!(shown.output.ends_with("vlan 2024 walnut\n"));
        assert_eq!(
            result.error.as_deref(),
            Some("no answer to <secret:4> in 2024 (public)")
        );
        assert_eq!(
            shown.parsed.as_ref().expect("its rows")[0],
            json!({
                "NAME": "<secret:4>", "VLAN": "2024", "TYPE": "public", "PASSWORD": "<hidden>",
                "LINE": "password <secret:1>", "KEY": "off",
            })
        );
    }

    #[test]
    fn values_too_many_for_one_pattern_are_found_one_by_one() {
        let values = [
            "Cedar-Fallow-88",
            "Cedar-Fallow-88-north",
            "Maple.Hollow.31",
        ];
        // A handful of literals is never too much for a pattern.
        let others = (0..2_000).map(|n| format!("Filler-Value-{n}"));
        let placeholders: HashMap<String, String> = values
            .map(str::to_string)
            .into_iter()
            .chain(others)
            .enumerate()
            .map(|(index, value)| (value, format!("<secret:{}>", index + 1)))
            .collect();
        let text = "Cedar-Fallow-88-north, Maple.Hollow.31, Cedar-Fallow-88, MapleXHollowX31";
        for (limit, one_pattern) in [(64 << 20, true), (1, false)] {
            let marks = Marks::new(placeholders.clone(), limit);
            assert_eq!(marks.together.is_some(), one_pattern);
            let mut read = text.to_string();
            marks.replace(&mut read);
            assert_eq!(read, "<secret:2>, <secret:3>, <secret:1>, MapleXHollowX31");
        }
    }

    #[test]
    fn a_column_that_names_a_secret_is_hidden_whatever_stands_in_it() {
        let app = app();
        let hidden = Hidden::everywhere(&app);
        let mut result = answer("nothing to see\n");
        result.outputs[0].parsed = Some(vec![json!({
            "password": "a1", "KEY": "b2", "PRESHARED_KEY": "c3", "SECRET_KEY": "d4",
            "community": "walnut", "PRIV_KEY": "e5",
            "COMMUNITY_STRING": "larch", "Authentication Key": "g7.Hollow",
            "PUBLIC_KEY": "f6", "LACP_KEY": "0x8", "POSTURE_TOKEN": "Healthy",
        })]);
        let routes = ["65000:120 no-export", "RT:65000:1", "1", "internet"];
        let mut of_routes = result.clone();
        of_routes.outputs[0].parsed = Some(
            routes
                .iter()
                .map(|route| json!({"COMMUNITY": route}))
                .collect(),
        );
        hidden.results(std::slice::from_mut(&mut result));
        let row = &result.outputs[0].parsed.as_ref().expect("rows")[0];
        for column in [
            "password",
            "KEY",
            "PRESHARED_KEY",
            "SECRET_KEY",
            "community",
            "PRIV_KEY",
            "COMMUNITY_STRING",
            "Authentication Key",
        ] {
            let cell = row[column].as_str().expect("a cell");
            assert!(cell.starts_with('<'), "{column}: {cell}");
        }
        for (column, shown) in [
            ("PUBLIC_KEY", "f6"),
            ("LACP_KEY", "0x8"),
            ("POSTURE_TOKEN", "Healthy"),
        ] {
            assert_eq!(row[column], shown);
        }
        // The communities of a route are not one.
        let before = of_routes.clone();
        hidden.results(std::slice::from_mut(&mut of_routes));
        assert_eq!(of_routes, before);
    }

    #[test]
    fn a_key_whose_end_never_comes_does_not_hide_the_rest_of_the_log() {
        let app = app();
        let mut spoken = Spoken::new(&app);
        spoken.next("-----BEGIN RSA PRIVATE KEY-----");
        for _ in 0..Spoken::KEY_LINES {
            assert_eq!(spoken.next("MIIEpAIBAAKCAQEAyf0xQ3mY7pZrT4"), HIDDEN);
        }
        assert_eq!(spoken.next("PLAY RECAP"), "PLAY RECAP");
    }
}
