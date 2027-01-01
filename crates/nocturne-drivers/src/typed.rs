//! What of a text a console would not take as that text.
//!
//! Everything Nocturne sends to a device is typed into a console that has a
//! line editor, and to a line editor some characters are not text but keys:
//! `^U` takes the line back, a tab completes the word before it, `?` is
//! answered with help and never becomes part of the line. A console that
//! reads seven bits of every byte takes ordinary letters for keys as well:
//! the two bytes of `ي` arrive as `Y` and Enter. What runs is then not what
//! somebody read and approved.
//!
//! So a line is looked at before it is typed, and it is typed whole or not at
//! all. How a platform reads what is typed to it is data in its profile
//! (`cli.typing`, [`Typing`]); a profile that says nothing gets the strictest
//! reading there is, because refusing a line costs a person a minute and
//! typing a wrong one can cost a site.
//!
//! [`CliSession`](crate::session::CliSession) asks here about every command
//! it types, whoever calls. Others ask earlier, where somebody can still do
//! something about the answer.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

/// The letters a console takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Characters {
    /// Latin letters, digits and signs (ASCII) only. Of any other letter the
    /// console may keep seven bits of each byte, which makes keys of it.
    #[default]
    Ascii,
    /// UTF-8: a letter of any script is that letter.
    Utf8,
}

/// How a platform reads what is typed to it (`cli.typing` in a profile).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Typing {
    pub characters: Characters,
    /// The sign that is answered with help at once; `null` when there is none.
    pub help_key: Option<char>,
    /// What to type to have the help key taken as text, if there is a way
    /// (`"\x16?"`: Ctrl+V, then the sign). One that begins with a backslash
    /// is an escape of the platform's quoted strings and works only between
    /// double quotation marks. Without it a line with the help key in it is
    /// refused.
    pub help_as: Option<String>,
    /// Between double quotation marks the console reads a backslash and two
    /// hexadecimal digits as one byte, so a letter it does not take can be
    /// written as its bytes (`\D9\85`), which are plain letters to type.
    pub byte_escapes: bool,
    /// The sign that ends a command in the middle of a line (`;`): what stands
    /// after it in a description is run as the next command.
    pub separator: Option<char>,
    /// The sign that is not text between double quotation marks either: the
    /// console puts something else in its place, and runs what follows it if
    /// that is a command (`$[…]`). Behind a backslash it is text.
    pub evaluates: Option<char>,
    /// The sign a shell puts an earlier command in the place of, out of a
    /// history nobody here has read (`!reload`, `!?reload?`), quoted or not.
    /// Before a blank, a `=` and at the end of a line it is text.
    pub recalls: Option<char>,
    /// The longest line the console takes; what is typed beyond it is lost.
    pub longest_line: usize,
    /// The kinds of `banner` (`motd`, `login`) whose text this console reads
    /// between two signs, over several lines too. On one that does not, the
    /// first line is an error and every line of the text is run as a command,
    /// so a kind that is not named here is not typed in several lines.
    pub banners: Vec<String>,
}

impl Default for Typing {
    fn default() -> Self {
        Typing {
            characters: Characters::Ascii,
            help_key: Some('?'),
            help_as: None,
            byte_escapes: false,
            separator: None,
            evaluates: None,
            recalls: None,
            longest_line: 253,
            banners: Vec::new(),
        }
    }
}

/// Why a text cannot be typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// A control character: a key press.
    Key,
    /// A tab, which completes the word before it.
    Tab,
    /// A line break where there may be none: the Enter key.
    Break,
    /// A letter the console does not take as that letter.
    Letter,
    /// A character nobody can see.
    Hidden,
    /// The help key.
    Help,
    /// A sign that makes a command of what follows it.
    Command,
    /// The line is longer than the console takes.
    Long,
    /// A banner whose text ends somewhere else than the line does.
    Banner,
}

/// The first thing in a text that a console would not take as that text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Untypable {
    pub reason: Reason,
    /// Where it stands: the first letter of the line is 1. For a line that is
    /// too long, the first letter that would be lost.
    pub letter: usize,
    /// The line it stands in, from 1, in a command of several lines.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row: Option<usize>,
    /// The character as it can be shown: `^U` for a key, the letter itself,
    /// `U+200B` for one that cannot be seen.
    pub character: String,
    /// Its number in Unicode: `U+0015`.
    pub code: String,
    /// What the console does with it, as the end of a sentence ("… it takes
    /// back everything typed before it"). Empty when it only spoils a letter.
    pub effect: String,
    /// The ordinary character to write instead, where there is one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instead: Option<String>,
    /// How long the line is and how long it may be, for a line that is too long.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length: Option<(usize, usize)>,
    /// What the line is about, as far as its words say ("the description").
    #[serde(skip)]
    about: &'static str,
    /// The way out as a sentence, where it takes more than another character.
    #[serde(skip)]
    way: Option<String>,
}

impl std::fmt::Display for Untypable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.sentence("this device"))
    }
}

impl Untypable {
    /// What is wrong, what the device would make of it, and the way out, for
    /// a person. `on` is the device as the sentence names it ("`SW1`"). The
    /// line itself is not quoted: it may hold a secret.
    pub fn sentence(&self, on: &str) -> String {
        let place = match self.row {
            Some(row) => format!("letter {} of line {row}", self.letter),
            None => format!("letter {}", self.letter),
        };
        let shown = &self.character;
        match self.reason {
            Reason::Key => format!(
                "`{shown}` ({place}) is a key press, not text: on {on} it {}, so what would run is not what is written here. Take it out.",
                self.effect
            ),
            Reason::Break => format!(
                "The line break ({place}) is the Enter key on {on}: what stands before it would run, and the rest would be another command. Give one command per line."
            ),
            Reason::Tab => format!(
                "The tab ({place}) cannot be typed on {on}: it {}. Write a blank instead.",
                self.effect
            ),
            Reason::Help => format!(
                "`{shown}` ({place}) cannot be typed on {on}: there it is the help key, which is answered at once and never becomes part of the line. {}",
                match &self.instead {
                    Some(way) => way.clone(),
                    None => "Write the line without it.".to_string(),
                }
            ),
            Reason::Command => format!(
                "`{shown}` ({place}) is not text on {on}: it {}. {}",
                self.effect,
                match &self.instead {
                    Some(way) => format!("Write `{way}` if it is meant as text."),
                    None => "Give one command per line, and leave it out of a text.".to_string(),
                }
            ),
            Reason::Hidden => format!(
                "A character that cannot be seen ({}, {place}) stands in the line, and {on} would not take it as it is meant. Take it out.",
                self.code
            ),
            Reason::Long => {
                let (length, limit) = self.length.unwrap_or_default();
                format!(
                    "This line is {length} letters long and {on} takes {limit}: the rest would be lost. Make it shorter, or raise `cli.typing.longest_line` in its device type if you know that it takes more."
                )
            }
            Reason::Banner if self.instead.is_some() => format!(
                "Nocturne cannot tell where the text of this banner ends on {on}: {}. {}",
                self.effect,
                self.instead.as_deref().unwrap_or_default()
            ),
            Reason::Banner => format!(
                "The text of this banner does not end where it should: {on} reads from the first `{shown}` to the next one and {}. Write the whole banner in one piece, and begin and end its text with a sign that does not occur in it.",
                self.effect
            ),
            Reason::Letter => {
                let what = match name(shown.chars().next().unwrap_or_default()) {
                    Some(name) => format!("{name} ({place})"),
                    None => format!("`{shown}` ({place})"),
                };
                let what = capital(&what);
                let way = match self.instead.as_deref() {
                    _ if self.way.is_some() => self.way.clone().unwrap_or_default(),
                    Some(" ") => "Write an ordinary blank instead.".to_string(),
                    Some(instead) => format!("Write `{instead}` instead."),
                    None => format!("Write {} in Latin letters.", self.about),
                };
                if self.effect.is_empty() {
                    format!("{what} cannot be typed on {on} as it stands. {way}")
                } else {
                    format!(
                        "{what} cannot be typed on {on}: it reads only plain Latin letters, digits and signs, and {}. {way}",
                        self.effect
                    )
                }
            }
        }
    }
}

