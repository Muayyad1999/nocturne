//! What somebody wrote, made into what is sent.
//!
//! People write configuration the way they say it: `int fa0/3`, `interface
//! range fa0/1 - 4 , gi0/1`, `line vty 0 15`. A device takes all of it, and
//! writes it in its own words. Everything after this module goes by what a
//! line says — the prediction, the risk, the protected resources, the hash
//! that is approved, the check, the way back — so the lines leave here in the
//! device's words or not at all:
//!
//! * a **name** or a **header** the device writes otherwise is written so, and
//!   the plan lists what was given and what is sent for it ([`Written`]);
//! * a **range** is a section for each of its ports;
//! * a word that is **cut short** is refused, with the line written out for
//!   the person to take over: what a short word meant is for them to say. All
//!   such lines are named in one answer;
//! * what the device **may not take** as it stands is sent as it is, and the
//!   plan says so, is never called low risk and arms the dead-man switch.

use std::cmp::Ordering;
use std::collections::HashSet;

use nocturne_app::error::{AppError, AppResult};
use nocturne_drivers::hier::{self, ConfigTree, Node, Place, Syntax};
use nocturne_drivers::ifname;
use nocturne_drivers::profile::Platform;
use nocturne_drivers::typed::Typing;
use serde::Serialize;
use serde_json::json;

use crate::abbrev::{self, Look};
use crate::model::Written;
use crate::names::{Names, quoted};
use crate::phrases::{self, Mode};
use crate::redact::{HIDDEN, Hider};
use crate::sections::Sections;
use crate::typed;

/// Sub-commands that only mean something inside a section. Typing one at the
/// top level is a mistake, not a command to guess at.
const SUB_COMMANDS: &[&str] = &[
    "switchport",
    "shutdown",
    "description ",
    "ip address ",
    "ip ospf ",
    "ip access-group ",
    "ip helper-address ",
    "speed ",
    "duplex ",
    "channel-group ",
    "spanning-tree portfast",
    "spanning-tree bpduguard",
    "spanning-tree cost",
    "spanning-tree port-priority",
    "exec-timeout ",
    "transport input",
    "transport output",
    "access-class ",
    "network ",
    "neighbor ",
    "redistribute ",
    "passive-interface ",
    "standby ",
    "encapsulation ",
    "vrf forwarding ",
    "permit ",
    "deny ",
    "remark ",
    "name ",
];

/// The other way to save a configuration, where the device type names
/// `write memory`.
const ALSO_SAVES: &str = "copy running-config startup-config";

/// A device as far as its words go: what it has, and how it writes it.
#[derive(Default)]
pub(crate) struct Device<'a> {
    names: Names<'a>,
    sections: Sections,
    /// Every line it has, as it writes it.
    own: HashSet<&'a str>,
    syntax: Option<Syntax>,
    platform: Option<&'a Platform>,
}

/// What may turn out otherwise than the lines say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Doubt {
    /// For the plan's warnings: a sentence.
    pub(crate) warning: String,
    /// Why the change is not of low risk: a clause.
    pub(crate) reason: String,
}

/// What a list of typed lines comes to on a device.
#[derive(Debug, Default)]
pub(crate) struct Typed {
    pub(crate) commands: Vec<String>,
    pub(crate) written: Vec<Written>,
    /// Those of the commands a person has said to send as they are typed.
    pub(crate) as_typed: Vec<AsTyped>,
    /// Words in the lines Nocturne does not know.
    pub(crate) unknown: Vec<String>,
    pub(crate) doubts: Vec<Doubt>,
}

/// A line that is sent as it was typed, on the word of a person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AsTyped {
    pub(crate) line: String,
    /// What it may mean to the device after all, every word written out: what
    /// it could touch is judged by these.
    pub(crate) readings: Vec<String>,
}

/// A line that cannot be planned as it is written.
#[derive(Debug, Serialize)]
struct Refused {
    /// Which of the lines it is, from nought.
    index: usize,
    /// The line, its secret value hidden.
    given: String,
    /// The same with every word written out, where there is one way to read
    /// it: a value that is hidden in `given` is hidden here.
    full: Option<String>,
    why: String,
    /// The words to replace, for whoever has the line: `full` can hold
    /// `<hidden>`.
    words: Vec<Word>,
    /// A person may say that the line is written out in full, and have it sent
    /// as it is (`as_typed` of the intent): nothing else is wrong with it, and
    /// no secret stands behind a word nobody knows.
    may_be_sent: bool,
    /// Only its words are cut short; nothing else is wrong with it.
    #[serde(skip)]
    only_short: bool,
    #[serde(skip)]
    section: Option<String>,
}

impl Refused {
    /// Why, with the line where the reason does not quote it itself.
    fn said(&self) -> String {
        if self.why.contains(&self.given) {
            self.why.clone()
        } else {
            format!("`{}` cannot be planned: {}", self.given, self.why)
        }
    }
}

/// A word of a line and what it stands for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
struct Word {
    /// Which word of the line it is, from nought.
    at: usize,
    given: String,
    full: String,
}

/// A line with its keywords written out, as far as that goes.
struct Read {
    text: String,
    words: Vec<Word>,
    /// The word that can stand for several, where one can, and which.
    stuck: Option<(usize, String, Vec<&'static str>)>,
    unknown: Option<String>,
}

/// Sections a header named together, and what was typed for all of them.
struct Together {
    headers: Vec<String>,
    body: Vec<String>,
}

struct Reader<'r, 'a> {
    device: &'r mut Device<'a>,
    hide: &'r Hider,
    as_typed: &'r [String],
    place: Place,
    /// The last header was not understood, so what the lines after it belong
    /// to is not known.
    lost: bool,
    /// The line that left the configuration.
    ended: Option<usize>,
    together: Option<Together>,
    out: Typed,
    refused: Vec<Refused>,
}

impl<'a> Device<'a> {
    /// A header that is no port's and has one in it, `track 1 interface gi0/1
    /// line-protocol`, with the port in the words of the device.
    fn with_its_port(&self, header: String) -> Result<String, String> {
        if header.starts_with("track ") {
            self.names.line(&header)
        } else {
            Ok(header)
        }
    }

