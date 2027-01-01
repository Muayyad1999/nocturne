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
        r"(?i)(?:^|_)(?:password|passwd|passphrase|psk|secret|(?:encryption|auth|private|shared)_key|(?:get|set|trap)_community)$|^key$",
    )
    .expect("the columns' pattern compiles")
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
                        // One pattern that does not compile costs itself and
                        // not the others.
                        if !patterns.contains(&pattern.as_str()) && Regex::new(pattern).is_ok() {
                            patterns.push(pattern);
                        }
                    }
                }
                Redactor::with_rules(&patterns).unwrap_or_default()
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

    /// With the rules of the types these devices are. One that is gone, or
    /// whose type nobody knows, may be any: then it is every rule there is.
    pub fn for_devices<'a>(app: &App, devices: impl IntoIterator<Item = &'a str>) -> Hidden {
        let mut types: Vec<String> = Vec::new();
        for id in devices {
            let platform = inventory::get(app, id)
                .ok()
                .and_then(|device| known_platform(app, &device));
            let Some(platform) = platform else {
                return Hidden::everywhere(app);
            };
            if !types.contains(&platform.profile.id) {
                types.push(platform.profile.id.clone());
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

    /// The head of a run: its name is usually its commands.
    pub fn run(&self, run: &mut Run) {
        run.name = self.said(&run.name);
        for command in &mut run.commands {
            *command = self.redactor.redact(command);
        }
    }

    /// Every text of these results.
    ///
    /// The outputs come first: beside `snmp-server community` a word is a
    /// community, and only by having read it there is it known in a column of
    /// a table and in the middle of an error.
    pub fn results(&self, results: &mut [DeviceResult]) {
        for result in results.iter_mut() {
            for output in outputs(result) {
                self.printed(&mut output.output);
            }
        }
        // Taken once: a run over the whole network has thousands.
        let table: HashMap<u32, String> = self.redactor.export().entries.into_iter().collect();
        for result in results {
            let known = Known::from(&table, result);
            self.rest_of(result, &known);
        }
    }

    fn rest_of(&self, result: &mut DeviceResult, known: &Known) {
        for output in outputs(result) {
            known.in_printed(&mut output.output);
            self.told(&mut output.command, known);
            if let Some(error) = &mut output.error {
                self.told(error, known);
            }
            for row in output.parsed.iter_mut().flatten() {
                self.row(None, row, known);
            }
        }
        for text in [&mut result.error, &mut result.reason]
            .into_iter()
            .flatten()
        {
            self.told(text, known);
        }
        for step in &mut result.steps {
            self.told(&mut step.name, known);
            self.told(&mut step.detail, known);
        }
    }

    fn told(&self, text: &mut String, known: &Known) {
        if text.is_empty() {
            return;
        }
        let mut told = self.said(text);
        for value in &known.in_sentences {
            if told.contains(value.as_str()) {
                told = self.redactor.redact_value(&told, value);
            }
        }
        *text = told;
    }

    /// One value of a parsed table, in the column `column`.
    fn row(&self, column: Option<&str>, value: &mut Value, known: &Known) {
        match value {
            Value::String(text) => {
                if let Some(hidden) = self.cell(column, text, known) {
                    *text = hidden;
                }
            }
            Value::Array(items) => {
                for item in items {
                    self.row(column, item, known);
                }
            }
            Value::Object(map) => {
                for (column, item) in map.iter_mut() {
                    self.row(Some(column), item, known);
                }
            }
            _ => {}
        }
    }

    fn cell(&self, column: Option<&str>, text: &str, known: &Known) -> Option<String> {
        if text.is_empty() {
            return None;
        }
        if column.is_some_and(|column| SECRET_COLUMN.is_match(column)) {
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
        let mut told = text.to_string();
        // A column of a template may take a whole line of a configuration.
        if text.contains(' ') {
            told = self.redactor.redact(text);
        }
        known.in_printed(&mut told);
        (told != text).then_some(told)
    }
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
    /// Told from every other word wherever they stand.
    anywhere: Option<Regex>,
    /// The same with what stands for them.
    placeholders: HashMap<String, String>,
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
                        .placeholders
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
                    known
                        .placeholders
                        .insert(value.clone(), placeholder.to_string());
                }
            }
        }
        known
            .in_sentences
            .sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
        if !known.placeholders.is_empty() {
            let mut values: Vec<&String> = known.placeholders.keys().collect();
            values.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
            let any: Vec<String> = values.iter().map(|value| regex::escape(value)).collect();
            known.anywhere = RegexBuilder::new(&any.join("|"))
                // Literals; the limit is for what people write.
                .size_limit(64 << 20)
                .build()
                .ok();
        }
        known
    }

    /// In what a device printed, where no rule recognised it: a community in
    /// a line of the log, a key in an error.
    fn in_printed(&self, text: &mut String) {
        let Some(anywhere) = &self.anywhere else {
            return;
        };
        if anywhere.is_match(text) {
            *text = anywhere
                .replace_all(text, |found: &regex::Captures<'_>| {
                    self.placeholders[&found[0]].as_str()
                })
                .into_owned();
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

/// What may be written down about how a device fared: `result` without its
/// outputs, and with no secret in the rest. They were read for it, on a thread
/// of its own, because they may be long.
pub async fn outcome(app: &App, result: &DeviceResult) -> DeviceResult {
    if result.error.is_none() && result.reason.is_none() {
        return DeviceResult {
            outputs: Vec::new(),
            steps: Vec::new(),
            ..result.clone()
        };
    }
    let (app, mut whole) = (app.clone(), result.clone());
    let device = result.device_id.clone();
    let told = tokio::task::spawn_blocking(move || {
        let hidden = Hidden::for_devices(&app, [device.as_str()]);
        hidden.results(std::slice::from_mut(&mut whole));
        whole.error = whole.error.as_deref().map(without_numbers);
        whole.reason = whole.reason.as_deref().map(without_numbers);
        whole.outputs = Vec::new();
        whole.steps = Vec::new();
        whole
    })
    .await;
    told.unwrap_or_else(|_| DeviceResult {
        error: Some("the reason could not be read without its secrets; the run has it".into()),
        reason: None,
        outputs: Vec::new(),
        steps: Vec::new(),
        ..result.clone()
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
        let hidden = Hidden::everywhere(&app);
        hold_together("an output", &corpus(), PLACES, |text| {
            as_shown(&hidden, text)
        });
        leaves_ordinary_lines("an output", |text| as_shown(&hidden, text));
        hides_what_routeros_prints("an output", |text| as_shown(&hidden, text));
    }

    #[test]
    fn a_line_written_down_as_it_comes_holds_no_value_of_any_maker() {
        let app = app();
        let places: Vec<Place> = PLACES
            .iter()
            .copied()
            .filter(|place| *place != Place::MiddleCrlf)
            .collect();
        // Each line by itself, and only the line before it known: what a
        // program prints cannot be read to its end first.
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