fn capital(text: &str) -> String {
    let mut letters = text.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => String::new(),
    }
}

/// A text as it may be shown: a key as `^U`, a character that cannot be seen
/// (or looks like a blank and is none) as `<U+00A0>`.
pub fn visible(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if ch.is_ascii_control() {
            out.push_str(&caret(ch));
        } else if ch.is_control() || is_hidden(ch) || is_odd_blank(ch) {
            out.push_str(&format!("<{}>", code(ch)));
        } else {
            out.push(ch);
        }
    }
    out
}

/// A text with its tabs made into blanks, before anybody reads it: a tab
/// typed to a console completes the word before it. At the start of a line
/// each tab is one blank, so that an indented configuration keeps its levels;
/// between words a run of blanks with a tab in it becomes one blank.
pub fn without_tabs(text: &str) -> Cow<'_, str> {
    if !text.contains('\t') {
        return Cow::Borrowed(text);
    }
    let rows: Vec<String> = text
        .split('\n')
        .map(|row| {
            let content = row.trim_start_matches([' ', '\t']);
            let mut out = " ".repeat(row.len() - content.len());
            let mut blanks = String::new();
            for ch in content.chars() {
                if ch == ' ' || ch == '\t' {
                    blanks.push(ch);
                    continue;
                }
                out.push_str(if blanks.contains('\t') { " " } else { &blanks });
                blanks.clear();
                out.push(ch);
            }
            out.push_str(if blanks.contains('\t') { " " } else { &blanks });
            out
        })
        .collect();
    Cow::Owned(rows.join("\n"))
}

/// The first control character in a line that is a key press to any console
/// there is, whatever its type. For a text whose device type is not known, or
/// of which most is never typed.
pub fn key_press(line: &str) -> Option<Untypable> {
    line.chars()
        .enumerate()
        .find(|(_, ch)| ch.is_control())
        .map(|(at, ch)| key(ch, at + 1, None))
}

impl Typing {
    /// For a `banner …` whose text goes on after this line: the sign that
    /// will end it. Until then every line is its text and no command.
    pub fn opens_banner(&self, line: &str) -> Option<char> {
        let found = BANNER.captures(line)?;
        let sign = found.get(2)?;
        (self.reads_banner(&found[1]) && !line[sign.end()..].contains(sign.as_str()))
            .then(|| sign.as_str().chars().next())
            .flatten()
    }

    fn reads_banner(&self, kind: &str) -> bool {
        self.banners
            .iter()
            .any(|known| known.eq_ignore_ascii_case(kind))
    }

    /// What to type so that the console is left with exactly `text`, or the
    /// first thing in `text` that makes this impossible.
    ///
    /// A line break is the Enter key. It is taken only with `banners`, inside
    /// a complete `banner …`, which is one command in several lines on the
    /// platforms that have it; the breaks are still `\n` in the answer. With
    /// it a sign that ends a command is refused as well: of a command that only
    /// reads, each part is judged on its own (`policy.rs`).
    pub fn keys(&self, text: &str, banners: bool) -> Result<String, Box<Untypable>> {
        let mut banner = false;
        if banners && let Some(word) = CUT_SHORT.captures(text) {
            return Err(self.unknown_banner(text, word.get(1).map_or(0, |word| word.start())));
        }
        if banners && let Some(found) = BANNER.captures(text) {
            if !self.reads_banner(&found[1]) {
                self.other_banner(text, &found)?;
            } else if let Some(sign) = found.get(2) {
                self.banner_ends(text, sign.as_str(), sign.end())?;
                banner = true;
            }
        }
        let rows = text.split('\n').count();
        let mut out = String::with_capacity(text.len() + 2);
        for (index, row) in text.split('\n').enumerate() {
            if index > 0 {
                if !banner {
                    let before = text.split('\n').next().unwrap_or_default();
                    return Err(Box::new(Untypable {
                        reason: Reason::Break,
                        ..key('\n', before.chars().count() + 1, None)
                    }));
                }
                out.push('\n');
            }
            // The text of a banner is read as text, but not before its first
            // line has been read as a command.
            let separator = self
                .separator
                .filter(|_| banners && (index == 0 || !banner));
            out.push_str(&self.row(row, (rows > 1).then_some(index + 1), separator)?);
        }
        Ok(out)
    }

    /// What the console makes of the escapes in `text`, as far as it can be
    /// shown in plain letters: `q\3F` is `q?`, `\"` is `"`. Bytes of other
    /// letters stay as they are, which is how such a console shows them.
    pub(crate) fn as_read(&self, text: &str) -> String {
        if !self.byte_escapes {
            return text.to_string();
        }
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(at) = rest.find('\\') {
            out.push_str(&rest[..at]);
            rest = &rest[at..];
            let byte = rest
                .get(1..3)
                .filter(|digits| digits.bytes().all(|digit| digit.is_ascii_hexdigit()))
                .and_then(|digits| u8::from_str_radix(digits, 16).ok());
            let taken = match byte {
                Some(byte) if byte.is_ascii_graphic() || byte == b' ' => {
                    out.push(byte as char);
                    3
                }
                Some(_) => {
                    out.push_str(&rest[..3]);
                    3
                }
                // The letter behind the backslash, whatever it is.
                None => {
                    let letter = rest[1..].chars().next();
                    out.extend(letter);
                    1 + letter.map_or(0, char::len_utf8)
                }
            };
            rest = &rest[taken..];
        }
        out.push_str(rest);
        out
    }