    pub(crate) fn of(running: &'a ConfigTree, platform: &'a Platform, name: &str) -> Device<'a> {
        fn walk<'a>(nodes: &'a [Node], own: &mut HashSet<&'a str>) {
            for node in nodes {
                own.insert(&node.text);
                walk(&node.children, own);
            }
        }
        let syntax = platform.profile.config.syntax;
        let mut own = HashSet::new();
        walk(&running.roots, &mut own);
        Device {
            own,
            names: Names::of(running, platform, name),
            sections: Sections::of(running, syntax, name),
            syntax: Some(syntax),
            platform: Some(platform),
        }
    }

    /// Why a line is no configuration: it is a command of the session the
    /// configuration is typed in, which people copy along with it (`conf t`,
    /// `wr`, `commit`, `do show run`). Saved by hand, a change would be what the
    /// device comes back with when its dead-man switch restarts it; committed
    /// by hand, half of one would be in force before it was checked.
    fn is_for_the_session(&self, line: &str, mode: Option<Mode>) -> Option<&'static str> {
        let platform = self.platform?;
        let is_ios = self.syntax() == Syntax::Ios;
        let words = words_of(line.strip_prefix("no ").unwrap_or(line));
        if is_ios && words.len() > 1 && words[0].eq_ignore_ascii_case("do") {
            return Some(
                "runs a command of the session from inside the configuration; leave it out",
            );
        }
        // However short: `conf t`, `wr`. And with more behind it: `commit
        // confirmed 5`, `copy running-config startup-config vdc-all`.
        let is = |command: &str, may_end_early: bool| {
            let command = words_of(command);
            let begins = words
                .iter()
                .zip(&command)
                .all(|(word, full)| full.starts_with(&word.to_ascii_lowercase()));
            begins
                && match words.len().cmp(&command.len()) {
                    Ordering::Less => may_end_early,
                    Ordering::Equal => true,
                    Ordering::Greater => {
                        command.len() > 1 || words[0].eq_ignore_ascii_case(command[0])
                    }
                }
        };
        let is_leave =
            |word: &str| ["exit", "end", "quit"].contains(&word.to_ascii_lowercase().as_str());
        let leaves = is_leave(words[0]);
        let config = &platform.profile.config;
        if config.enter.iter().any(|enter| is(enter, false)) {
            return Some(
                "is how a session enters the configuration, which Nocturne does itself; leave it out",
            );
        }
        if config.commit.iter().any(|commit| is(commit, false)) {
            return Some(
                "puts the lines in front of it into force, which Nocturne does itself once all of them are typed; leave it out",
            );
        }
        // `end` only leaves, `abort` leaves with nothing done.
        if [&config.abort, &config.exit]
            .into_iter()
            .flatten()
            .any(|abort| !is_leave(abort) && is(abort, false))
        {
            return Some("throws the lines in front of it away; leave it out");
        }
        // `copy system:running-config …`, `write file`: no configuration starts
        // with these words, and NX-OS and EOS run them from inside it.
        let operates = is_ios
            && words.len() > 1
            && ["copy", "write"].contains(&words[0].to_ascii_lowercase().as_str());
        if config.save.iter().any(|save| is(save, true)) || is_ios && is(ALSO_SAVES, false) {
            return Some(
                "saves the configuration, which Nocturne does itself once the change has passed its check; leave it out",
            );
        }
        if !is_ios || leaves {
            return None;
        }
        // What a section has under the same first word is meant there.
        let known = mode
            .map(|mode| phrases::readings(&words, mode))
            .unwrap_or_default()
            .iter()
            .any(|reading| reading.words.len() > 1);
        (!known && (operates || platform.policy().is_read_only(line)))
            .then_some("is a command of the session and configures nothing; leave it out")
    }

    fn syntax(&self) -> Syntax {
        self.syntax.unwrap_or(Syntax::Ios)
    }

    /// Whether the lines of this device have words and names that are read
    /// here.
    fn is_read(&self) -> bool {
        matches!(self.syntax(), Syntax::Ios | Syntax::Vrp)
    }

    /// The sections a line enters that names several interfaces, and the way
    /// it says so. `None` for a line that does not.
    fn ports_of(&self, line: &str) -> Result<Option<(&'static str, Vec<String>)>, String> {
        let (verb, rest) = ["no ", "default ", ""]
            .into_iter()
            .find_map(|verb| Some((verb, line.strip_prefix(verb)?.strip_prefix("interface ")?)))
            .unwrap_or_default();
        let list = rest.trim();
        let range = list.strip_prefix("range ");
        if range.is_none() && !ifname::is_list(list) {
            return Ok(None);
        }
        let list = range.unwrap_or(list);
        if list.trim_start().starts_with("macro ") {
            return Err(
                "it means a list that is kept on the device by a name. Write the ports themselves"
                    .into(),
            );
        }
        let names = self.names.several(list, range.is_some())?;
        let headers = names
            .iter()
            .map(|name| {
                let header = format!("interface {name}");
                Ok(self.names.header(&header)?.unwrap_or(header))
            })
            .collect::<Result<Vec<String>, String>>()?;
        Ok(Some((verb, headers)))
    }

    /// What the device may not take as these lines say it, as far as that can
    /// be told from the names in them.
    pub(crate) fn doubts(&self, commands: &[String]) -> Vec<Doubt> {
        let mut doubts = Vec::new();
        if !self.is_read() {
            return doubts;
        }
        let device = self.names.device();
        let absent = self.names.absent(commands);
        if !absent.is_empty() {
            let names = quoted(&absent, "and");
            doubts.push(Doubt {
                warning: format!(
                    "`{device}` has no {names} in its configuration; the device may refuse {}.",
                    if absent.len() == 1 { "it" } else { "them" }
                ),
                reason: format!("it names what `{device}` does not have ({names})"),
            });
        }
        let mut seen: Vec<String> = Vec::new();
        for command in commands {
            if let Some((word, own)) = self.names.perhaps(command)
                && !seen.contains(&word)
            {
                doubts.push(Doubt {
                    warning: format!(
                        "`{word}` in `{command}` is sent as it was given: Nocturne does not know that a port is named there. If one is, `{device}` writes it `{own}`, and the check after the change will not find the line."
                    ),
                    reason: format!("`{word}` may be `{own}` in other words"),
                });
                seen.push(word);
            }
        }
        doubts
    }

    fn nearly(&self, path: &[String], header: &str) -> Option<Doubt> {
        let own = self.sections.nearly(path, header)?;
        let device = self.sections.device();
        Some(Doubt {
            warning: format!(
                "`{device}` has `{own}`, and `{header}` is another one beside it: the two differ in capitals alone."
            ),
            reason: format!("it makes `{header}` beside `{own}`"),
        })
    }
}

