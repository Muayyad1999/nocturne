//! Where the secrets of a text stand.
//!
//! Every rule reads the text as it came and says which part of it is a
//! secret; the parts are then made one list, in order, without overlaps.
//! Nothing is replaced here.

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use super::TOKEN;
use super::printed;
use super::rules::{BUILTIN, Sure, WORTH_A_LOOK, is_a_variable, is_one};
use super::shown;

/// The secrets in `text`: ranges in order that do not touch each other.
pub(super) fn find(text: &str, extra: &[&Regex]) -> Vec<Range<usize>> {
    let mut found: Vec<Range<usize>> = Vec::new();
    for rule in extra {
        by_rule(rule, Sure::Word, text, &mut |span| found.push(span));
    }
    let candidates = Candidates::of(text);
    if !candidates.text.is_empty() {
        for rule in BUILTIN.iter() {
            by_rule(&rule.regex, rule.sure, &candidates.text, &mut |span| {
                found.push(candidates.original(span));
            });
        }
    }
    blocks::find(text, &mut found);
    printed::find(text, &mut found);
    shown::find(text, &mut found);
    half_hidden(text, &mut found);
    settle(text, found)
}

pub(super) fn is_worth_a_look(text: &str) -> bool {
    WORTH_A_LOOK.is_match(text) || printed::may_be_in(text) || shown::may_be_in(text)
}

/// One list out of everything that was found: in order, what overlaps made
/// one, and nothing that touches a placeholder which is there already.
fn settle(text: &str, mut found: Vec<Range<usize>>) -> Vec<Range<usize>> {
    if found.is_empty() {
        return found;
    }
    if text.contains("<secret:") {
        let tokens: Vec<Range<usize>> = TOKEN.find_iter(text).map(|token| token.range()).collect();
        found.retain(|span| {
            let next = tokens.partition_point(|token| token.end <= span.start);
            tokens.get(next).is_none_or(|token| token.start >= span.end)
        });
    }
    found.sort_by_key(|span| (span.start, span.end));
    let mut out: Vec<Range<usize>> = Vec::with_capacity(found.len());
    for span in found {
        match out.last_mut() {
            Some(last) if span.start < last.end => last.end = last.end.max(span.end),
            _ => out.push(span),
        }
    }
    out
}