    /// Whether `text` can be typed (see [`Typing::keys`]).
    pub fn check(&self, text: &str, banners: bool) -> Result<(), Box<Untypable>> {
        self.keys(text, banners).map(|_| ())
    }

    /// `line` with every letter that cannot be typed written the way the
    /// refusal of it says, if that makes a line that can be.
    pub fn written(&self, line: &str) -> Option<String> {
        let mut line = line.to_string();
        // Nothing gets shorter by it, and a line is looked at again for every
        // letter in it: one that has outgrown the console is given up.
        while line.chars().count() <= self.longest_line {
            let problem = match self.keys(&line, false) {
                Ok(_) => return Some(line),
                Err(problem) => problem,
            };
            let instead = problem.instead.as_deref()?;
            if !matches!(problem.reason, Reason::Letter | Reason::Command) {
                return None;
            }
            let (at, ch) = line.char_indices().nth(problem.letter - 1)?;
            line.replace_range(at..at + ch.len_utf8(), instead);
        }
        None
    }

    fn row(
        &self,
        row_text: &str,
        row: Option<usize>,
        separator: Option<char>,
    ) -> Result<String, Box<Untypable>> {
        let mut out = String::with_capacity(row_text.len() + 2);
        let mut quoted = false;
        // Backslashes directly before this letter: an odd number of them
        // makes it an escape.
        let mut slashes = 0usize;
        for (at, ch) in row_text.chars().enumerate() {
            let letter = at + 1;
            let escaped = slashes % 2 == 1;
            slashes = if ch == '\\' { slashes + 1 } else { 0 };
            if ch.is_control() {
                return Err(Box::new(key(ch, letter, row)));
            }
            if is_hidden(ch) {
                return Err(Box::new(Untypable {
                    reason: Reason::Hidden,
                    character: code(ch),
                    ..letter_problem(ch, letter, row, row_text, String::new())
                }));
            }
            if self.characters == Characters::Ascii && !ch.is_ascii() {
                let problem = |effect| letter_problem(ch, letter, row, row_text, effect);
                return Err(Box::new(if self.byte_escapes {
                    // The one console with such escapes (RouterOS) makes no
                    // key of a letter, it drops it.
                    let effect = "would leave this one out without a word".into();
                    as_bytes(problem(effect), ch, quoted)
                } else {
                    problem(seven_bits(ch))
                }));
            }
            if is_odd_blank(ch) {
                return Err(Box::new(letter_problem(
                    ch,
                    letter,
                    row,
                    row_text,
                    String::new(),
                )));
            }
            if ch == '"' && !escaped {
                quoted = !quoted;
            }
            let command = |effect: &str, instead: Option<String>| {
                Box::new(Untypable {
                    reason: Reason::Command,
                    effect: effect.into(),
                    instead,
                    ..letter_problem(ch, letter, row, row_text, String::new())
                })
            };
            if separator == Some(ch) {
                return Err(command(
                    "ends the command there, and what follows would be run as the next one",
                    None,
                ));
            }
            if self.recalls == Some(ch)
                && !matches!(row_text.chars().nth(letter), None | Some(' ' | '='))
            {
                return Err(command(
                    "puts an earlier command in its place, which would be run with the rest of the line",
                    None,
                ));
            }
            if self.evaluates == Some(ch) && quoted && !escaped {
                return Err(command(
                    "puts something else in its place, between quotation marks too, and runs what follows it if that is a command",
                    Some(format!("\\{ch}")),
                ));
            }
            if self.help_key != Some(ch) {
                out.push(ch);
                continue;
            }
            let refusal = |instead: Option<&str>| {
                Box::new(Untypable {
                    reason: Reason::Help,
                    effect: "answers it with help at once".into(),
                    instead: instead.map(str::to_string),
                    ..letter_problem(ch, letter, row, row_text, String::new())
                })
            };
            match self.help_as.as_deref() {
                None => return Err(refusal(None)),
                Some(way) if way.starts_with('\\') => {
                    if !quoted {
                        return Err(refusal(Some(
                            "Put the value between double quotation marks.",
                        )));
                    }
                    if escaped {
                        // Already written as an escape (`\?`): one way of
                        // writing it replaces the other.
                        out.pop();
                    }
                    out.push_str(way);
                }
                Some(way) => out.push_str(way),
            }
        }
        // Keys that only prepare the next one (Ctrl+V) take no room.
        let length = match self.characters {
            Characters::Ascii => out.chars().filter(|ch| !ch.is_control()).count(),
            // A console that takes UTF-8 counts bytes, if it counts at all.
            Characters::Utf8 => out.bytes().filter(|byte| !byte.is_ascii_control()).count(),
        };
        if length > self.longest_line {
            return Err(Box::new(Untypable {
                reason: Reason::Long,
                length: Some((length, self.longest_line)),
                effect: "loses the rest of the line".into(),
                // Not named: nothing is wrong with the letter that happens to
                // stand there, and it may be one of a secret.
                character: String::new(),
                code: String::new(),
                ..letter_problem(
                    row_text.chars().nth(self.longest_line).unwrap_or(' '),
                    self.longest_line + 1,
                    row,
                    row_text,
                    String::new(),
                )
            }));
        }
        Ok(out)
    }

    /// Whether the text of a banner ends exactly where the command ends. The
    /// console reads free text up to the next sign like the one it began
    /// with: if that comes early, the rest of the text is run as commands; if
    /// it never comes, the commands that follow become text.
    fn banner_ends(&self, text: &str, sign: &str, from: usize) -> Result<(), Box<Untypable>> {
        let body = &text[from..];
        let problem = |effect: &str| {
            Box::new(Untypable {
                reason: Reason::Banner,
                effect: effect.to_string(),
                ..letter_problem(
                    sign.chars().next().unwrap_or_default(),
                    text[..from].chars().count(),
                    None,
                    text,
                    String::new(),
                )
            })
        };
        let Some(end) = body.find(sign) else {
            return Err(problem(
                "would take the commands after it for a part of the text",
            ));
        };
        let after = body[end + sign.len()..].trim_end();
        // A device prints its own sign, Ctrl+C, as the two characters `^C`,
        // and some read those two as one sign. A text that began with both
        // ends with both, so that it ends in the same place for either.
        let after = if sign == "^" && body.starts_with('C') {
            let Some(after) = after.strip_prefix('C') else {
                return Err(problem("may or may not end it at a `^` without its `C`"));
            };
            after
        } else {
            after
        };
        if after.contains('\n') {
            return Err(problem("would run the lines after it as commands"));
        }
        Ok(())
    }