/// Check a hand-written list of configuration lines, and write them the way
/// the device does.
///
/// Every line is looked at before any is refused, and the refusal is one
/// error with all of them in its details. It names each line with its secret
/// value hidden (`hide`), like everything else that is said about a change:
/// an error goes to the caller, into a job's record and its log.
///
/// Whether the device's console takes their letters is another question
/// ([`typed`]); `typing` says here which lines are the text of a banner.
///
/// `as_typed`: lines a person has said to send as they are although a word in
/// them looks cut short.
pub(crate) fn lines(
    given: &[String],
    as_typed: &[String],
    typing: &Typing,
    device: &mut Device,
    hide: &Hider,
) -> AppResult<Typed> {
    let mut reader = Reader {
        device,
        hide,
        as_typed,
        place: Place::default(),
        lost: false,
        ended: None,
        together: None,
        out: Typed::default(),
        refused: Vec::new(),
    };
    for typed::Written {
        index,
        text,
        banner,
    } in typed::commands_of(given, reader.device.syntax(), typing)
    {
        let line = text.trim();
        if line.is_empty() || line.starts_with(['!', '#']) {
            continue;
        }
        // A section is recognised by the one blank after its first word.
        if reader.device.is_read() && !line.contains(['\n', '\r']) {
            reader.read(index, &ifname::tidy(line), banner);
        } else {
            reader.read(index, line, banner);
        }
    }
    reader.set_apart();
    let Reader { out, refused, .. } = reader;
    if !refused.is_empty() {
        return Err(refusal(refused, hide));
    }
    if out.commands.is_empty() {
        return Err(AppError::invalid(
            "there are no configuration lines to send",
        ));
    }
    Ok(out)
}

fn words_of(line: &str) -> Vec<&str> {
    line.split_whitespace().collect()
}

impl Reader<'_, '_> {
    /// `banner`: the line is one with its text, which has lines of its own.
    fn read(&mut self, index: usize, line: &str, banner: bool) {
        let section = self.place.open().first().map(|open| self.hide.line(open));
        if !banner && line.contains(['\n', '\r']) {
            let given = self.hide.text(line);
            self.refused.push(Refused {
                index,
                why: format!("`{given}` contains a line break; give one command per line"),
                given,
                full: None,
                words: Vec::new(),
                may_be_sent: false,
                only_short: false,
                section,
            });
            return;
        }
        if let Some(index) = self.ended.take() {
            self.refused.push(Refused {
                index,
                given: "end".into(),
                full: None,
                why: "`end` leaves the configuration, and the lines after it would not be configured; leave it out".into(),
                words: Vec::new(),
                may_be_sent: false,
                only_short: false,
                section: None,
            });
        }
        let mode = Mode::of(self.place.open()).filter(|_| !self.lost);
        if let Some(why) = self.device.is_for_the_session(line, mode) {
            let given = self.hide.line(line);
            self.refused.push(Refused {
                index,
                why: format!("`{given}` {why}"),
                given,
                full: None,
                words: Vec::new(),
                may_be_sent: false,
                only_short: false,
                section,
            });
            return;
        }
        let read = self.written_out(line);
        if let Some((at, why, several)) = &read.stuck {
            let (at, why) = (*at, why.clone());
            let readings = self.readings(&read.text, at, several);
            if let Some(readings) = &readings
                && self.says_so(line)
            {
                self.send_as_typed(line, readings.clone());
                return;
            }
            // The rules know a secret by the keywords in front of it, and
            // these are the keywords that were not understood: the line is
            // quoted as far as it was.
            let words = words_of(&read.text);
            let start = self.hide.line(&words[..=at].join(" "));
            let given = if at + 1 < words.len() {
                format!("{start} …")
            } else {
                start
            };
            // A header may be what it was.
            if at <= usize::from(matches!(words[0], "no" | "default")) {
                self.set_apart();
                self.place = Place::default();
                self.lost = true;
            }
            self.refused.push(Refused {
                index,
                given,
                full: None,
                why,
                words: Vec::new(),
                may_be_sent: readings.is_some(),
                only_short: true,
                section,
            });
            return;
        }
        if !read.words.is_empty() {
            // Cut short, a line says to the rules something else than it is
            // (`standby 1 auth md5 key-string …`), and the value is not among
            // those they know from the lines as they were typed.
            self.hide.learn_lines(std::slice::from_ref(&read.text));
        }
        let (given, full) = self.quotable(line, &read.text);
        let readings = (!read.words.is_empty())
            .then(|| self.readings(&read.text, 0, &[]))
            .flatten();
        if let Some(readings) = &readings
            && self.says_so(line)
        {
            self.send_as_typed(line, readings.clone());
            return;
        }
        let mut why: Vec<String> = Vec::new();
        if !read.words.is_empty() {
            why.push(short_words(&read.words));
        }
        if let Some(word) = read.unknown
            && !self.out.unknown.contains(&word)
        {
            self.out.unknown.push(word);
        }
        // A marking the prediction cannot spell the way the device will print
        // it back would be sent, and the change rolled back by its own
        // verification.
        if self.device.syntax() == Syntax::Ios
            && let Some(problem) = hier::marking_problem(&read.text)
        {
            why.push(format!(
                "`{full}` cannot be checked after it is sent: {}",
                self.hide.text(&problem)
            ));
        }
        if let Err(wrong) = self.place(&read.text, &full) {
            why.push(self.hide.text(&wrong));
        }
        if read.text == "end" && self.device.syntax() == Syntax::Ios {
            self.ended = Some(index);
        }
        if !why.is_empty() {
            let only_short = !read.words.is_empty() && why.len() == 1;
            self.refused.push(Refused {
                index,
                given,
                full: (!read.words.is_empty()).then_some(full),
                why: why.join(", and "),
                words: read.words,
                may_be_sent: readings.is_some() && only_short,
                only_short,
                section,
            });
        }
    }

    /// Whether a person has said that this line is to be sent as it is.
    fn says_so(&self, line: &str) -> bool {
        self.as_typed
            .iter()
            .any(|typed| typed.trim() == line || ifname::tidy(typed) == line)
    }

    /// Everything a line may mean with the word at `at` written out as each of
    /// `several`. `None` for one that is not sent as it is, whoever says so:
    /// where it holds a secret nobody would know that it does, and where it
    /// opens a section the lines after it would be typed into another than the
    /// plan says.
    fn readings(&self, text: &str, at: usize, several: &[&str]) -> Option<Vec<String>> {
        let words = words_of(text);
        let mut readings: Vec<String> = several
            .iter()
            .map(|word| {
                let mut words = words.clone();
                words[at] = word;
                words.join(" ")
            })
            .collect();
        if readings.is_empty() {
            readings.push(text.to_string());
        }
        let fits = readings.iter().all(|reading| {
            let target = reading.strip_prefix("no ").unwrap_or(reading);
            self.hide.text(reading) == *reading
                && !hier::opens_section(target, self.device.syntax())
        });
        fits.then_some(readings)
    }