/// A rule that asks for `.` to match a line end as well.
static OVER_LINES: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\(\?[a-zA-Z]*s").expect("the flag compiles"));

/// What `rule` finds in `text`, line by line.
fn by_rule(rule: &Regex, sure: Sure, text: &str, found: &mut dyn FnMut(Range<usize>)) {
    let secret = rule
        .capture_names()
        .position(|name| name == Some("secret"))
        .unwrap_or(0);
    let over_lines = OVER_LINES.is_match(rule.as_str());
    let mut slots = rule.capture_locations();
    let mut at = 0;
    while at <= text.len() {
        let Some(whole) = rule.captures_read_at(&mut slots, text, at) else {
            return;
        };
        let (start, end) = slots.get(secret).unwrap_or((whole.start(), whole.end()));
        // `\s*$` reads on over the empty lines behind a value, so the search
        // goes on behind the value and not behind the match.
        let next = if end > at { end } else { whole.end().max(at) };
        at = if next > at {
            next
        } else {
            next_char(text, next)
        };

        // A rule is written for a line. One that ran over its end
        // (`password\s+(\S+)`, and `password` the last word of a line) took
        // the first word of the next line for a value.
        if let Some(broken) = text[whole.start()..start].rfind('\n') {
            let broken = whole.start() + broken;
            if !text[whole.start()..broken].trim().is_empty() {
                at = broken + 1;
                continue;
            }
        }
        // `"([^"]*)"` from the quote that closes one value to the one that
        // opens another is no value. A rule that says it reads over the ends
        // of lines (`(?s)`, for a banner) means it.
        if !over_lines && text[start..end].contains('\n') {
            at = next_line(text, start);
            continue;
        }
        // And what it takes is a text, which none of the questions about a
        // value (a word? a number? somebody's own words?) is written for.
        if over_lines && start < end {
            found(start..end);
            continue;
        }
        let (mut span, quoted) = inside_quotes(text, start..end);
        // The full stop is the sentence's.
        if sure == Sure::Given && !quoted {
            let value = &text[span.clone()];
            span.end = span.start + value.trim_end_matches(['.', '،', '؛']).len();
        }
        span.end -= broken_off(text, &span);
        if span.is_empty() {
            continue;
        }
        let value = &text[span.clone()];
        if already_masked(value) {
            continue;
        }
        let (before, after) = around(text, span.start, end);
        if is_one(sure, before, value, quoted, after) {
            found(span);
        }
    }
}

/// The line a value stands in, up to it and behind it. Of a line without an
/// end (JSON on one line, a script) as much as tells what the value is, or
/// reading it once for every value would take all day.
fn around(text: &str, start: usize, end: usize) -> (&str, &str) {
    const NEAR: usize = 2_000;
    let floor = (start.saturating_sub(NEAR)..=start)
        .find(|at| text.is_char_boundary(*at))
        .unwrap_or(start);
    let before = &text[floor..start];
    let before = &before[before.rfind('\n').map_or(0, |found| found + 1)..];
    let ceiling = (end..=(end + NEAR).min(text.len()))
        .rev()
        .find(|at| text.is_char_boundary(*at))
        .unwrap_or(end);
    let after = &text[end..ceiling];
    (before, &after[..after.find('\n').unwrap_or(after.len())])
}

fn next_char(text: &str, at: usize) -> usize {
    text[at..]
        .chars()
        .next()
        .map_or(text.len() + 1, |ch| at + ch.len_utf8())
}

fn next_line(text: &str, at: usize) -> usize {
    text[at..]
        .find('\n')
        .map_or(text.len() + 1, |found| at + found + 1)
}

/// The value without the quotes round it, and without what closes the text
/// it is quoted in.
fn inside_quotes(text: &str, span: Range<usize>) -> (Range<usize>, bool) {
    let Range { mut start, mut end } = span;
    // A rule that names the quotes itself has taken them off.
    if text[..start].ends_with('"') && text[end..].starts_with('"') {
        return (start..end, true);
    }
    for quote in ["\\\\\\\"", "\\\"", "\"", "'"] {
        let Some(rest) = text[start..end].strip_prefix(quote) else {
            continue;
        };
        start += quote.len();
        // Up to the quote that closes it; to the end where a window cut it.
        end = start + closing(rest, quote).unwrap_or(rest.len());
        return (start..end, true);
    }
    // In a script that is itself a quoted value the line may end here, and the
    // next command begin: `password=x\r\n/tool fetch`. Whoever approves the
    // command has to see that one.
    let (before, after) = around(text, start, end);
    if before.contains('"') || after.contains('"') {
        end = start + end_of_script_line(&text[start..end]);
    }
    // `…?token=x&chat_id=1`: the next word of the address is not the token's.
    if let Some(name) = before.strip_suffix('=')
        && name
            .trim_end_matches(|ch: char| ch.is_ascii_alphanumeric() || "_-.".contains(ch))
            .ends_with(['?', '&'])
    {
        let value = &text[start..end];
        end = start + value.find('&').unwrap_or(value.len());
    }
    // `\"Authorization: Bearer x\"`: the quote's backslash is the quote's.
    if text[end..].starts_with('"') {
        let value = &text[start..end];
        end -= (value.len() - value.trim_end_matches('\\').len()) % 2;
    }
    // `… added by admin (/snmp community add name=x)`: the log's bracket.
    let value = &text[start..end];
    if value.ends_with(')')
        && !value.contains('(')
        && before.matches('(').count() > before.matches(')').count()
    {
        end -= 1;
    }
    // `logged command:enable secret 5 $1$…"`, `secret $9$…;`: the last
    // characters belong to what is round the value, unless the value has the
    // same one in its middle.
    loop {
        let value = &text[start..end];
        let shorter = value
            .strip_suffix("\\\"")
            .or_else(|| value.strip_suffix(['"', '\'', ';', ',', '`']))
            .or_else(|| {
                value
                    .strip_suffix([')', ']', '}', '.'])
                    .filter(|inner| inner.ends_with(['"', '\'', ')', ']', '}', '`']))
                    .filter(|inner| {
                        inner
                            .trim_end_matches([')', ']', '}'])
                            .ends_with(['"', '\'', '`'])
                    })
            });
        match shorter {
            Some(shorter) if !shorter.is_empty() => end = start + shorter.len(),
            _ => return (start..end, false),
        }
    }
}

fn end_of_script_line(value: &str) -> usize {
    let bytes = value.as_bytes();
    let mut at = 0;
    while let Some(slash) = value[at..].find('\\') {
        at += slash;
        match bytes.get(at + 1) {
            Some(b'r') if value[at + 2..].starts_with("\\n") => return at,
            Some(b'n') if matches!(bytes.get(at + 2), None | Some(b'/' | b':' | b'\\')) => {
                return at;
            }
            Some(next) if next.is_ascii() => at += 2,
            _ => return value.len(),
        }
    }
    value.len()
}

/// Where the quote that closes a value stands. `quote` has one backslash
/// before it in a script that is itself a quoted value, and three in a script
/// of that script; a backslash of the value is written with twice as many as
/// there are in one more level, and a quote of the value with one more than
/// that.
fn closing(rest: &str, quote: &str) -> Option<usize> {
    if quote == "'" {
        return rest.find('\'');
    }
    let level = quote.len() - 1;
    let mut slashes = 0;
    for (at, byte) in rest.bytes().enumerate() {
        match byte {
            b'\\' => slashes += 1,
            b'"' if slashes % (2 * (level + 1)) == level => return Some(at - level),
            _ => slashes = 0,
        }
    }
    None
}

/// Values the device, or an earlier pass, has hidden already.
pub(super) fn already_masked(value: &str) -> bool {
    value.contains("<secret:")
        || value.chars().all(|c| matches!(c, '*' | 'x' | 'X' | '.'))
        || matches!(value, "<removed>" | "<hidden>" | "<redacted>")
}

/// The `\` that says the line goes on is not the value's, and whoever reads
/// the next line has to see it: `password=\` read by itself has no value yet.
pub(super) fn broken_off(text: &str, value: &Range<usize>) -> usize {
    let ends = matches!(text[value.end..].bytes().next(), None | Some(b'\r' | b'\n'));
    let value = text[value.clone()].trim_end_matches('\r');
    let slashes = value.len() - value.trim_end_matches('\\').len();
    usize::from(ends && slashes % 2 == 1)
}

/// What is left of a value of which an earlier pass saw only the first line.
///
/// Who reads a text line by line and then as a whole (a change does, when a
/// quote is left open on a line) has a placeholder for the beginning of a
/// broken value, and the rest of it on the next line, beside no word at all.
fn half_hidden(text: &str, found: &mut Vec<Range<usize>>) {
    if !text.contains("<secret:") || !text.contains('\\') {
        return;
    }
    for lines in broken_lines(text) {
        let mut joined = Candidates::default();
        joined.push_joined(text, lines.clone());
        for token in TOKEN.find_iter(&joined.text) {
            let behind = joined.original(token.range()).end;
            let breaks = text[behind..lines.end]
                .strip_prefix('\\')
                .is_some_and(|rest| rest.starts_with(['\r', '\n']));
            if !breaks {
                continue;
            }
            // Up to the next placeholder, should there be one.
            let rest = &joined.text[token.end()..];
            let rest = &rest[..rest.find("<secret:").unwrap_or(rest.len())];
            let before = &joined.text[..token.start()];
            let length = ["\\\\\\\"", "\\\"", "\""]
                .iter()
                .find(|quote| before.ends_with(**quote))
                .map_or_else(|| rest.find([' ', '\t']), |quote| closing(rest, quote))
                .unwrap_or(rest.len());
            if length > 0 {
                found.push(joined.original(token.end()..token.end() + length));
            }
        }
    }
}

/// The lines of a text a rule can find anything in, and where they stood.
///
/// A line that ends in `\` goes on with the next, and RouterOS breaks a long
/// one wherever its width ran out, between `password=` and the password as
/// gladly as anywhere. So such lines are looked at twice: each as it stands,
/// and all of them joined.
#[derive(Default)]
struct Candidates {
    text: String,
    /// `(where a piece begins in here, where it began in the text)`.
    pieces: Vec<(usize, usize)>,
}

impl Candidates {
    fn of(text: &str) -> Candidates {
        let mut out = Candidates::default();
        let broken = broken_lines(text);
        for lines in &broken {
            out.push_broken(text, lines.clone());
        }
        let mut at = 0;
        while let Some(word) = WORTH_A_LOOK.find_at(text, at) {
            let next = broken.partition_point(|lines| lines.end <= word.start());
            let end = match broken.get(next) {
                Some(lines) if lines.start <= word.start() => lines.end,
                _ => {
                    let end = line_end(text, word.start());
                    out.push(text, line_start(text, word.start())..end);
                    out.text.push('\n');
                    end
                }
            };
            at = end;
        }
        out
    }

    fn push(&mut self, text: &str, piece: Range<usize>) {
        self.pieces.push((self.text.len(), piece.start));
        self.text.push_str(&text[piece]);
    }

    /// Each of the lines, and then all of them joined, if the whole has
    /// anything to look at: the break may be inside the very word that says
    /// so (`p\`, `assword=…`).
    fn push_broken(&mut self, text: &str, lines: Range<usize>) {
        let (length, pieces) = (self.text.len(), self.pieces.len());
        let mut at = lines.start;
        while at < lines.end {
            let end = line_end(text, at).min(lines.end);
            self.push(text, at..end);
            self.text.push('\n');
            at = end + 1;
        }
        let whole = self.text.len();
        self.push_joined(text, lines);
        if WORTH_A_LOOK.is_match(&self.text[whole..]) {
            self.text.push('\n');
        } else {
            self.text.truncate(length);
            self.pieces.truncate(pieces);
        }
    }

    fn push_joined(&mut self, text: &str, lines: Range<usize>) {
        let mut at = lines.start;
        while at < lines.end {
            let end = line_end(text, at).min(lines.end);
            // For the whole: without the `\` and without the indentation.
            // RouterOS indents by four, so a fifth space was there before.
            let line = &text[at..end];
            let from = match line.len() - line.trim_start_matches([' ', '\t']).len() {
                _ if at == lines.start => 0,
                5 => 4,
                indentation => indentation,
            };
            let to = if end < lines.end {
                line.trim_end_matches('\r').len().saturating_sub(1)
            } else {
                line.len()
            };
            self.push(text, at + from..at + to.max(from));
            at = end + 1;
        }
    }

    /// Where a span of these lines stands in the text they are from.
    fn original(&self, span: Range<usize>) -> Range<usize> {
        let place = |at: usize| {
            let piece = self.pieces.partition_point(|(here, _)| *here <= at) - 1;
            let (here, there) = self.pieces[piece];
            there + (at - here)
        };
        place(span.start)..place(span.end - 1) + 1
    }
}

pub(super) fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |found| found + 1)
}