    /// A `banner` whose next word is no kind this device type names. It may be
    /// one the console knows and the type does not, one cut short (`mot`), or
    /// the text itself, which IOS takes without a kind (`banner #Hi#`). It is
    /// typed only on one line, and only if the text ends on it whichever of
    /// these it is; else the lines after it would be text, or its text
    /// commands.
    fn other_banner(&self, text: &str, found: &regex::Captures<'_>) -> Result<(), Box<Untypable>> {
        let closed = |from: usize| {
            let mut letters = text[from..].chars();
            letters
                .next()
                .is_some_and(|sign| letters.any(|letter| letter == sign))
        };
        // A kind begins with a letter; anything else is the sign of the text.
        let may_be_kind = found[1].starts_with(|first: char| first.is_ascii_alphabetic());
        let ends = found
            .iter()
            .skip(1)
            .take(if may_be_kind { 2 } else { 1 })
            .flatten()
            .all(|part| closed(part.start()));
        if !text.contains('\n') && ends {
            return Ok(());
        }
        Err(self.unknown_banner(text, found.get(1).map_or(0, |word| word.start())))
    }

    fn unknown_banner(&self, text: &str, at: usize) -> Box<Untypable> {
        let known: Vec<String> = self
            .banners
            .iter()
            .map(|kind| format!("`banner {kind}`"))
            .collect();
        Box::new(Untypable {
            reason: Reason::Banner,
            effect: "its device type does not name this kind".into(),
            instead: Some(if known.is_empty() {
                "Set it by hand in the terminal.".into()
            } else {
                format!(
                    "Write out which one it is ({}), or set it by hand in the terminal.",
                    known.join(", ")
                )
            }),
            ..letter_problem(
                text[at..].chars().next().unwrap_or_default(),
                text[..at].chars().count() + 1,
                None,
                text,
                String::new(),
            )
        })
    }

    /// What is wrong with the values of this section of a profile.
    pub(crate) fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        if let Some(help) = self.help_key
            && !(help.is_ascii_punctuation() && !matches!(help, '"' | '\\'))
        {
            problems.push(format!(
                "cli.typing.help_key: `{}` is not a sign a console could answer with help",
                visible(&help.to_string())
            ));
        }
        match (&self.help_as, self.help_key) {
            (None, _) => {}
            (Some(_), None) => problems.push(
                "cli.typing.help_as: says how to type a help key, but `help_key` is null".into(),
            ),
            (Some(way), Some(help)) => {
                let signs: Vec<char> = way.chars().collect();
                // Nothing but Ctrl+V and an escape is known to do this, and
                // any other key in here would be a key press in every line.
                let known = match signs.as_slice() {
                    ['\u{16}', rest @ ..] => rest == [help],
                    ['\\', rest @ ..] => {
                        !rest.is_empty() && rest.iter().all(char::is_ascii_graphic)
                    }
                    _ => false,
                };
                if !known {
                    problems.push(format!(
                        "cli.typing.help_as: `{}` is neither Ctrl+V and the help key (`\"\\x16?\"`) nor an escape that begins with a backslash (`'\\3F'`)",
                        visible(way)
                    ));
                }
            }
        }
        for (at, sign) in [
            ("separator", self.separator),
            ("evaluates", self.evaluates),
            ("recalls", self.recalls),
        ] {
            if let Some(sign) = sign
                && !(sign.is_ascii_punctuation() && !matches!(sign, '"' | '\\'))
            {
                problems.push(format!(
                    "cli.typing.{at}: `{}` is not a sign a console could read this way",
                    visible(&sign.to_string())
                ));
            }
        }
        if self.longest_line < 40 {
            problems.push(format!(
                "cli.typing.longest_line: {} letters is less than an ordinary command",
                self.longest_line
            ));
        }
        for kind in &self.banners {
            if kind.is_empty() || !kind.chars().all(|ch| ch.is_ascii_lowercase() || ch == '-') {
                problems.push(format!(
                    "cli.typing.banners: `{}` is not the word after `banner`, in small letters",
                    visible(kind)
                ));
            }
        }
        problems
    }
}

/// `banner motd #…`: its kind, and the sign its text begins and ends with.
/// Blanks only, and never `\s`: what stands after a line break is another
/// command and not the kind of this one.
static BANNER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^ *banner +(\S+)(?: +(\S))?").expect("banner pattern"));

/// `bann motd #…`: a console completes the word, and the lines after it become
/// the text of a banner nobody saw as one. Alone, such a word opens nothing
/// (`BA` can be the end of a certificate).
static CUT_SHORT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^ *(b(?:a(?:n(?:n(?:e)?)?)?)?) +\S").expect("banner pattern")
});

fn caret(ch: char) -> String {
    match ch {
        '\u{7f}' => "^?".into(),
        ch => format!("^{}", char::from(ch as u8 + 0x40)),
    }
}

fn code(ch: char) -> String {
    format!("U+{:04X}", ch as u32)
}

/// What the usual line editors do with a control character, as the end of a
/// sentence, and how much harm that is: a letter of several bytes is named by
/// the worst key in it.
fn effect_of(byte: u8) -> (u8, &'static str) {
    match byte {
        b'\r' | b'\n' => (
            9,
            "runs what stands before it at once, as the Enter key does",
        ),
        0x1a => (8, "runs the line and leaves configuration mode"),
        0x03 => (7, "throws the line away and leaves configuration mode"),
        0x15 | 0x18 => (6, "takes back everything typed before it"),
        0x17 => (5, "takes back the word before it"),
        0x08 | 0x7f => (5, "takes back the letter before it"),
        0x04 => (5, "deletes a letter, or ends the session"),
        0x0b => (5, "cuts off the rest of the line"),
        0x10 => (5, "brings back an earlier command"),
        0x0e => (5, "brings back a later command"),
        0x19 => (5, "puts back what was taken away before"),
        0x01 => (4, "jumps to the start of the line"),
        0x05 => (4, "jumps to the end of the line"),
        0x02 => (4, "goes back one letter"),
        0x06 => (4, "goes on one letter"),
        0x14 => (4, "swaps the two letters before it"),
        0x1b => (4, "begins an editing key"),
        0x1e => (4, "stops the command that is running"),
        b'\t' => (4, "completes the word before it"),
        0x0c | 0x12 => (2, "draws the line again"),
        0x16 => (3, "makes the next key a part of the text"),
        0x13 => (3, "stops the output"),
        0x11 => (2, "lets the output go on"),
        _ => (1, "is taken for a key"),
    }
}