    fn send_as_typed(&mut self, line: &str, readings: Vec<String>) {
        self.send(line.to_string());
        if !self.out.as_typed.iter().any(|typed| typed.line == line) {
            self.out.as_typed.push(AsTyped {
                line: line.to_string(),
                readings,
            });
        }
    }

    /// The line with its keywords written out.
    fn written_out(&self, line: &str) -> Read {
        let mut read = Read {
            text: line.to_string(),
            words: Vec::new(),
            stuck: None,
            unknown: None,
        };
        if self.device.syntax() != Syntax::Ios {
            return read;
        }
        let mode = Mode::of(self.place.open()).filter(|_| !self.lost);
        // Once for each word that has to be written out, and once more.
        for _ in 0..=words_of(line).len() {
            // Examined with its value hidden: a community or a password made
            // of lower-case letters is a value, not a keyword somebody
            // abbreviated or one Nocturne does not know — and the word that
            // is reported ends up in an error or in the reasons for the risk.
            let shown = self.hide.text(&read.text);
            let names = ifname::mentions(&read.text);
            let short = match abbrev::look(&read.text, &shown, mode) {
                Look::Full => break,
                Look::Unknown(word) => {
                    // `ethernet 2` after `passive-interface` is a name.
                    let is_name = names
                        .iter()
                        .any(|name| read.text[name.clone()].split(' ').next() == Some(&word));
                    read.unknown = (!is_name).then_some(word);
                    break;
                }
                Look::Short(short) => short,
            };
            let words = words_of(&read.text);
            let mut full: Vec<(usize, &str)> = Vec::new();
            for word in &short {
                // `Vlan 99` after `passive-interface` is a name: it is the
                // device's own in the end, however it was typed.
                let is_name = words.get(word.at).is_some_and(|given| {
                    let start = given.as_ptr() as usize - read.text.as_ptr() as usize;
                    names.iter().any(|name| name.contains(&start))
                });
                if is_name {
                    continue;
                }
                match word.stands_for.as_slice() {
                    [one] => full.push((word.at, one)),
                    several => {
                        read.stuck = Some((
                            word.at,
                            abbrev::why(words[word.at], several),
                            several.to_vec(),
                        ));
                        return read;
                    }
                }
            }
            if full.is_empty() {
                break;
            }
            let mut text = read.text.clone();
            for (at, full) in full.into_iter().rev() {
                let given = words[at];
                let start = given.as_ptr() as usize - read.text.as_ptr() as usize;
                text.replace_range(start..start + given.len(), full);
                read.words.push(Word {
                    at,
                    given: given.to_string(),
                    full: full.to_string(),
                });
            }
            read.text = text;
        }
        read.words.sort_by_key(|word| word.at);
        read
    }

    /// The line as it was typed and as it reads, both with the value in it
    /// hidden: what a secret is known by are the words that are written out.
    fn quotable(&self, typed: &str, full: &str) -> (String, String) {
        let shown = self.hide.text(full);
        if typed == full {
            return (shown.clone(), shown);
        }
        if shown == full {
            return (typed.to_string(), shown);
        }
        let (typed, full, seen) = (words_of(typed), words_of(full), words_of(&shown));
        let mut given: Vec<&str> = Vec::new();
        for (at, word) in typed.iter().enumerate() {
            match (full.get(at), seen.get(at)) {
                (Some(full), Some(seen)) if full == seen => given.push(word),
                (_, Some(hidden)) => {
                    given.push(hidden);
                    if full.len() != seen.len() {
                        break;
                    }
                }
                _ => break,
            }
        }
        (given.join(" "), shown)
    }

    /// Put a line where it belongs, in the words of the device. An error is
    /// why it cannot be there. `shown` is the line as it may be quoted.
    fn place(&mut self, line: &str, shown: &str) -> Result<(), String> {
        let syntax = self.device.syntax();
        self.place.end_by_itself(line, syntax);
        let mut next = self.place.clone();
        next.follow(line, syntax);
        let lower = line.to_ascii_lowercase();
        if matches!(lower.as_str(), "exit" | "quit" | "end") {
            if next.open().is_empty() || !matches!(syntax, Syntax::Ios | Syntax::Vrp) {
                self.set_apart();
                next = Place::default();
                self.lost = false;
            }
            self.send(line.to_string());
            self.place = next;
            return Ok(());
        }
        if hier::opens_section(line, syntax) {
            let result = self.enter(line, next);
            if result.is_err() {
                // What it holds is still read as what it would hold.
                self.set_apart();
                self.place.follow(line, syntax);
            }
            self.lost = false;
            return result;
        }
        if next.open().len() < self.place.open().len() && !line.starts_with("default ") {
            // `exit-address-family`
            self.send(line.to_string());
            self.place = next;
            return Ok(());
        }
        self.where_it_stands(line, shown)?;
        let sent = self.in_its_words(line)?;
        if line.starts_with("default interface ") {
            self.set_apart();
        }
        self.place = next;
        self.say(line, &sent);
        for line in sent {
            self.send(line);
        }
        Ok(())
    }

    /// Whether a line that opens no section may stand where it does.
    fn where_it_stands(&self, line: &str, shown: &str) -> Result<(), String> {
        if self.lost {
            return Ok(());
        }
        let Some(open) = self.place.open().first() else {
            let lower = line.to_ascii_lowercase();
            let bare = lower.strip_prefix("no ").unwrap_or(&lower);
            // `spanning-tree portfast default` is for all the ports there are.
            let stray = SUB_COMMANDS
                .iter()
                .find(|sub| bare.starts_with(**sub))
                .filter(|_| !hier::is_global(line, self.device.syntax()));
            return match stray {
                Some(sub) => Err(format!(
                    "`{shown}` is a sub-command (`{}` belongs inside a section): put the `interface …`, `line …`, `router …` or `vlan …` line it belongs to in front of it",
                    sub.trim()
                )),
                None => Ok(()),
            };
        };
        if !hier::is_global(line, self.device.syntax()) || hier::belongs_in(line, open) {
            return Ok(());
        }
        let exits = match self.place.open().len() {
            1 => "an `exit`".to_string(),
            deep => format!("`exit` {deep} times"),
        };
        Err(format!(
            "`{shown}` is a top-level command but `{open}` is still open. Put {exits} in front of it: Nocturne will not guess whether you meant it to apply to `{open}`"
        ))
    }