pub(super) fn line_end(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |found| at + found)
}

/// Lines that are one: every run of lines of which each but the last ends
/// in `\`.
fn broken_lines(text: &str) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    for (slash, _) in text.match_indices('\\') {
        let rest = &text[slash + 1..];
        let ends = rest.starts_with('\n') || rest.starts_with("\r\n");
        if !ends || out.last().is_some_and(|lines| slash < lines.end) {
            continue;
        }
        let mut end = line_end(text, slash);
        if !goes_on(text, end) {
            continue;
        }
        while end < text.len() && goes_on(text, end) {
            end = line_end(text, end + 1);
        }
        out.push(line_start(text, slash)..end);
    }
    out
}

/// Does the line that ends at `end` go on with the next?
fn goes_on(text: &str, end: usize) -> bool {
    let line = text[..end].strip_suffix('\r').unwrap_or(&text[..end]);
    let slashes = line.len() - line.trim_end_matches('\\').len();
    slashes % 2 == 1
}

pub(super) use blocks::{begins_key, ends_key};

/// Secrets only the lines round them tell for what they are.
mod blocks {
    use std::ops::Range;
    use std::sync::LazyLock;

    use regex::Regex;

    fn regex(pattern: &str) -> Regex {
        Regex::new(pattern).expect("a built-in rule compiles")
    }

