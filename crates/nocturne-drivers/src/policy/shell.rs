//! Reading a line the way a POSIX shell does (`shell: true`).
//!
//! The grammar is the shell's own and the same on every machine, so nothing of
//! it is in the profile. Which shell the account has is not known, though, so
//! a line is a read only when `sh`, bash, dash, busybox, zsh, csh and fish all
//! make the same words of it. Whatever one of them would put something else
//! in the place of (a variable, a file name, an earlier command) is refused;
//! nobody needs it to read something.

use std::collections::BTreeMap;

use regex::Regex;

use super::cli::QUOTED_BLANK;
use super::spec::LineSpec;
use super::{Classification, Part, Rules, change, compile, spaced_once};
use crate::typed::visible;

#[derive(Clone, Debug, Default)]
pub(super) struct Shell {
    /// Programs that may stand after a `|` only, because at the start of a
    /// line they would wait for the keyboard; each with what it may be given.
    filters: BTreeMap<String, Regex>,
}

/// One command of a line, as every shell reads it.
struct Simple<'a> {
    written: &'a str,
    /// Its words without their quotes, and the blanks between them as they
    /// were written. This is what the patterns of the profile see, so a
    /// quoted option is still that option.
    view: String,
    /// The same with `[n]ginx` as `nginx`, where such a word is in it: a shell
    /// that finds a file of that name puts it there, and the others leave the
    /// word as it is. So both have to be reads.
    found: Option<String>,
    /// It reads what the command before it prints.
    piped: bool,
}

impl Simple<'_> {
    /// Everything it can turn out to be.
    fn views(&self) -> impl Iterator<Item = &str> {
        let found = self.found.as_deref().map(str::trim);
        [Some(self.view.trim()), found].into_iter().flatten()
    }
}

impl Shell {
    pub(super) fn new(spec: &LineSpec) -> Result<Shell, Vec<String>> {
        let mut problems = Vec::new();
        for (key, said) in [
            ("plain", !spec.plain.is_empty()),
            ("separators", !spec.separators.is_empty()),
            ("quotes", !spec.quotes.is_empty()),
            ("escape", !spec.escape.is_empty()),
            ("path", !spec.path.is_empty()),
            ("inside", !spec.inside.is_empty()),
            ("short_filters", spec.short_filters),
        ] {
            if said {
                problems.push(format!(
                    "line.{key}: with `shell: true` a line is read by the shell's own rules, so \
                     only `filters` can be said here"
                ));
            }
        }
        let mut filters = BTreeMap::new();
        for (name, filter) in spec.filters.iter().flatten() {
            let at = format!("line.filters.{name}");
            if filter.to_end || filter.exact || filter.does.is_some() {
                problems.push(format!(
                    "{at}: after a `|` of a shell stands a program, so all that can be said is \
                     what it may be given"
                ));
                continue;
            }
            let Some(takes) = &filter.takes else {
                problems.push(format!(
                    "{at}: needs a pattern for what the program may be given (`''` for nothing)"
                ));
                continue;
            };
            match compile(&format!("^(?:{takes})$"), true) {
                Ok(takes) => {
                    filters.insert(name.clone(), takes);
                }
                Err(err) => problems.push(format!("{at}: {err}")),
            }
        }
        if problems.is_empty() {
            Ok(Shell { filters })
        } else {
            Err(problems)
        }
    }

    /// Whether every shell reads the line alike and every command of it is on
    /// a list; otherwise the first thing that stands against it.
    pub(super) fn read(&self, rules: &Rules, line: &str) -> Result<(), Classification> {
        let commands = simple_commands(line).map_err(change)?;
        for command in &commands {
            for view in command.views() {
                self.read_command(rules, command, view)?;
            }
        }
        for (at, command) in commands.iter().enumerate() {
            let behind = commands[at + 1..].iter().take_while(|next| next.piped);
            for into in behind.flat_map(Simple::views) {
                let mut views = command.views();
                if let Some(remark) =
                    views.find_map(|from| rules.remark_on_pipe(command.written, from, into))
                {
                    return Err(remark);
                }
            }
        }
        Ok(())
    }