    /// A line that opens a section; `next` is where it leads.
    fn enter(&mut self, line: &str, next: Place) -> Result<(), String> {
        let syntax = self.device.syntax();
        let (path, _) = next.open().split_at(next.open().len().saturating_sub(1));
        let headers = if let Some((_, headers)) = self.device.ports_of(line)? {
            headers
        } else if let Some(own) = self.device.names.header(line)? {
            vec![own]
        } else {
            let tidy = self.device.with_its_port(ifname::tidy(line))?;
            self.device.sections.header(path, &tidy)?
        };
        for header in &headers {
            if let Some(doubt) = self.device.nearly(path, header) {
                self.out.doubts.push(doubt);
            }
            self.device.sections.made(path, header);
        }
        self.say(line, &headers);
        if path.is_empty() {
            self.set_apart();
            self.place.follow(&headers[0], syntax);
            match headers.as_slice() {
                [one] => self.send(one.clone()),
                _ => {
                    self.together = Some(Together {
                        headers,
                        body: Vec::new(),
                    });
                }
            }
        } else {
            self.place.follow(&headers[0], syntax);
            for header in headers {
                self.send(header);
            }
        }
        Ok(())
    }

    /// What is sent for a line that opens no section.
    fn in_its_words(&mut self, line: &str) -> Result<Vec<String>, String> {
        if !self.device.is_read() {
            return Ok(vec![line.to_string()]);
        }
        if let Some((verb, headers)) = self.device.ports_of(line)? {
            return Ok(headers
                .iter()
                .map(|header| format!("{verb}{header}"))
                .collect());
        }
        if let Some(own) = self.device.names.header(line)? {
            return Ok(vec![own]);
        }
        let syntax = self.device.syntax();
        let tidy = ifname::tidy(line);
        if syntax == Syntax::Ios {
            if let Some(target) = tidy.strip_prefix("no ")
                && let Some(own) = self.removes(target)?
            {
                return Ok(vec![format!("no {own}")]);
            }
            self.device.sections.line(&tidy)?;
        }
        let in_session = self
            .place
            .open()
            .first()
            .is_some_and(|open| open.starts_with("monitor session "));
        let each = Some(syntax)
            .filter(|syntax| *syntax == Syntax::Ios)
            .and_then(|_| hier::one_port_each(&tidy, in_session))
            .unwrap_or_else(|| vec![tidy]);
        each.iter()
            .map(|line| self.device.names.line(line))
            .collect()
    }

    /// The section `no <target>` removes, as the device writes it.
    fn removes(&mut self, target: &str) -> Result<Option<String>, String> {
        let sections = &mut self.device.sections;
        if let Some(number) = target.strip_prefix("access-list ")
            && let Some(own) = sections.list(number)
        {
            let own = own.to_string();
            sections.gone(&own);
            return Ok(Some(own));
        }
        if !hier::opens_section(target, Syntax::Ios) {
            return Ok(None);
        }
        // Inside a section it is one of that section's.
        if hier::opens_nested(target, Syntax::Ios) && !self.place.open().is_empty() {
            for depth in (1..=self.place.open().len()).rev() {
                let path = &self.place.open()[..depth];
                let own = sections.header(path, target)?.remove(0);
                if sections.has(path, &own) {
                    return Ok(Some(own));
                }
            }
            return Ok(None);
        }
        let own = sections.removed(target)?;
        sections.gone(&own);
        Ok(Some(own))
    }

    /// Note what is sent for a line, where that is not the line.
    fn say(&mut self, given: &str, sent: &[String]) {
        if !self.device.is_read() || sent == [ifname::tidy(given)] {
            return;
        }
        let written = Written {
            given: given.to_string(),
            sent: sent.to_vec(),
        };
        if !self.out.written.contains(&written) {
            self.out.written.push(written);
        }
    }

    fn send(&mut self, line: String) {
        match &mut self.together {
            Some(together) => together.body.push(line),
            None => self.out.commands.push(line),
        }
    }

    /// The sections a header named together are over: each of them, with all
    /// that was typed for them.
    fn set_apart(&mut self) {
        if let Some(Together { headers, body }) = self.together.take() {
            for header in headers {
                self.out.commands.push(header);
                self.out.commands.extend(body.iter().cloned());
            }
        }
    }
}

/// Which words of a line are not written out: a clause.
fn short_words(words: &[Word]) -> String {
    let (capitals, cut): (Vec<&Word>, Vec<&Word>) = words
        .iter()
        .partition(|word| word.given.eq_ignore_ascii_case(&word.full));
    let mut said = Vec::new();
    match cut.as_slice() {
        [] => {}
        [one] => said.push(abbrev::why(&one.given, &[&one.full])),
        several => {
            let given: Vec<&str> = several.iter().map(|word| word.given.as_str()).collect();
            let full: Vec<&str> = several.iter().map(|word| word.full.as_str()).collect();
            said.push(format!(
                "{} are abbreviations of {}",
                quoted(&given, "and"),
                quoted(&full, "and")
            ));
        }
    }
    said.extend(
        capitals
            .iter()
            .map(|word| abbrev::why(&word.given, &[&word.full])),
    );
    said.join(", and ")
}

/// Every line that was refused, as one error.
fn refusal(refused: Vec<Refused>, hide: &Hider) -> AppError {
    const SHOWN: usize = 4;
    const WHY: &str = "A change is read by people and compared with the device afterwards, so Nocturne will not guess what an abbreviation meant.";
    let more = |shown: usize| match refused.len().saturating_sub(shown) {
        0 => String::new(),
        more => format!(" And {more} more."),
    };
    let message = match refused.as_slice() {
        [one] if one.only_short => {
            let words = if one.words.len() > 1 {
                "keywords"
            } else {
                "keyword"
            };
            match &one.full {
                // Taken over as it stands, it would send the placeholder.
                Some(full) if !full.contains(HIDDEN) => {
                    format!("{}; write `{full}`. {WHY}", one.why)
                }
                _ => format!("{}; write the {words} out in full. {WHY}", one.why),
            }
        }
        [one] => format!("{}.", one.said()),
        lines if lines.iter().all(|line| line.only_short) => format!(
            "{} of these lines are not written out in full. {}{} {WHY}",
            lines.len(),
            lines
                .iter()
                .take(SHOWN)
                .map(|line| match &line.full {
                    Some(full) => format!("`{}` is `{full}`.", line.given),
                    None => format!("In `{}`, {}.", line.given, line.why),
                })
                .collect::<Vec<_>>()
                .join(" "),
            more(SHOWN)
        ),
        lines => format!(
            "{} of these lines cannot be planned as they are written. {}{}",
            lines.len(),
            lines
                .iter()
                .take(SHOWN)
                .map(|line| format!("Line {}: {}.", line.index + 1, line.said()))
                .collect::<Vec<_>>()
                .join(" "),
            more(SHOWN)
        ),
    };
    let first = &refused[0];
    let details = json!({
        "index": first.index,
        "line": first.given,
        "section": first.section,
        "lines": refused,
    });
    AppError::invalid(hide.text(&message)).with_details(details)
}