    /// A private key from its first line to its last. Where the end is
    /// missing (the text is a window of a longer one) the key goes on for as
    /// long as its lines do.
    static KEY_BEGINS: LazyLock<Regex> = LazyLock::new(|| {
        regex(
            r"-----BEGIN (?:[A-Za-z0-9 ]*PRIVATE KEY(?: BLOCK)?|OpenVPN (?:tls-crypt-v2 [a-z]+ key|Static key V1))-----",
        )
    });
    static KEY_ENDS: LazyLock<Regex> = LazyLock::new(|| {
        regex(
            r"-----END (?:[A-Za-z0-9 ]*PRIVATE KEY(?: BLOCK)?|OpenVPN (?:tls-crypt-v2 [a-z]+ key|Static key V1))-----",
        )
    });
    static KEY_LINE: LazyLock<Regex> = LazyLock::new(|| {
        regex(r"^[ \t]*(?:[A-Za-z0-9+/=]{16,}|[A-Za-z0-9+/]+={1,2}|[A-Za-z0-9-]+: .*)?[ \t\r]*$")
    });

    /// What was left over for the last line of a key, and is no word of any kind
    /// unless a line of a key stands above it or the end of one below.
    static LAST_LINE: LazyLock<Regex> =
        LazyLock::new(|| regex(r"^[ \t]*[A-Za-z0-9+/]{1,15}[ \t\r]*$"));