    fn read_command(
        &self,
        rules: &Rules,
        command: &Simple,
        view: &str,
    ) -> Result<(), Classification> {
        if let Some(listed) = rules.listed(command.written, &forms(view)) {
            return Err(listed);
        }
        let reading = [view.to_string()];
        if let Some(remark) = rules.remark(command.written, &reading) {
            return Err(remark);
        }
        let Err(refused) = rules.read(command.written, &reading) else {
            return Ok(());
        };
        let (name, given) = view.split_once(' ').unwrap_or((view, ""));
        let Some(takes) = self.filters.get(name) else {
            return Err(refused);
        };
        let may_have = takes.is_match(given.trim());
        let written = visible(command.written);
        match (command.piped, may_have) {
            (true, true) => Ok(()),
            (true, false) => Err(change(format!(
                "`{written}` gives `{name}` something it may not have in a read"
            ))),
            (false, true) => Err(change(format!(
                "`{written}`: `{name}` stands after a `|` in a read; at the start of a line it \
                 waits for the keyboard"
            ))),
            (false, false) => {
                // What it has too much is a file, as a rule, and then the
                // reason is that file and nothing about the program.
                let file = given.split(' ').find(|word| {
                    word.contains('/')
                        && !word.starts_with('-')
                        && rules.read(word, &[format!("cat {word}")]).is_err()
                });
                Err(change(match file {
                    Some(file) => format!(
                        "`{written}`: `{}` is not on this platform's list of files that are known \
                         to hold no keys or passwords",
                        visible(file)
                    ),
                    None => format!(
                        "`{written}`: what `{name}` is given here is not on this platform's list; \
                         a read names a file that is known to hold no keys or passwords"
                    ),
                }))
            }
        }
    }

    /// Every piece of the line that could be run by itself, wherever it
    /// stands. Only the class of a line that is no read depends on it, so it
    /// is generous where the shells differ.
    pub(super) fn parts(&self, line: &str) -> Vec<Part> {
        let mut parts = self.parts_read(line, false);
        // `$'…'` is one quotation with escapes in it to bash and zsh, and a `$`
        // before a plain one to dash: a `\'` in it ends it there and not here.
        if line.contains("$'") {
            parts.extend(self.parts_read(line, true));
        }
        parts
    }

    fn parts_read(&self, line: &str, escapes: bool) -> Vec<Part> {
        enum Within {
            Double,
            /// A substitution, up to this character.
            Code(char),
        }
        let chars: Vec<(usize, char)> = line.char_indices().collect();
        let mut parts = Vec::new();
        let mut within: Vec<Within> = Vec::new();
        let mut piece = Piece::default();
        let mut index = 0;
        while let Some(&(at, ch)) = chars.get(index) {
            let next = chars.get(index + 1).map(|(_, ch)| *ch);
            index += 1;
            let double = matches!(within.last(), Some(Within::Double));
            match ch {
                '\\' if next.is_some() => {
                    piece.push(at, ch, None);
                    let (at, ch) = chars[index];
                    piece.push(at, ch, Some(ch));
                    index += 1;
                }
                '"' if double => {
                    within.pop();
                    piece.push(at, ch, None);
                }
                '`' => {
                    piece.end(line, &mut parts);
                    if matches!(within.last(), Some(Within::Code('`'))) {
                        within.pop();
                    } else {
                        within.push(Within::Code('`'));
                    }
                }
                '$' if next == Some('(') => {
                    piece.end(line, &mut parts);
                    within.push(Within::Code(')'));
                    index += 1;
                }
                _ if double => piece.push(at, ch, Some(ch)),
                ')' if matches!(within.last(), Some(Within::Code(')'))) => {
                    piece.end(line, &mut parts);
                    within.pop();
                }
                '"' => {
                    within.push(Within::Double);
                    piece.push(at, ch, None);
                }
                '\'' => {
                    let escapes = escapes && at > 0 && line.as_bytes()[at - 1] == b'$';
                    piece.push(at, ch, None);
                    while let Some(&(at, ch)) = chars.get(index) {
                        index += 1;
                        if escapes && ch == '\\' && index < chars.len() {
                            let (at, ch) = chars[index];
                            piece.push(at, ch, Some(ch));
                            index += 1;
                            continue;
                        }
                        if ch == '\'' {
                            piece.push(at, ch, None);
                            break;
                        }
                        piece.push(at, ch, Some(ch));
                    }
                }
                ';' | '&' | '|' | '(' | ')' | '{' | '}' => piece.end(line, &mut parts),
                '<' | '>' => piece.redirect(at, ch),
                ' ' | '\t' => piece.blank(at, ch),
                _ => piece.push(at, ch, Some(ch)),
            }
        }
        piece.end(line, &mut parts);
        parts
    }
}