// --------------------------------------------------- an intended configuration

/// A configuration somebody wrote, in the words of the device.
pub(crate) struct Configured {
    pub(crate) text: String,
    pub(crate) written: Vec<Written>,
    pub(crate) doubts: Vec<Doubt>,
}

/// Of what is written otherwise in a configuration, what these commands send.
pub(crate) fn sent_for(written: Vec<Written>, commands: &[String]) -> Vec<Written> {
    let sent: HashSet<&str> = commands.iter().map(|line| line.trim()).collect();
    written
        .into_iter()
        .filter(|entry| entry.sent.iter().any(|line| sent.contains(line.as_str())))
        .collect()
}

/// Write a configuration the way the device would, so that the difference
/// between the two is what they differ in. `exact`: it is the whole of one,
/// as an undo and a restore give it: most of it is the device's own words, and
/// none of them is changed for how it looks. An error is why it cannot be read.
pub(crate) fn config(text: &str, exact: bool, device: &mut Device) -> Result<Configured, String> {
    let mut out = Configured {
        text: text.to_string(),
        written: Vec::new(),
        doubts: Vec::new(),
    };
    if !device.is_read() {
        return Ok(out);
    }
    let syntax = device.syntax();
    let mut tree = ConfigTree::parse(text, syntax);
    let mut roots: Vec<Node> = Vec::with_capacity(tree.roots.len());
    for node in tree.roots {
        if let Some(why) = cut_short(&node.text, exact) {
            return Err(why);
        }
        let Node { text, children } = node;
        let headers = headers(&text, &[], exact, device, &mut out.written)?;
        // A list the device prints as lines has no section to compare with.
        if let Some(number) = device.sections.printed_as_lines(&headers[0]) {
            for entry in &children {
                if entry.text.starts_with(|c: char| c.is_ascii_digit()) {
                    return Err(format!(
                        "`{}` in `{}`: `{}` prints access list {number} without the numbers of its entries, so which of them that is cannot be told. Write the entries without",
                        entry.text,
                        headers[0],
                        device.sections.device()
                    ));
                }
                roots.push(Node {
                    text: format!("access-list {number} {}", entry.text),
                    children: Vec::new(),
                });
            }
            continue;
        }
        let children = inside(children, &headers[..1], exact, device, &mut out.written)?;
        for header in headers {
            // One section under two spellings is one, as it is on the device
            // they are typed into.
            let is_section = hier::opens_section(&header, syntax);
            match roots
                .iter_mut()
                .find(|open| is_section && open.text == header)
            {
                Some(open) => open.children.extend(children.iter().cloned()),
                None => {
                    if is_section && !exact {
                        out.doubts.extend(device.nearly(&[], &header));
                    }
                    device.sections.made(&[], &header);
                    roots.push(Node {
                        text: header,
                        children: children.clone(),
                    });
                }
            }
        }
    }
    tree.roots = roots;
    if !out.written.is_empty() || tree != ConfigTree::parse(text, syntax) {
        out.text = tree.render();
    }
    Ok(out)
}

/// A line of a configuration in the words of the device; several where it is
/// the header of several sections.
fn headers(
    line: &str,
    path: &[String],
    exact: bool,
    device: &Device,
    written: &mut Vec<Written>,
) -> Result<Vec<String>, String> {
    if device.own.contains(line) {
        return Ok(vec![line.to_string()]);
    }
    let tidy = ifname::tidy(line);
    let sent = if let Some((verb, headers)) = device.ports_of(&tidy)? {
        headers
            .iter()
            .map(|header| format!("{verb}{header}"))
            .collect()
    } else if let Some(own) = device.names.header(&tidy)? {
        vec![own]
    } else if device.syntax() == Syntax::Ios && hier::opens_section(&tidy, Syntax::Ios) {
        match device
            .sections
            .header(path, &device.with_its_port(tidy.clone())?)
        {
            Ok(own) => own,
            // What a device had once is no slip, and it is put back even
            // where it has become something else since.
            Err(_) if exact => vec![tidy.clone()],
            Err(why) => return Err(why),
        }
    } else {
        if device.syntax() == Syntax::Ios && path.is_empty() {
            device.sections.line(&tidy)?;
        }
        vec![device.names.line(&tidy)?]
    };
    if sent == [tidy] {
        return Ok(if exact { vec![line.to_string()] } else { sent });
    }
    let entry = Written {
        given: line.to_string(),
        sent: sent.clone(),
    };
    if !written.contains(&entry) {
        written.push(entry);
    }
    Ok(sent)
}

fn inside(
    nodes: Vec<Node>,
    path: &[String],
    exact: bool,
    device: &Device,
    written: &mut Vec<Written>,
) -> Result<Vec<Node>, String> {
    let mut out = Vec::with_capacity(nodes.len());
    for Node { text, children } in nodes {
        for text in headers(&text, path, exact, device, written)? {
            let path = [path, std::slice::from_ref(&text)].concat();
            out.push(Node {
                children: inside(children.clone(), &path, exact, device, written)?,
                text,
            });
        }
    }
    Ok(out)
}

/// `int gi0/1`: the header of a section with its keyword cut short, which no
/// device prints. In a configuration it would be a line of its own that the
/// device completes and Nocturne does not find again, and the section it
/// means would be missing. Where the text may be a device's own, only an
/// interface is looked for: a word nobody here knows must not keep a device
/// from being put back.
fn cut_short(line: &str, exact: bool) -> Option<String> {
    let Look::Short(short) = abbrev::look(line, line, Some(Mode::Global)) else {
        return None;
    };
    let mut words: Vec<&str> = words_of(line);
    for word in &short {
        let [full] = word.stands_for.as_slice() else {
            return None;
        };
        words[word.at] = full;
    }
    let full = words.join(" ");
    let header = ["no ", "default "]
        .iter()
        .find_map(|verb| full.strip_prefix(verb))
        .unwrap_or(&full);
    (header.starts_with("interface ")
        || !exact && hier::opens_section(header, Syntax::Ios))
    .then(|| {
        format!(
            "`{line}` is `{full}` with its words cut short, which no device writes: write them out in full"
        )
    })
}

/// The commands worked out from a configuration somebody wrote hold nothing that
/// belongs to the session it was copied from. An error is what does.
pub(crate) fn no_session_lines(
    commands: &[String],
    device: &Device,
    hide: &Hider,
) -> Result<(), String> {
    let mut place = Place::default();
    for line in commands {
        if let Some(why) = device.is_for_the_session(line, Mode::of(place.open())) {
            return Err(format!("`{}` {why}", hide.line(line)));
        }
        place.follow(line, device.syntax());
    }
    Ok(())
}