    /// Was the line before one a key's writer filled, so that a short one can
    /// be what was left over?
    fn is_a_full_line(text: &str) -> bool {
        let line = text.rsplit('\n').next().unwrap_or(text).trim();
        line.len() >= 48 && KEY_LINE.is_match(line)
    }

    /// PuTTY's key file: so many lines, then the code that seals them.
    static PUTTY: LazyLock<Regex> =
        LazyLock::new(|| regex(r"(?m)^[ \t]*Private-Lines: (\d+)[ \t]*\r?\n"));
    static PUTTY_SEAL: LazyLock<Regex> =
        LazyLock::new(|| regex(r"(?m)^[ \t]*Private-(?:MAC|Hash): (?P<secret>\S+)"));

    static NAME: LazyLock<Regex> = LazyLock::new(|| {
        regex(
            r#"(?i)(?:^[ \t]*set[ \t]+name[ \t]+|[ \t]name=)(?P<secret>"(?:[^"\\\r\n]|\\.)*"?|[^\s"]\S*)"#,
        )
    });
    static DHCP_OPTION: LazyLock<Regex> =
        LazyLock::new(|| regex(r"^(?:ip|ipv6)[ /]dhcp-(?:server|client)[ /]option$"));
    static OPTION_VALUE: LazyLock<Regex> =
        LazyLock::new(|| regex(r#"[ \t]value=(?P<secret>"(?:[^"\\\r\n]|\\.)*"?|[^\s"]\S*)"#));
    /// An EEM applet that waits for the question after a password, and the
    /// command that answers it.
    static ANSWERED: LazyLock<Regex> = LazyLock::new(|| {
        regex(
            r#"(?mi)^[ \t+-]*action \S+ cli command [^\r\n]*pattern [^\r\n]*(?:ssword|sscode|secret)[^\r\n]*\r?\n[ \t+-]*action \S+ cli command "(?P<secret>[^"\r\n]+)""#,
        )
    });
    static PEER: LazyLock<Regex> = LazyLock::new(|| {
        regex(
            r#"^[ \t]*(?:"[^"\r\n]*"|[^\s#"]\S*)[ \t]+(?:"[^"\r\n]*"|\S+)[ \t]+(?P<secret>"[^"\r\n]*"|\S+)(?:[ \t]+[\d.:*/,\t -]+)?[ \t\r\n]*$"#,
        )
    });

    pub(in crate::redact) fn begins_key(line: &str) -> bool {
        line.contains("-----BEGIN ") && KEY_BEGINS.is_match(line)
    }

    pub(in crate::redact) fn ends_key(line: &str) -> bool {
        line.contains("-----END ") && KEY_ENDS.is_match(line)
    }

    pub(super) fn find(text: &str, found: &mut Vec<Range<usize>>) {
        if text.contains("-----") {
            keys(text, found);
        }
        if text.contains("Private-") {
            for caps in PUTTY.captures_iter(text) {
                let lines: usize = caps[1].parse().unwrap_or(0);
                let start = caps.get(0).map_or(0, |whole| whole.end());
                let length: usize = text[start..]
                    .split_inclusive('\n')
                    .take(lines)
                    .map(str::len)
                    .sum();
                push(text, start..start + length, found);
            }
            for caps in PUTTY_SEAL.captures_iter(text) {
                if let Some(seal) = caps.name("secret") {
                    push(text, seal.range(), found);
                }
            }
        }
        let made_of_secrets = [
            "snmp community",
            "snmp/community",
            "snmp-community",
            "dhcp-",
        ]
        .iter()
        .any(|words| text.contains(words));
        if made_of_secrets {
            sections(text, found);
        }
        if text.contains("cli command") {
            for caps in ANSWERED.captures_iter(text) {
                if let Some(answer) = caps.name("secret") {
                    push(text, answer.range(), found);
                }
            }
        }
        if text.contains("client") && text.contains("secret") {
            peers(text, found);
        }
    }

    fn keys(text: &str, found: &mut Vec<Range<usize>>) {
        let mut at = 0;
        // The window may have begun inside a key: then its end comes first.
        if let Some(end) = KEY_ENDS.find(text)
            && KEY_BEGINS
                .find(text)
                .is_none_or(|begin| begin.start() > end.start())
        {
            let mut start = end.start();
            while start > 0 {
                let line = text[..start - 1].rfind('\n').map_or(0, |found| found + 1);
                let content = &text[line..start - 1];
                let last = start == end.start() && LAST_LINE.is_match(content);
                if content.trim().is_empty() || !(last || KEY_LINE.is_match(content)) {
                    break;
                }
                start = line;
            }
            push(text, start..end.start(), found);
            at = end.end();
        }
        while let Some(begin) = KEY_BEGINS.find_at(text, at) {
            let end = match KEY_ENDS.find_at(text, begin.end()) {
                Some(end) => end.end(),
                None => {
                    // The rest of the line it begins on, then every line that
                    // can be one of a key's.
                    let mut end = super::line_end(text, begin.end());
                    while end < text.len() {
                        let next = super::line_end(text, end + 1);
                        let line = &text[end + 1..next];
                        // A window that ends with the last line of a key.
                        let last = LAST_LINE.is_match(line)
                            && is_a_full_line(text[begin.end()..end].trim_end())
                            && text[next..].trim().is_empty();
                        if !(last || KEY_LINE.is_match(line)) {
                            break;
                        }
                        end = next;
                    }
                    // The marker alone: what followed it is gone, or hidden
                    // already. It says what was there and gives nothing away.
                    if text[begin.end()..end].trim().is_empty() {
                        at = begin.end();
                        continue;
                    }
                    end
                }
            };
            push(text, begin.start()..end, found);
            at = end;
        }
    }

    /// Secrets that only their section tells: names of communities, which
    /// FortiOS writes as `set name "…"` under `config system snmp community`
    /// and RouterOS as `add name=…` under `/snmp community`, and what a
    /// RouterOS hands out as a DHCP option.
    fn sections(text: &str, found: &mut Vec<Range<usize>>) {
        let mut depth = 0usize;
        let mut wanted: Option<&Regex> = None;
        let mut broken = super::broken_lines(text).into_iter().peekable();
        let mut at = 0;
        while at < text.len() {
            let start = at;
            while broken.next_if(|lines| lines.start < start).is_some() {}
            let lines = match broken.next_if(|lines| lines.start == start) {
                Some(lines) => lines,
                None => start..super::line_end(text, start),
            };
            at = lines.end + 1;
            let line = &text[lines.clone()];
            let words = line.trim();
            let bare = words.rsplit(['#', '>', ']']).next().unwrap_or(words).trim();
            if bare.ends_with("config system snmp community")
                || bare.ends_with("config switch-controller snmp-community")
            {
                depth = 1;
                continue;
            }
            // A `]` or a `>` may stand in the command as well as in the prompt
            // before it: `/interface wireless set [ find ] name=x`.
            let menu = bare
                .strip_prefix('/')
                .or_else(|| words.starts_with('/').then_some(""));
            if let Some(menu) = menu {
                wanted = if menu == "snmp community" || menu == "snmp/community" {
                    Some(&NAME)
                } else if DHCP_OPTION.is_match(menu) {
                    Some(&OPTION_VALUE)
                } else {
                    None
                };
                continue;
            }
            if depth > 0 {
                if words.starts_with("config ") {
                    depth += 1;
                } else if words == "end" {
                    depth -= 1;
                }
            }
            let rule: &Regex = match wanted {
                Some(rule) => rule,
                None if depth == 1 => &NAME,
                None => continue,
            };
            let mut joined = super::Candidates::default();
            joined.push_joined(text, lines);
            let secret = rule
                .captures(&joined.text)
                .and_then(|caps| caps.name("secret"))
                .map(|secret| super::inside_quotes(&joined.text, secret.range()).0);
            if let Some(secret) = secret.filter(|secret| !secret.is_empty())
                && !super::is_a_variable(&joined.text[secret.clone()])
            {
                push(text, joined.original(secret), found);
            }
        }
    }

    /// The tables of pppd, `client server secret addresses`, under the line
    /// that names their columns.
    fn peers(text: &str, found: &mut Vec<Range<usize>>) {
        let mut table = false;
        let mut at = 0;
        for line in text.split_inclusive('\n') {
            let start = at;
            at += line.len();
            let words = line.trim();
            if let Some(title) = words.strip_prefix('#') {
                let title: Vec<&str> = title.split_whitespace().take(3).collect();
                table = table || title == ["client", "server", "secret"];
                continue;
            }
            if !table || words.is_empty() {
                continue;
            }
            match PEER.captures(line).and_then(|caps| caps.name("secret")) {
                Some(secret) => {
                    let span = start + secret.start()..start + secret.end();
                    push(text, super::inside_quotes(text, span).0, found);
                }
                // Another file begins.
                None => table = false,
            }
        }
    }

    fn push(text: &str, span: Range<usize>, found: &mut Vec<Range<usize>>) {
        let value = &text[span.clone()];
        let end = span.start + value.trim_end().len();
        if end > span.start && !super::already_masked(&text[span.start..end]) {
            found.push(span.start..end);
        }
    }
}