/// A piece of a line while it is being collected.
#[derive(Default)]
struct Piece {
    /// Where it stands in the line, in bytes.
    span: Option<(usize, usize)>,
    /// The words so far, one blank between them.
    words: String,
    in_word: bool,
    /// The word being read names the file of a redirection.
    skipping: bool,
}

impl Piece {
    fn cover(&mut self, at: usize, ch: char) {
        let end = at + ch.len_utf8();
        self.span = Some((self.span.map_or(at, |(start, _)| start), end));
    }

    fn push(&mut self, at: usize, ch: char, text: Option<char>) {
        self.cover(at, ch);
        if self.skipping {
            self.in_word = true;
            return;
        }
        if !self.in_word && !self.words.is_empty() {
            self.words.push(' ');
        }
        self.in_word = true;
        self.words.extend(text.map(quoted));
    }

    fn blank(&mut self, at: usize, ch: char) {
        self.cover(at, ch);
        if self.in_word {
            self.skipping = false;
        }
        self.in_word = false;
    }

    /// `2>/dev/null reboot` runs `reboot`: a redirection and its file are not
    /// among the words of the command.
    fn redirect(&mut self, at: usize, ch: char) {
        self.cover(at, ch);
        if self.in_word && !self.skipping {
            let before = self.words.trim_end_matches(|ch: char| ch.is_ascii_digit());
            if before.is_empty() || before.ends_with(' ') {
                self.words.truncate(before.trim_end().len());
            }
        }
        self.in_word = false;
        self.skipping = true;
    }

    fn end(&mut self, line: &str, parts: &mut Vec<Part>) {
        let piece = std::mem::take(self);
        let Some((start, end)) = piece.span else {
            return;
        };
        let written = line[start..end].trim();
        if !written.is_empty() {
            parts.push(Part {
                written: written.to_string(),
                forms: forms(&piece.words),
            });
        }
    }
}

/// The ways to write the same command: with one blank where there are
/// several, and without what may stand before the program or its folder.
fn forms(view: &str) -> Vec<String> {
    /// Words a command can begin with that are not the program it runs.
    const LEADING: &[&str] = &[
        "!", "if", "then", "elif", "else", "while", "until", "do", "time",
    ];
    let spaced = spaced_once(view);
    let mut program = spaced.as_str();
    while let Some((word, rest)) = program.split_once(' ') {
        let assigns = word.split_once('=').is_some_and(|(name, _)| {
            !name.is_empty()
                && name
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        });
        if !assigns && !LEADING.contains(&word) {
            break;
        }
        program = rest;
    }
    let (word, rest) = program.split_once(' ').unwrap_or((program, ""));
    let name = word.rsplit('/').next().unwrap_or(word);
    let named = format!("{name} {rest}").trim_end().to_string();
    let mut forms = vec![view.to_string(), spaced, named];
    forms.dedup();
    forms
}

/// A blank of any kind that a quotation or a `\` made a part of a word is none
/// between two words, whatever the patterns take for one.
fn quoted(ch: char) -> char {
    if ch.is_whitespace() { QUOTED_BLANK } else { ch }
}