/// The lines of an intended configuration that look cut short, among the
/// commands worked out from it: they are sent as they are, and the device
/// will write them otherwise. An error is one with a secret value behind the
/// word cut short, which nothing would know for one.
pub(crate) fn short_lines(
    commands: &[String],
    syntax: Syntax,
    hide: &Hider,
) -> Result<Vec<Doubt>, String> {
    let mut place = Place::default();
    let mut doubts = Vec::new();
    if syntax != Syntax::Ios {
        return Ok(doubts);
    }
    for line in commands {
        let shown = hide.text(line);
        if let Look::Short(short) = abbrev::look(line, &shown, Mode::of(place.open())) {
            let words = words_of(line);
            let first = &short[0];
            let mut full = words.clone();
            for word in &short {
                full[word.at] = word.stands_for[0];
            }
            let full = full.join(" ");
            hide.learn_lines(std::slice::from_ref(&full));
            let hidden = hide.text(&full);
            if hidden != full {
                return Err(format!(
                    "{}, in `{hidden}`; write it out in full, so that the value behind it can be kept secret",
                    abbrev::why(words[first.at], &first.stands_for)
                ));
            }
            doubts.push(Doubt {
                warning: format!(
                    "`{shown}` looks cut short: {}. It is sent as it is, and the check after the change will not find it if `{}` is what the device writes.",
                    abbrev::why(words[first.at], &first.stands_for),
                    first.stands_for[0]
                ),
                reason: format!("`{shown}` is not written out in full"),
            });
        }
        place.follow(line, syntax);
    }
    Ok(doubts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|line| line.to_string()).collect()
    }

    /// The checks of a hand-written list, with the engine's own rules for
    /// what is a secret.
    fn validate_lines(lines: &[String], syntax: Syntax) -> AppResult<(Vec<String>, Vec<String>)> {
        let hide = Hider::for_patterns(&[]);
        let mut device = Device {
            syntax: Some(syntax),
            ..Device::default()
        };
        super::lines(lines, &[], &Typing::default(), &mut device, &hide)
            .map(|typed| (typed.commands, typed.unknown))
    }

    #[test]
    fn hand_written_lines_keep_their_order_and_drop_blanks() {
        let (commands, unknown) = validate_lines(
            &lines(&[
                "interface GigabitEthernet0/2",
                "",
                "! a comment",
                " description desk 14 ",
                "exit",
                "ntp server 192.0.2.1",
            ]),
            Syntax::Ios,
        )
        .unwrap();
        assert_eq!(
            commands,
            vec![
                "interface GigabitEthernet0/2",
                "description desk 14",
                "exit",
                "ntp server 192.0.2.1"
            ]
        );
        assert!(unknown.is_empty());
    }

    /// The configurations in the fixtures of `nocturne-drivers`, each typed on
    /// the device that printed it: nothing in them is cut short, and nothing
    /// is said in other words.
    #[test]
    fn what_a_device_prints_is_taken_as_it_is() {
        let (registry, _) = nocturne_drivers::profile::Registry::builtin();
        for (id, config) in [
            (
                "cisco_ios",
                include_str!(
                    "../../nocturne-drivers/tests/profiles/cisco_ios/config/access-switch.txt"
                ),
            ),
            (
                "cisco_ios",
                include_str!(
                    "../../nocturne-drivers/tests/profiles/cisco_ios/config/asr-subinterfaces.txt"
                ),
            ),
            (
                "cisco_nxos",
                include_str!(
                    "../../nocturne-drivers/tests/profiles/cisco_nxos/config/leaf-switch.txt"
                ),
            ),
            (
                "arista_eos",
                include_str!(
                    "../../nocturne-drivers/tests/profiles/arista_eos/config/leaf-switch.txt"
                ),
            ),
        ] {
            let platform = registry.get(id).expect(id);
            let tree = ConfigTree::parse(config, Syntax::Ios);
            let hide = Hider::for_patterns(&platform.profile.config.secrets);
            let printed = sent(&tree.roots);
            assert_eq!(
                short_lines(&printed, Syntax::Ios, &hide),
                Ok(Vec::new()),
                "{id}"
            );
            for exact in [false, true] {
                let mut device = Device::of(&tree, &platform, "SW1");
                let read = config_of(config, exact, &mut device);
                assert_eq!(read.written, [], "{id}");
                assert_eq!(read.doubts, [], "{id}");
                assert_eq!(ConfigTree::parse(&read.text, Syntax::Ios), tree, "{id}");
                assert_eq!(device.doubts(&printed), [], "{id}");
            }
        }
    }

    /// The lines that make this configuration, each section left before the
    /// next.
    fn sent(nodes: &[Node]) -> Vec<String> {
        nodes
            .iter()
            .flat_map(|node| {
                let mut lines = vec![node.text.clone()];
                if !node.children.is_empty() || hier::opens_section(&node.text, Syntax::Ios) {
                    lines.extend(sent(&node.children));
                    lines.push("exit".into());
                }
                lines
            })
            .collect()
    }

    #[test]
    fn a_line_that_is_written_out_is_never_taken_for_one_cut_short() {
        let hide = Hider::for_patterns(&[]);
        let (registry, _) = nocturne_drivers::profile::Registry::builtin();
        let ios = registry.get("cisco_ios").unwrap();
        let mut all = 0;
        let mut refusals = Vec::new();
        for (from, text) in [
            ("ios-lines", include_str!("../tests/fixtures/ios-lines.txt")),
            (
                "more-lines",
                include_str!("../tests/fixtures/more-lines.txt"),
            ),
            (
                "an IOS XR router",
                include_str!("../../nocturne-drivers/tests/profiles/cisco_xr/config/edge-rtr.txt"),
            ),
            (
                "an NX-OS switch",
                include_str!(
                    "../../nocturne-drivers/tests/profiles/cisco_nxos/config/leaf-switch.txt"
                ),
            ),
            (
                "an EOS switch",
                include_str!(
                    "../../nocturne-drivers/tests/profiles/arista_eos/config/leaf-switch.txt"
                ),
            ),
            (
                "an IOS switch",
                include_str!(
                    "../../nocturne-drivers/tests/profiles/cisco_ios/config/access-switch.txt"
                ),
            ),
            (
                "an IOS XE router",
                include_str!(
                    "../../nocturne-drivers/tests/profiles/cisco_ios/config/asr-subinterfaces.txt"
                ),
            ),
        ] {
            let mut printed = sent(&ConfigTree::parse(text, Syntax::Ios).roots);
            // The text of a banner goes on: that is no line anybody types.
            printed.retain(|line| !line.contains('\n'));
            all += printed.iter().filter(|line| *line != "exit").count();
            for line in &printed {
                let verdict = ios.policy().classify(line);
                // A wrong image in `boot system` and the switch is gone, and
                // `hw-module` takes the power of a module away.
                if verdict.class == nocturne_drivers::policy::CommandClass::Dangerous
                    && !line.starts_with("boot system ")
                    && !line.starts_with("hw-module ")
                {
                    refusals.push(format!("{from}: `{line}` ({})", verdict.reason));
                }
            }
            let mut device = Device {
                syntax: Some(Syntax::Ios),
                ..Device::default()
            };
            let read = super::lines(&printed, &[], &Typing::default(), &mut device, &hide);
            if let Err(refused) = read {
                for line in refused.details.unwrap()["lines"].as_array().unwrap() {
                    refusals.push(format!("{from}: {} ({})", line["given"], line["why"]));
                }
            }
        }
        assert!(all > 3500, "{all}");
        assert!(
            refusals.is_empty(),
            "{} of {all}:\n{}",
            refusals.len(),
            refusals.join("\n")
        );
    }

    /// Half a change put into force, or thrown away, in the middle of it: on
    /// every grammar, by what its profile says a session does.
    #[test]
    fn what_a_session_does_with_a_configuration_is_no_line_of_one() {
        let (registry, _) = nocturne_drivers::profile::Registry::builtin();
        for (id, line, belongs) in [
            ("juniper_junos", "commit", true),
            ("juniper_junos", "commit confirmed 5", true),
            ("juniper_junos", "commit and-quit", true),
            ("juniper_junos", "rollback 0", true),
            ("juniper_junos", "configure exclusive", true),
            ("juniper_junos", "set system host-name R2", false),
            ("juniper_junos", "delete interfaces ge-0/0/1", false),
            ("juniper_junos", "exit", false),
            ("cisco_xr", "commit replace", true),
            ("cisco_xr", "abort", true),
            ("cisco_xr", "community-set C", false),
            ("cisco_xr", "exit", false),
            (
                "cisco_nxos",
                "copy running-config startup-config vdc-all",
                true,
            ),
            (
                "cisco_ios",
                "copy system:running-config nvram:startup-config",
                true,
            ),
            ("cisco_ios", "write file", true),
            ("cisco_ios", "no shutdown", false),
            ("cisco_ios", "end", false),
        ] {
            let platform = registry.get(id).expect(id);
            let tree = ConfigTree::default();
            let device = Device::of(&tree, &platform, "R1");
            let mode = (platform.profile.config.syntax == Syntax::Ios).then_some(Mode::Global);
            let why = device.is_for_the_session(line, mode);
            assert_eq!(why.is_some(), belongs, "{id}: {line}: {why:?}");
        }
    }

    fn config_of(text: &str, exact: bool, device: &mut Device) -> Configured {
        super::config(text, exact, device).expect("a configuration a device printed")
    }

    #[test]
    fn a_sub_command_without_its_section_is_refused() {
        let err = validate_lines(&lines(&["switchport access vlan 10"]), Syntax::Ios).unwrap_err();
        assert_eq!(err.code, "invalid");
        assert!(err.message.contains("sub-command"), "{}", err.message);

        // …and a top-level command inside an open section is refused too.
        let err = validate_lines(
            &lines(&["interface Gi0/1", "description x", "hostname OTHER"]),
            Syntax::Ios,
        )
        .unwrap_err();
        assert!(err.message.contains("exit"), "{}", err.message);

        // With the `exit` it is fine.
        assert!(
            validate_lines(
                &lines(&["interface Gi0/1", "description x", "exit", "hostname OTHER"]),
                Syntax::Ios
            )
            .is_ok()
        );
    }

    #[test]
    fn unknown_words_are_reported_but_the_line_is_kept() {
        let (commands, unknown) =
            validate_lines(&lines(&["frobnicate the-widget"]), Syntax::Ios).unwrap();
        assert_eq!(commands, vec!["frobnicate the-widget"]);
        assert_eq!(unknown, vec!["frobnicate"]);
    }

    #[test]
    fn a_secret_is_a_value_not_a_keyword_and_a_refusal_does_not_quote_it() {
        // A secret made of lower-case letters used to be taken for a keyword
        // Nocturne does not know (and named in the reasons for the risk), or
        // for an abbreviation of one it does (and the line refused).
        let (commands, unknown) = validate_lines(
            &lines(&[
                "enable secret lowercaseenablepw",
                "line vty 0 4",
                "password pass",
                "exit",
            ]),
            Syntax::Ios,
        )
        .unwrap();
        assert_eq!(
            commands,
            vec![
                "enable secret lowercaseenablepw",
                "line vty 0 4",
                "password pass",
                "exit"
            ],
            "what will be sent is what was written"
        );
        assert!(unknown.is_empty(), "{unknown:?}");

        // A refusal quotes the line with the value hidden…
        let err = validate_lines(
            &lines(&["neighbor 192.0.2.1 password lowercasebgppw"]),
            Syntax::Ios,
        )
        .unwrap_err();
        assert!(
            err.message
                .contains("`neighbor 192.0.2.1 password <hidden>` is a sub-command"),
            "{}",
            err.message
        );
        let details = err.details.clone().unwrap();
        assert_eq!(details["index"], 0);
        assert_eq!(details["line"], "neighbor 192.0.2.1 password <hidden>");
        assert!(
            !serde_json::to_string(&err)
                .unwrap()
                .contains("lowercasebgppw")
        );

        // …also where a secret is known by keywords that are cut short.
        let err = validate_lines(
            &lines(&["hostname SW1", "en sec lowercaseenablepw"]),
            Syntax::Ios,
        )
        .unwrap_err();
        assert!(
            err.message
                .contains("`en` and `sec` are abbreviations of `enable` and `secret`"),
            "{}",
            err.message
        );
        assert_eq!(
            err.details.clone().unwrap()["lines"],
            json!([{
                "index": 1,
                "given": "en sec <hidden>",
                "full": "enable secret <hidden>",
                "why": "`en` and `sec` are abbreviations of `enable` and `secret`",
                "words": [
                    {"at": 0, "given": "en", "full": "enable"},
                    {"at": 1, "given": "sec", "full": "secret"},
                ],
                "may_be_sent": false,
            }])
        );
        assert!(
            !serde_json::to_string(&err)
                .unwrap()
                .contains("lowercaseenablepw")
        );
    }
}