/// The name of the key behind a control character, for "may take it for …".
fn key_name(byte: u8) -> String {
    match byte {
        b'\r' | b'\n' => "the Enter key".into(),
        b'\t' => "the Tab key".into(),
        0x08 | 0x7f => "the Backspace key".into(),
        0x1b => "the Escape key".into(),
        0x00 | 0x1c..=0x1f => "a control key".into(),
        byte => format!("Ctrl+{}", char::from(byte + 0x40)),
    }
}

fn key(ch: char, letter: usize, row: Option<usize>) -> Untypable {
    let byte = u8::try_from(ch).unwrap_or(0);
    Untypable {
        reason: match ch {
            '\t' => Reason::Tab,
            '\n' => Reason::Break,
            _ => Reason::Key,
        },
        letter,
        row,
        character: if ch.is_ascii() { caret(ch) } else { code(ch) },
        code: code(ch),
        effect: effect_of(byte).1.to_string(),
        instead: (ch == '\t').then(|| " ".to_string()),
        length: None,
        about: "it",
        way: None,
    }
}

fn letter_problem(
    ch: char,
    letter: usize,
    row: Option<usize>,
    text: &str,
    effect: String,
) -> Untypable {
    Untypable {
        reason: Reason::Letter,
        letter,
        row,
        character: ch.to_string(),
        code: code(ch),
        effect,
        instead: ordinary(ch).map(str::to_string),
        length: None,
        about: about(text, letter),
        way: None,
    }
}

/// A letter that is not taken, on a console that takes its bytes as escapes
/// between quotation marks: a letter is worth keeping, a curly quotation mark
/// out of a document is still better written as the ordinary one.
fn as_bytes(problem: Untypable, ch: char, quoted: bool) -> Untypable {
    if problem.instead.is_some() && !ch.is_alphabetic() {
        let instead = problem.instead.map(|plain| match plain.as_str() {
            // An ordinary one would end the value it stands in.
            "\"" if quoted => "\\\"".to_string(),
            _ => plain,
        });
        return Untypable { instead, ..problem };
    }
    let bytes: String = ch
        .encode_utf8(&mut [0; 4])
        .bytes()
        .map(|byte| format!("\\{byte:02X}"))
        .collect();
    if quoted {
        Untypable {
            way: Some(format!(
                "Write `{bytes}` instead, which it reads as this letter."
            )),
            instead: Some(bytes),
            ..problem
        }
    } else {
        Untypable {
            way: Some(format!(
                "Put the value between double quotation marks and write `{bytes}` there, which it reads as this letter."
            )),
            instead: None,
            ..problem
        }
    }
}

/// What a console that keeps seven bits of every byte makes of a letter.
fn seven_bits(ch: char) -> String {
    let worst = ch
        .encode_utf8(&mut [0; 4])
        .bytes()
        .map(|byte| byte & 0x7f)
        .filter(u8::is_ascii_control)
        .max_by_key(|byte| effect_of(*byte).0);
    match worst {
        Some(byte) => format!("may take it for {}", key_name(byte)),
        None => "may make other letters of it".into(),
    }
}

/// What the line is about, as far as the words before the letter say.
fn about(text: &str, letter: usize) -> &'static str {
    let before: String = text
        .chars()
        .take(letter.saturating_sub(1))
        .collect::<String>()
        .to_ascii_lowercase();
    [
        ("description", "the description"),
        ("comment", "the comment"),
        ("remark", "the remark"),
        ("banner", "the banner"),
        ("location", "the location"),
        ("contact", "the contact"),
        ("password", "the password"),
        ("secret", "the secret"),
        ("name", "the name"),
    ]
    .into_iter()
    .find(|(word, _)| before.contains(word))
    .map_or("it", |(_, about)| about)
}

/// Characters that leave no mark on a screen, or change the order in which
/// the others are read. Nobody can approve what nobody can see.
fn is_hidden(ch: char) -> bool {
    matches!(
        ch as u32,
        0x00AD
            | 0x034F
            | 0x061C
            | 0x115F..=0x1160
            | 0x17B4..=0x17B5
            | 0x180B..=0x180F
            | 0x200B..=0x200F
            | 0x2028..=0x202E
            | 0x2060..=0x206F
            | 0x2800
            | 0x3164
            | 0xFE00..=0xFE0F
            | 0xFEFF
            | 0xFFA0
            | 0xFFF0..=0xFFFB
            | 0x1D173..=0x1D17A
            | 0xE0000..=0xE0FFF
    )
}

/// Looks like a blank and is none.
fn is_odd_blank(ch: char) -> bool {
    ch != ' ' && ch.is_whitespace() && !ch.is_control() && !is_hidden(ch)
}

/// The everyday ones out of a document or a chat, by name.
fn name(ch: char) -> Option<&'static str> {
    Some(match ch {
        '\u{a0}' | '\u{202f}' => "a no-break space",
        ch if is_odd_blank(ch) => "a special blank",
        '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}' => "a curly apostrophe",
        '\u{201c}' | '\u{201d}' | '\u{201e}' | '\u{201f}' => "a curly quotation mark",
        '\u{2010}'..='\u{2015}' | '\u{2212}' => "a long dash",
        '\u{2026}' => "the sign for three dots",
        _ => return None,
    })
}