/// The commands of a line that every shell takes apart in the same way, or
/// what one of them would do with it.
fn simple_commands(line: &str) -> Result<Vec<Simple<'_>>, String> {
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    let refuse = |what: &str| Err(format!("`{}`: {what}", visible(line)));
    let mut commands: Vec<Simple> = Vec::new();
    let mut start = 0;
    let mut view = String::new();
    let mut in_word = false;
    let mut piped = false;
    // An unquoted `[n]` stands in the command.
    let mut lettered = false;
    let mut index = 0;
    while let Some(&(at, ch)) = chars.get(index) {
        let next = chars.get(index + 1).map(|(_, ch)| *ch);
        index += 1;
        // What ends this command, and how long it is.
        let mut operator = None;
        match ch {
            ' ' => {
                empty_word(&mut view, in_word);
                view.push(' ');
                in_word = false;
                continue;
            }
            '\'' | '"' => {
                index = quotation(&chars, index, ch, &mut view)
                    .map_err(|what| format!("`{}`: {what}", visible(line)))?;
            }
            '\\' => match next {
                None => {
                    return refuse("a `\\` at the end makes the next command a part of this one");
                }
                Some(next) if next.is_ascii_alphanumeric() || next == '!' => {
                    return refuse(
                        "what a `\\` before a letter, a digit or a `!` means depends on the \
                         shell; put the text between two `'`",
                    );
                }
                // To a shell that completes words it is that key all the same,
                // and to one that does not it is a letter of the word.
                Some('\t') => {
                    return refuse(
                        "a tab completes the word before it, to whatever the shell finds; write a \
                         blank",
                    );
                }
                Some(next) => {
                    view.push(quoted(next));
                    index += 1;
                }
            },
            '^' if !in_word => {
                return refuse(
                    "a `^` at the start of a word sends errors to a file on fish before version \
                     3.3; put it between two `'`",
                );
            }
            // `ps -ef | grep [n]ginx`, which finds all but itself: one letter at
            // the start of a word stands for that letter, whatever files there
            // are. Not in the name of the program, and not where the rest of
            // the word could hold more than a name.
            '[' if !in_word
                && !view.trim().is_empty()
                && next.is_some_and(|ch| ch.is_ascii_alphanumeric())
                && chars.get(index + 1).is_some_and(|(_, ch)| *ch == ']')
                && chars
                    .get(index + 2)
                    .is_some_and(|(_, ch)| ch.is_ascii_alphanumeric()) =>
            {
                view.extend(['[', chars[index].1, ']']);
                lettered = true;
                in_word = true;
                index += 2;
                continue;
            }
            ';' if next == Some(';') => return refuse("`;;` is only for scripts"),
            ';' => operator = Some((1, false)),
            '|' if next == Some('|') => operator = Some((2, false)),
            '|' if next == Some('&') => {
                return refuse("`|&` runs the command before it in the background on some shells");
            }
            '|' => operator = Some((1, true)),
            '&' if next == Some('&') => operator = Some((2, false)),
            '&' => {
                return refuse(
                    "a single `&` leaves the command running after the line is done; use `;` or \
                     `&&` between two commands",
                );
            }
            '$' if !matches!(next, None | Some(' ' | '|')) => {
                return refuse(
                    "`$` puts a variable or the output of another command into the line; put the \
                     text between two `'` if the character is a part of it",
                );
            }
            '`' => {
                return refuse(
                    "what stands between two backquotes is run as a command; put the text between \
                     two `'` if the character is a part of it",
                );
            }
            '<' | '>' => {
                return refuse(
                    "`<` and `>` read or write a file; put the text between two `'` if the \
                     character is a part of it",
                );
            }
            '*' | '?' | '[' | ']' => {
                return refuse(
                    "`*`, `?` and `[ ]` stand for the names of files, whatever those are; name \
                     the files, or put the text between two `'` if it is text to search for",
                );
            }
            '(' | ')' | '{' | '}' => {
                return refuse(
                    "`( )` and `{ }` hold commands or make several words of one; put the text \
                     between two `'` if the character is a part of it",
                );
            }
            '!' => {
                return refuse(
                    "`!` recalls an earlier command on some shells, in quotes too; to search for \
                     it, write `.` in its place",
                );
            }
            '#' if !in_word => {
                return refuse(
                    "a `#` at the start of a word hides the rest of the line; put it between two \
                     `'` if it is a part of the text",
                );
            }
            '~' if !in_word || view.ends_with(['=', ':']) => {
                return refuse(
                    "`~` stands for the folder of a user; write the folder, or put the text \
                     between two `'`",
                );
            }
            '\t' => {
                return refuse(
                    "a tab completes the word before it, to whatever the shell finds; write a blank",
                );
            }
            _ => view.push(ch),
        }
        let Some((length, pipes)) = operator else {
            in_word = true;
            continue;
        };
        empty_word(&mut view, in_word);
        if view.trim().is_empty() {
            return refuse(&format!(
                "nothing stands before `{}`",
                &line[at..at + length]
            ));
        }
        commands.push(Simple {
            written: line[start..at].trim(),
            found: std::mem::take(&mut lettered).then(|| without_brackets(&view)),
            view: std::mem::take(&mut view),
            piped,
        });
        piped = pipes;
        in_word = false;
        index += length - 1;
        start = at + length;
        // A `;` may end the line; after the others something has to follow.
        if line[start..].trim().is_empty() && ch != ';' {
            return refuse(&format!(
                "a `{}` at the end makes the next command a part of this one",
                &line[at..start]
            ));
        }
    }
    empty_word(&mut view, in_word);
    if !view.trim().is_empty() {
        commands.push(Simple {
            written: line[start..].trim(),
            found: lettered.then(|| without_brackets(&view)),
            view,
            piped,
        });
    }
    Ok(commands)
}

/// The command with every `[n]` as `n`.
fn without_brackets(view: &str) -> String {
    let chars: Vec<char> = view.chars().collect();
    let mut found = String::with_capacity(view.len());
    let mut index = 0;
    while let Some(ch) = chars.get(index) {
        match chars[index..] {
            ['[', letter, ']', ..] => {
                found.push(letter);
                index += 3;
            }
            _ => {
                found.push(*ch);
                index += 1;
            }
        }
    }
    found
}

/// Marks the word that just ended when nothing is in it: `''` is a word all
/// the same. In front of something it is nothing (`''-K` is `-K`).
fn empty_word(view: &mut String, in_word: bool) {
    if in_word && (view.is_empty() || view.ends_with(' ')) {
        view.push(QUOTED_BLANK);
    }
}

/// Reads a quotation up to its end, adds the text in it to the view and says
/// where the line goes on.
fn quotation(
    chars: &[(usize, char)],
    mut index: usize,
    quote: char,
    view: &mut String,
) -> Result<usize, &'static str> {
    let mut before = quote;
    while let Some(&(_, ch)) = chars.get(index) {
        let next = chars.get(index + 1).map(|(_, ch)| *ch);
        index += 1;
        match (quote, ch) {
            // fish takes it for a quote that is a part of the text.
            ('\'', '\'') if before == '\\' => {
                return Err(
                    "whether a `\\` before the closing quote is a part of the text depends on the \
                     shell; put the text between two `\"` if there is no `$` in it",
                );
            }
            (_, _) if ch == quote => return Ok(index),
            (_, '\t') => {
                return Err(
                    "a tab completes the word before it, to whatever the shell finds; write a blank",
                );
            }
            (_, '!') => {
                return Err(
                    "`!` recalls an earlier command on some shells, in quotes too; to search for \
                     it, write `.` in its place",
                );
            }
            ('"', '`') => {
                return Err(
                    "what stands between two backquotes is run as a command, in these quotes too; \
                     put the text between two `'`",
                );
            }
            ('"', '$') if !matches!(next, Some('"' | ' ' | '|' | ')')) => {
                return Err(
                    "`$` puts a variable or the output of another command into the line, in these \
                     quotes too; put the text between two `'`",
                );
            }
            ('"', '\\') => match next {
                Some('"' | '$' | '`' | '!') => {
                    return Err(
                        "what a `\\` does between two `\"` depends on the shell; put the text \
                         between two `'`",
                    );
                }
                Some('\\') => {
                    view.push('\\');
                    index += 1;
                }
                _ => view.push('\\'),
            },
            _ => view.push(quoted(ch)),
        }
        before = ch;
    }
    Err(
        "a quotation in it is never closed, so the shell would take the next command for a part of \
         this one",
    )
}