/// The ordinary character that says the same.
fn ordinary(ch: char) -> Option<&'static str> {
    if is_odd_blank(ch) {
        return Some(" ");
    }
    const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
    // The digits of Arabic, of Persian and Kurdish, and the wide ones.
    for zero in [0x0660, 0x06F0, 0xFF10] {
        if let Some(digit) = (ch as u32).checked_sub(zero).filter(|digit| *digit < 10) {
            return Some(DIGITS[digit as usize]);
        }
    }
    Some(match ch {
        '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}' | '\u{2032}' | '´' => "'",
        '\u{201c}' | '\u{201d}' | '\u{201e}' | '\u{201f}' | '\u{2033}' | '«' | '»' => "\"",
        '\u{2010}'..='\u{2015}' | '\u{2212}' | '•' | '·' => "-",
        '\u{2026}' => "...",
        '×' => "x",
        '→' => "->",
        '←' => "<-",
        '،' => ",",
        '؛' => ";",
        'à' | 'á' | 'â' | 'ã' | 'å' | 'ā' | 'ă' | 'ą' => "a",
        'À' | 'Á' | 'Â' | 'Ã' | 'Å' | 'Ā' | 'Ă' | 'Ą' => "A",
        'ä' | 'æ' => "ae",
        'Ä' | 'Æ' => "Ae",
        'ç' | 'ć' | 'č' => "c",
        'Ç' | 'Ć' | 'Č' => "C",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ę' | 'ě' => "e",
        'È' | 'É' | 'Ê' | 'Ë' | 'Ē' | 'Ę' | 'Ě' => "E",
        'ğ' => "g",
        'Ğ' => "G",
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ı' => "i",
        'Ì' | 'Í' | 'Î' | 'Ï' | 'Ī' | 'İ' => "I",
        'ł' => "l",
        'Ł' => "L",
        'ñ' | 'ń' | 'ň' => "n",
        'Ñ' | 'Ń' | 'Ň' => "N",
        'ò' | 'ó' | 'ô' | 'õ' | 'ø' | 'ō' => "o",
        'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ø' | 'Ō' => "O",
        'ö' | 'œ' => "oe",
        'Ö' | 'Œ' => "Oe",
        'ř' => "r",
        'Ř' => "R",
        'ś' | 'ş' | 'š' | 'ș' => "s",
        'Ś' | 'Ş' | 'Š' | 'Ș' => "S",
        'ß' => "ss",
        'ţ' | 'ť' | 'ț' => "t",
        'Ţ' | 'Ť' | 'Ț' => "T",
        'ù' | 'ú' | 'û' | 'ū' | 'ů' => "u",
        'Ù' | 'Ú' | 'Û' | 'Ū' | 'Ů' => "U",
        'ü' => "ue",
        'Ü' => "Ue",
        'ý' | 'ÿ' => "y",
        'Ý' => "Y",
        'ź' | 'ż' | 'ž' => "z",
        'Ź' | 'Ż' | 'Ž' => "Z",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ios() -> Typing {
        Typing {
            help_as: Some("\u{16}?".into()),
            banners: vec!["motd".into(), "login".into()],
            ..Typing::default()
        }
    }

    fn nxos() -> Typing {
        Typing {
            separator: Some(';'),
            banners: vec!["motd".into()],
            ..Typing::default()
        }
    }

    fn routeros() -> Typing {
        Typing {
            help_as: Some(r"\3F".into()),
            byte_escapes: true,
            evaluates: Some('$'),
            ..Typing::default()
        }
    }

    fn utf8() -> Typing {
        Typing {
            characters: Characters::Utf8,
            help_key: None,
            ..Typing::default()
        }
    }

    fn refused(typing: &Typing, text: &str) -> Untypable {
        *typing
            .keys(text, true)
            .expect_err(&format!("`{}` was let through", visible(text)))
    }

    #[test]
    fn a_profile_that_says_nothing_is_read_as_the_strictest_console() {
        let typing = Typing::default();
        assert_eq!(typing.characters, Characters::Ascii);
        for (text, reason) in [
            ("description \u{e9}", Reason::Letter),
            ("description who?", Reason::Help),
            ("show ver\t", Reason::Tab),
            ("a\u{3}", Reason::Key),
            (&"x".repeat(254), Reason::Long),
        ] {
            assert_eq!(refused(&typing, text).reason, reason, "{text}");
        }
        let fits = "x".repeat(253);
        assert_eq!(typing.keys(&fits, false).unwrap(), fits);
    }

    #[test]
    fn every_control_character_is_refused_on_every_console() {
        for typing in [Typing::default(), ios(), routeros(), utf8()] {
            for number in (0..0x20).chain(0x7f..0xa0) {
                let ch = char::from_u32(number).unwrap();
                let problem = refused(&typing, &format!("description a{ch}b"));
                assert_eq!(problem.code, format!("U+{number:04X}"));
                assert_eq!(problem.letter, 14);
                assert!(
                    matches!(problem.reason, Reason::Key | Reason::Tab | Reason::Break),
                    "{problem:?}"
                );
                assert_eq!(key_press(&format!("x{ch}")).unwrap().letter, 2);
            }
        }
        assert_eq!(key_press("description مكتب?"), None);
    }

    #[test]
    fn a_letter_is_refused_with_the_key_it_would_be_and_the_way_out() {
        let yeh = refused(&ios(), "description \u{64a}");
        assert_eq!((yeh.letter, yeh.character.as_str()), (13, "\u{64a}"));
        assert_eq!(
            yeh.sentence("`SW1`"),
            "`\u{64a}` (letter 13) cannot be typed on `SW1`: it reads only plain Latin letters, digits and signs, and may take it for the Enter key. Write the description in Latin letters."
        );
        for (letter, key) in [
            ("\u{643}", "Ctrl+C"),
            ("\u{644}", "Ctrl+D"),
            ("\u{645}", "Ctrl+E"),
            ("\u{642}", "Ctrl+B"),
            ("\u{648}", "the Backspace key"),
            ("\u{195}", "Ctrl+U"),
            ("\u{28a}", "the Enter key"),
        ] {
            let sentence = refused(&ios(), letter).sentence("`SW1`");
            assert!(
                sentence.contains(&format!("may take it for {key}.")),
                "{sentence}"
            );
        }
        // No key in it, only other letters.
        assert!(
            refused(&ios(), "\u{6f}\u{f4}")
                .sentence("`SW1`")
                .contains("may make other letters of it. Write `o` instead.")
        );
    }

    #[test]
    fn where_a_console_reads_bytes_a_letter_is_offered_as_its_bytes() {
        let typing = routeros();
        let meem = refused(&typing, "/ip address set 0 comment=\"\u{645}\"");
        assert_eq!(meem.instead.as_deref(), Some(r"\D9\85"));
        assert!(
            meem.sentence("`R1`")
                .ends_with(r"Write `\D9\85` instead, which it reads as this letter."),
            "{meem}"
        );
        // It makes no key of such a letter: what it does is worse to find.
        assert!(
            meem.to_string()
                .contains("and would leave this one out without a word."),
            "{meem}"
        );
        // Without quotation marks a backslash is none of it.
        let bare = refused(&typing, "set comment=\u{645}");
        assert_eq!(bare.instead, None);
        assert!(
            bare.to_string()
                .contains(r"Put the value between double quotation marks and write `\D9\85` there"),
            "{bare}"
        );
        // The whole line at once. What a document puts in becomes ordinary,
        // and does not end the value.
        assert_eq!(
            typing
                .written("set comment=\"مكتب \u{201c}caf\u{e9}\u{201d} \u{663}\"")
                .as_deref(),
            Some(r#"set comment="\D9\85\D9\83\D8\AA\D8\A8 \"caf\C3\A9\" 3""#)
        );
        assert_eq!(
            ios()
                .written("description Ali\u{2019}s caf\u{e9}")
                .as_deref(),
            Some("description Ali's cafe")
        );
        // No answer rather than one that cannot be typed, or a wrong one.
        for line in [
            "description مكتب",
            "description caf\u{e9}\u{15}",
            &"\u{e9}".repeat(254),
        ] {
            assert_eq!(ios().written(line), None, "{line}");
        }
        assert_eq!(
            typing.written(&format!("\"{}\"", "\u{645}".repeat(50))),
            None
        );
    }

    #[test]
    fn what_a_document_puts_in_is_named_with_the_ordinary_sign_for_it() {
        for (text, name, way) in [
            (
                "a\u{a0}b",
                "A no-break space (letter 2)",
                "Write an ordinary blank instead.",
            ),
            (
                "a\u{2019}b",
                "A curly apostrophe (letter 2)",
                "Write `'` instead.",
            ),
            (
                "\u{201c}a",
                "A curly quotation mark (letter 1)",
                "Write `\"` instead.",
            ),
            (
                "a \u{2013} b",
                "A long dash (letter 3)",
                "Write `-` instead.",
            ),
            ("\u{663}", "`\u{663}` (letter 1)", "Write `3` instead."),
            ("\u{6f4}", "`\u{6f4}` (letter 1)", "Write `4` instead."),
        ] {
            let sentence = refused(&ios(), text).sentence("`SW1`");
            assert!(
                sentence.starts_with(name) && sentence.ends_with(way),
                "{sentence}"
            );
        }
    }

    #[test]
    fn a_console_that_takes_utf8_gets_letters_but_nothing_that_cannot_be_seen() {
        let text = "description مكتب علي – café?";
        assert_eq!(utf8().keys(text, false).unwrap(), text);
        for hidden in ["\u{200b}", "\u{202e}", "\u{2066}", "\u{feff}", "\u{ad}"] {
            let problem = refused(&utf8(), &format!("show {hidden}users"));
            assert_eq!(problem.reason, Reason::Hidden);
            assert!(problem.character.starts_with("U+"), "{problem:?}");
        }
        // It reads as a blank and is none.
        assert_eq!(
            refused(&utf8(), "show\u{a0}users").instead.as_deref(),
            Some(" ")
        );
        // Its room is counted in bytes.
        let long = "\u{645}".repeat(127);
        assert_eq!(refused(&utf8(), &long).length, Some((254, 253)));
    }

    #[test]
    fn a_help_key_is_typed_the_way_the_platform_takes_it_for_a_letter() {
        assert_eq!(
            ios()
                .keys("ip as-path access-list 1 permit _6?5?", false)
                .unwrap(),
            "ip as-path access-list 1 permit _6\u{16}?5\u{16}?"
        );
        // Ctrl+V takes no room in the line.
        assert!(ios().check(&"?".repeat(253), false).is_ok());

        // An escape belongs into a string, replaces the one that is there,
        // and is not one when its backslash is itself a letter.
        for (text, typed) in [
            (r#"comment="who?""#, r#"comment="who\3F""#),
            (r#"comment="who\?""#, r#"comment="who\3F""#),
            (r#"comment="a\\?""#, r#"comment="a\\\3F""#),
            (r#"comment="a\" b?""#, r#"comment="a\" b\3F""#),
        ] {
            assert_eq!(routeros().keys(text, false).unwrap(), typed);
        }
        for text in ["name=who?", r#"name="a" comment=b?"#] {
            let problem = refused(&routeros(), text);
            assert_eq!(problem.reason, Reason::Help);
            assert!(
                problem
                    .sentence("`R1`")
                    .ends_with("Put the value between double quotation marks."),
                "{problem}"
            );
        }
        // Its letters do take room.
        let long = format!("\"{}\"", "?".repeat(84));
        assert_eq!(refused(&routeros(), &long).length, Some((254, 253)));
    }

    #[test]
    fn a_line_break_is_taken_only_inside_a_banner_that_ends_where_the_line_ends() {
        let typing = ios();
        for banner in [
            "banner motd #Welcome#",
            "banner motd #\nAuthorised users only\nHelp? Call 100\n#",
            "banner motd ^C\nAuthorised users only\n^C",
            "banner login ^CKeep out^C",
        ] {
            assert!(typing.check(banner, true).is_ok(), "{banner}");
        }
        // The same outside configuration mode, and any other command.
        for text in [
            "banner motd #\ntext\n#",
            "description x\ndo reload",
            "description x\r\ndo reload",
        ] {
            assert!(typing.check(text, false).is_err(), "{text}");
        }
        let problem = refused(&typing, "description x\ndo reload");
        assert_eq!((problem.reason, problem.letter), (Reason::Break, 14));
        // Its text ends early and the rest of it would be commands, or never,
        // and the commands after it would be text.
        for (banner, what) in [
            ("banner motd #a\nb#\nreload\n#", "run the lines after it"),
            ("banner motd ^C\n ^_^ \nreload\n^C", "without its `C`"),
            ("banner motd #a#\nreload", "run the lines after it"),
            ("banner motd ^C\na^", "may or may not end it"),
            ("banner motd #a", "for a part of the text"),
            ("banner motd #a\nb", "for a part of the text"),
        ] {
            let problem = refused(&typing, banner);
            assert_eq!(problem.reason, Reason::Banner, "{banner}");
            assert!(problem.to_string().contains(what), "{problem}");
        }
        // A key in its text is a key, and says which line it stands in.
        let problem = refused(&typing, "banner motd #\nab\u{3}\n#");
        assert_eq!((problem.row, problem.letter), (Some(2), 3));
    }

    #[test]
    fn a_banner_the_console_may_read_another_way_is_not_typed() {
        // Each of these is a banner to somebody who reads it, and on the
        // console some line of it is a command.
        for text in [
            // The word after the line break is no kind of banner.
            "banner\ndo reload in 5 r",
            "banner\nmotd #hi#",
            // IOS takes a text without a kind: this one ends in line 2.
            "banner # b\n#\ndo reload\nb",
            // Not a kind this console has.
            "banner exec #\nreload\n#",
            // A kind cut short, and a text that goes on.
            "banner mot #\nhim\n#",
            "banner mot #him",
            "banner #him",
            "banner exec #hi there",
            // Nor the word itself: a console completes it.
            "bann motd #hi",
            "BAN mo #hi#",
            "b motd  #",
        ] {
            let problem = refused(&ios(), text);
            assert!(
                matches!(problem.reason, Reason::Banner | Reason::Break),
                "{text}: {problem:?}"
            );
        }
        let sentence = refused(&ios(), "banner exec #\nreload\n#").sentence("`SW1`");
        assert_eq!(
            sentence,
            "Nocturne cannot tell where the text of this banner ends on `SW1`: its device type does not name this kind. Write out which one it is (`banner motd`, `banner login`), or set it by hand in the terminal."
        );
        // A console that reads no text between signs runs all of them.
        for text in ["banner motd #\nreload\n#", "banner motd", "banner login"] {
            let problem = refused(&Typing::default(), text);
            assert_eq!(problem.reason, Reason::Banner, "{text}");
            assert!(problem.to_string().contains("by hand"), "{problem}");
        }
        // On one line, and ended whichever way it is read.
        for text in [
            "banner #Hi there#",
            "banner last-login",
            "no banner motd",
            "  3082024B 308201B4",
            "BA",
            "bandwidth 100000",
        ] {
            assert!(ios().check(text, true).is_ok(), "{text}");
        }
    }

    #[test]
    fn a_sign_that_starts_another_command_is_no_text() {
        let problem = refused(&nxos(), "description uplink ; no shutdown");
        assert_eq!((problem.reason, problem.letter), (Reason::Command, 20));
        assert_eq!(
            problem.sentence("`N9K`"),
            "`;` (letter 20) is not text on `N9K`: it ends the command there, and what follows would be run as the next one. Give one command per line, and leave it out of a text."
        );
        for text in [
            // Of a read each part is judged on its own.
            ("show clock ; show version", false),
            ("banner motd #\na ; b\nc ; d#", true),
        ] {
            assert!(nxos().check(text.0, text.1).is_ok(), "{text:?}");
        }

        // The line that begins a banner is a command line like any other.
        for text in ["banner motd #a ; b#", "banner motd #a ; b\nc#"] {
            let problem = refused(&nxos(), text);
            assert_eq!((problem.reason, problem.letter), (Reason::Command, 16));
        }

        // Quotation marks do not make a text of it on RouterOS.
        let line = r#"/interface set ether1 comment="$[/system reboot]""#;
        let problem = refused(&routeros(), line);
        assert_eq!((problem.reason, problem.letter), (Reason::Command, 32));
        assert!(
            problem
                .sentence("`R1`")
                .ends_with(r"Write `\$` if it is meant as text."),
            "{problem}"
        );
        for (line, written) in [
            (
                line,
                r#"/interface set ether1 comment="\$[/system reboot]""#,
            ),
            (
                r#"comment="\\$5 caf\C3\A9""#,
                r#"comment="\\\$5 caf\C3\A9""#,
            ),
            (
                r#"comment="$5 مكتب""#,
                r#"comment="\$5 \D9\85\D9\83\D8\AA\D8\A8""#,
            ),
        ] {
            assert_eq!(routeros().written(line).as_deref(), Some(written));
            assert!(routeros().check(written, true).is_ok(), "{written}");
        }
        // Outside them it is a command to whoever reads it, and is meant.
        assert!(
            routeros()
                .check("/ip address set [find interface=$port] disabled=yes", true)
                .is_ok()
        );
    }

    #[test]
    fn a_sign_that_brings_an_earlier_command_back_is_no_text() {
        let shell = Typing {
            help_key: None,
            recalls: Some('!'),
            ..Typing::default()
        };
        for (line, letter) in [
            ("grep !?reboot? /etc/hosts", 6),
            ("echo done!!", 10),
            ("echo \"stop!now\"", 11),
            ("echo 'a!'", 8),
        ] {
            // Whoever asks: a command that reads runs it just as well.
            for config in [false, true] {
                let problem = *shell.keys(line, config).expect_err(line);
                assert_eq!(
                    (problem.reason, problem.letter),
                    (Reason::Command, letter),
                    "{line}"
                );
                assert!(problem.to_string().contains("an earlier command"));
            }
        }
        for line in ["[ ! -f /etc/x ]", "test a != b", "echo done!"] {
            assert_eq!(shell.keys(line, false).unwrap(), line);
        }
    }

    #[test]
    fn a_tab_becomes_a_blank_and_an_indented_configuration_keeps_its_levels() {
        for (text, clean) in [
            ("no tab  here", "no tab  here"),
            ("\tdescription\ttill \t 4", " description till 4"),
            (
                "policy-map A\n\tclass B\n\t\tset dscp ef",
                "policy-map A\n class B\n  set dscp ef",
            ),
            (
                "description two  blanks\tone",
                "description two  blanks one",
            ),
        ] {
            assert_eq!(without_tabs(text), clean);
        }
    }

    #[test]
    fn a_key_is_shown_the_way_a_terminal_shows_it() {
        assert_eq!(
            visible("x\u{15}do\u{7f} a\u{a0}b\u{200b}\u{85}é"),
            "x^Udo^? a<U+00A0>b<U+200B><U+0085>é"
        );
    }

    #[test]
    fn a_profile_cannot_name_a_way_of_typing_that_is_a_key_press_itself() {
        assert!(ios().problems().is_empty());
        assert!(routeros().problems().is_empty());
        assert!(utf8().problems().is_empty());
        for (typing, at) in [
            (
                Typing {
                    help_as: Some("\u{15}?".into()),
                    ..Typing::default()
                },
                "help_as",
            ),
            (
                Typing {
                    help_as: Some("\u{16}!".into()),
                    ..Typing::default()
                },
                "help_as",
            ),
            (
                Typing {
                    help_as: Some("\u{16}?".into()),
                    help_key: None,
                    ..Typing::default()
                },
                "help_as",
            ),
            (
                Typing {
                    help_key: Some('a'),
                    ..Typing::default()
                },
                "help_key",
            ),
            (
                Typing {
                    separator: Some('a'),
                    ..Typing::default()
                },
                "separator",
            ),
            (
                Typing {
                    evaluates: Some('"'),
                    ..Typing::default()
                },
                "evaluates",
            ),
            (
                Typing {
                    recalls: Some(' '),
                    ..Typing::default()
                },
                "recalls",
            ),
            (
                Typing {
                    longest_line: 10,
                    ..Typing::default()
                },
                "longest_line",
            ),
            (
                Typing {
                    banners: vec!["banner motd".into()],
                    ..Typing::default()
                },
                "banners",
            ),
        ] {
            let problems = typing.problems();
            assert!(
                problems.len() == 1 && problems[0].starts_with(&format!("cli.typing.{at}")),
                "{problems:?}"
            );
        }
    }
}
