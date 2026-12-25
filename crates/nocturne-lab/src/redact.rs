//! Keeping the secrets in a lab's configurations inside the lab.
//!
//! A node's configuration can be a real device's: `labs.twin` boots each node
//! from the device's latest backup as it is, because rehearsing a change
//! needs the real lines, and the simulator keeps them faithfully and knows
//! nothing of secrets. So they are hidden here, on every way a
//! configuration's text leaves the lab for a person, a job record or the
//! assistant: a node's running or startup configuration (`labs.node.config`),
//! what `labs.node.config_set` answers, a lab file (`labs.export`) and the
//! lines a twin's devices refused (`labs.twin`).
//!
//! The redaction is the one configuration views use
//! (`docs/dev/features/config.md`): the engine's rules
//! (`nocturne_ai::Redactor`) plus the `config.secrets` patterns of the device
//! types involved — the profile the lab drives its network nodes with, and
//! those of the real devices a twin was built from, which the lab keeps
//! ([`LabRecord::source_profiles`](crate::model::LabRecord)). Features do not
//! link to each other, so the config feature's construction is written again
//! here from the engine and the core's profile registry.
//!
//! One [`Redaction`] serves one answer, so a placeholder means the same value
//! wherever it appears in it. Redacted text has as many lines as the text it
//! was made from, which is how a refused line is found again in its redacted
//! configuration.
//!
//! What comes back in is held to the same line: a configuration or a lab file
//! that carries a placeholder was copied out of a redacted answer, and taking
//! it would configure the placeholder itself as the secret, so it is refused
//! ([`refuse_copied_config`], [`refuse_copied_file`]).

use std::cmp::Reverse;

use nocturne_ai::Redactor;
use nocturne_app::{App, AppError, AppResult, profiles};
use nocturne_drivers::hier;
use nocturne_netsim::LabSpec;
use serde_json::json;

use crate::api::RejectedLine;
use crate::devices;

/// The audit action of a read that asked for a configuration whole. Named
/// after `config.view_unredacted`, which records the same for a stored one.
pub const VIEW_UNREDACTED: &str = "labs.view_unredacted";

/// What a refused line reads as when all of it was part of a secret that
/// runs over several lines, such as a private key: the secret's placeholder
/// stands on its first line. The engine takes it for a value already hidden.
const HIDDEN: &str = "<hidden>";

pub(crate) struct Redaction {
    redactor: Redactor,
}

impl Redaction {
    /// The engine's rules plus the `config.secrets` patterns of these device
    /// types. An id the registry does not know adds nothing.
    pub(crate) fn for_profiles<'a>(app: &App, ids: impl IntoIterator<Item = &'a str>) -> Redaction {
        let registry = profiles::registry(app);
        let mut patterns: Vec<String> = Vec::new();
        for platform in ids.into_iter().filter_map(|id| registry.get(id)) {
            for pattern in &platform.profile.config.secrets {
                if !patterns.contains(pattern) {
                    patterns.push(pattern.clone());
                }
            }
        }
        let redactor = Redactor::with_rules(&patterns).unwrap_or_else(|_| {
            // A profile is only loaded when its patterns compile. Should one
            // not, that one pattern is dropped, never the others with it.
            patterns.retain(|pattern| Redactor::with_rules(std::slice::from_ref(pattern)).is_ok());
            Redactor::with_rules(&patterns).unwrap_or_default()
        });
        Redaction { redactor }
    }

    /// For the configurations of a lab's nodes: the profile its network
    /// nodes are driven with, and the device types the configurations came
    /// from (`sources`, a twin's real devices).
    pub(crate) fn for_lab(app: &App, sources: &[String]) -> Redaction {
        Redaction::for_profiles(
            app,
            std::iter::once(devices::NETWORK_PROFILE).chain(sources.iter().map(String::as_str)),
        )
    }

    /// `text` with every secret replaced by its placeholder, line for line.
    pub(crate) fn text(&self, text: &str) -> String {
        let redacted = self.redactor.redact(text);
        if redacted.lines().count() == text.lines().count() {
            redacted
        } else {
            realign(text, &redacted)
        }
    }

    /// A lab file with the configuration of every node redacted.
    pub(crate) fn spec(&self, spec: &mut LabSpec) {
        for node in &mut spec.nodes {
            if let Some(text) = &node.startup_config {
                node.startup_config = Some(self.text(text));
            }
        }
    }

    /// The lines a device refused of `config`, each with what it answered,
    /// as they may be shown.
    ///
    /// A refused line is shown as it reads in `config` redacted, not redacted
    /// on its own: a line from the middle of a private key carries nothing a
    /// rule could recognise once the lines that say it is a key are gone. The
    /// device reads a configuration in order and reports the lines it refused
    /// in that order, so each is looked for after the one before it.
    pub(crate) fn refused(
        &self,
        config: &str,
        refused: Vec<(String, String)>,
    ) -> Vec<RejectedLine> {
        if refused.is_empty() {
            return Vec::new();
        }
        let original: Vec<&str> = config.lines().collect();
        let redacted = self.text(config);
        let redacted: Vec<&str> = redacted.lines().collect();
        let aligned = redacted.len() == original.len();
        let mut after = 0;
        let mut shown = Vec::with_capacity(refused.len());
        for (line, answer) in refused {
            let at = original
                .iter()
                .skip(after)
                .position(|candidate| *candidate == line)
                .filter(|_| aligned)
                .map(|offset| after + offset);
            let text = match at {
                Some(at) => {
                    after = at + 1;
                    match redacted[at] {
                        swallowed if swallowed.trim().is_empty() && !line.trim().is_empty() => {
                            HIDDEN.to_string()
                        }
                        text => text.to_string(),
                    }
                }
                // Not where it should be: redacted on its own, then.
                None => self.redactor.redact(&line),
            };
            shown.push((line, text, answer));
        }
        // Every value `config` holds has its placeholder by now.
        let known = self.known();
        shown
            .into_iter()
            .map(|(line, text, answer)| RejectedLine {
                error: self.answer(&answer, &line, &text, &known),
                line: text,
            })
            .collect()
    }

    /// What a device answered to a line it refused. An answer can quote the
    /// line, whole or from a keyword on (`% Ambiguous command:  "…"`), so the
    /// line and every value hidden so far are replaced wherever they stand —
    /// in one pass over the answer as it came, so that a placeholder already
    /// put in is not searched again — and the rules run over what is left.
    fn answer(&self, answer: &str, line: &str, shown: &str, known: &[(String, String)]) -> String {
        // A twin's table holds the values of every device in it; an answer
        // is a line or two, and only what it holds is worth a swap.
        let mut swaps: Vec<(&str, &str)> = known
            .iter()
            .filter(|(value, _)| answer.contains(value.as_str()))
            .map(|(value, placeholder)| (value.as_str(), placeholder.as_str()))
            .collect();
        let (line, shown) = (line.trim(), shown.trim());
        if !line.is_empty() && line != shown {
            swaps.push((line, shown));
        }
        swaps.sort_by_key(|(value, _)| Reverse(value.len()));
        self.redactor.redact(&swap_once(answer, &swaps))
    }

    /// Every value hidden so far, with its placeholder. Like the engine's own
    /// hiding of a known value, none shorter than four characters: those are
    /// ordinary words more often than they are secrets.
    fn known(&self) -> Vec<(String, String)> {
        self.redactor
            .export()
            .entries
            .into_iter()
            .filter_map(|(_, value)| {
                let placeholder = self.redactor.redact_value(&value, &value);
                (placeholder != value).then_some((value, placeholder))
            })
            .collect()
    }
}

/// The lines (numbered from 1) that hold a placeholder of an answer that
/// hides secrets. Only the numbered form counts (`<secret:3>`), which only
/// Nocturne writes; `<hidden>` can be a device's own way of masking a value,
/// on a line nobody is changing, as the change pipeline also holds.
fn copied_lines<'a>(lines: impl IntoIterator<Item = &'a str>) -> Vec<usize> {
    lines
        .into_iter()
        .enumerate()
        .filter(|(_, line)| Redactor::has_placeholders(line))
        .map(|(at, _)| at + 1)
        .collect()
}

/// `line 3`, `lines 3, 10 and 12`: at most a dozen numbers, then how many more.
fn line_numbers(numbers: &[usize]) -> String {
    const SHOWN: usize = 12;
    let shown: Vec<String> = numbers.iter().take(SHOWN).map(usize::to_string).collect();
    match shown.split_last() {
        None => String::new(),
        Some((one, [])) => format!("line {one}"),
        Some(_) if numbers.len() > SHOWN => format!(
            "lines {} and {} more",
            shown.join(", "),
            numbers.len() - SHOWN
        ),
        Some((last, rest)) => format!("lines {} and {last}", rest.join(", ")),
    }
}

/// Refuse a node's configuration, as typed (`labs.node.config_set`), that
/// was copied out of a redacted answer: the node would boot with each
/// placeholder as its community, key or password, and the real values it
/// holds would be gone. Nothing is guessed back in their place: a placeholder
/// is numbered within one answer only, and putting the wrong secret back
/// silently is worse than asking for the text again.
pub(crate) fn refuse_copied_config(lines: &[String]) -> AppResult<()> {
    let copied = copied_lines(lines.iter().map(String::as_str));
    if copied.is_empty() {
        return Ok(());
    }
    Err(AppError::invalid(format!(
        "the configuration has redaction placeholders (`<secret:…>`) where values should be, on {}: \
         it was copied from an answer that hides secret values, and the node would be configured \
         with the placeholders themselves in place of its real secrets. Read the configuration \
         with `redact: false`, edit that, and send it again.",
        line_numbers(&copied)
    ))
    .with_details(json!({ "lines": copied })))
}

/// Refuse a lab file (`labs.import`) that was exported with its secrets
/// hidden, for the same reason: its nodes would boot with the placeholders
/// as their secrets. It names the nodes and lines, never what they hold.
pub(crate) fn refuse_copied_file(spec: &LabSpec) -> AppResult<()> {
    const NAMED: usize = 8;
    let copied: Vec<(&str, Vec<usize>)> = spec
        .nodes
        .iter()
        .filter_map(|node| {
            let lines = copied_lines(node.startup_config.as_deref()?.lines());
            (!lines.is_empty()).then_some((node.name.as_str(), lines))
        })
        .collect();
    if copied.is_empty() {
        return Ok(());
    }
    let mut named: Vec<String> = copied
        .iter()
        .take(NAMED)
        .map(|(node, lines)| format!("node `{node}` {}", line_numbers(lines)))
        .collect();
    if copied.len() > NAMED {
        named.push(format!("{} more nodes", copied.len() - NAMED));
    }
    Err(AppError::invalid(format!(
        "the lab file has redaction placeholders (`<secret:…>`) where values should be: {}. \
         It was exported with its secrets hidden, and its nodes would be configured with the \
         placeholders themselves. Export the lab with `redact: false` to keep the real values, \
         or put values of your own in their place.",
        named.join("; ")
    ))
    .with_details(json!({
        "nodes": copied
            .iter()
            .map(|(node, lines)| json!({"node": node, "lines": lines}))
            .collect::<Vec<_>>(),
    })))
}

/// `text` with every `from` replaced by its `to`, in one pass from the left,
/// the first of `swaps` that matches at a place winning (put the longest
/// first): what was put in is never searched again.
fn swap_once(text: &str, swaps: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    'text: while let Some(rest) = text.get(at..).filter(|rest| !rest.is_empty()) {
        for (from, to) in swaps {
            if !from.is_empty() && rest.starts_with(from) {
                out.push_str(to);
                at += from.len();
                continue 'text;
            }
        }
        let next = rest.chars().next().map_or(1, char::len_utf8);
        out.push_str(&rest[..next]);
        at += next;
    }
    out
}

/// A secret that spans several lines (a private key) becomes one placeholder.
/// The lines it used to take are padded with empty ones, so that every line
/// after it keeps its number. (The same as the config feature's: features do
/// not link.)
fn realign(original: &str, redacted: &str) -> String {
    fn close(out: &mut Vec<String>, replaced: usize, mut replacement: Vec<String>) {
        if replacement.len() > replaced {
            // A placeholder never adds a line break, so this does not happen;
            // if it ever did, the surplus is folded into one line to keep the count.
            let surplus = replacement.split_off(replaced);
            match replacement.last_mut().or(out.last_mut()) {
                Some(last) => {
                    for extra in surplus {
                        last.push(' ');
                        last.push_str(&extra);
                    }
                }
                None => out.push(surplus.join(" ")),
            }
        }
        let padding = replaced.saturating_sub(replacement.len());
        out.extend(replacement);
        out.extend(std::iter::repeat_n(String::new(), padding));
    }

    let mut out: Vec<String> = Vec::new();
    // The stretch being rewritten: how many original lines, and what stands in for them.
    let mut replaced = 0;
    let mut replacement: Vec<String> = Vec::new();
    for line in hier::text_diff(original, redacted, None).lines {
        match line.tag.as_str() {
            "-" => replaced += 1,
            "+" => replacement.push(line.text),
            _ => {
                close(&mut out, replaced, std::mem::take(&mut replacement));
                replaced = 0;
                out.push(line.text);
            }
        }
    }
    close(&mut out, replaced, replacement);
    let mut text = out.join("\n");
    if original.ends_with('\n') {
        text.push('\n');
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn engine_only() -> Redaction {
        Redaction {
            redactor: Redactor::new(),
        }
    }

    fn refused(config: &str, lines: &[(&str, &str)]) -> Vec<RejectedLine> {
        engine_only().refused(
            config,
            lines
                .iter()
                .map(|(line, answer)| (line.to_string(), answer.to_string()))
                .collect(),
        )
    }

    const KEYED: &str = "\
config vpn certificate local
    edit \"site\"
        set private-key \"-----BEGIN ENCRYPTED PRIVATE KEY-----
MIIFDjBABgkqhkiG9w0BBQ0wMzAbBgkqhkiG9w0BBQwwDgQI
c2VjcmV0IGtleSBtYXRlcmlhbCBnb2VzIGhlcmU=
-----END ENCRYPTED PRIVATE KEY-----\"
        set comments \"after the key\"
    next
end
";

    #[test]
    fn a_secret_over_several_lines_leaves_every_line_after_it_where_it_was() {
        let redacted = engine_only().text(KEYED);
        assert!(!redacted.contains("MIIFDjBABgkqhkiG9w0BBQ0w"), "{redacted}");
        let (before, after): (Vec<&str>, Vec<&str>) =
            (KEYED.lines().collect(), redacted.lines().collect());
        assert_eq!(after.len(), before.len());
        assert_eq!(after[2], "        set private-key \"<secret:1>\"");
        assert_eq!(&after[3..6], ["", "", ""]);
        assert_eq!(after[6..], before[6..]);
        assert!(redacted.ends_with("end\n"));
    }

    #[test]
    fn a_refused_line_of_a_key_is_hidden_with_the_rest_of_the_key() {
        // An IOS device refuses every line of another vendor's key, and each
        // line alone is only base64, which no rule could know for a key.
        let shown = refused(
            KEYED,
            &[
                (
                    "        set private-key \"-----BEGIN ENCRYPTED PRIVATE KEY-----",
                    "% Invalid",
                ),
                (
                    "MIIFDjBABgkqhkiG9w0BBQ0wMzAbBgkqhkiG9w0BBQwwDgQI",
                    "% Invalid",
                ),
                ("c2VjcmV0IGtleSBtYXRlcmlhbCBnb2VzIGhlcmU=", "% Invalid"),
                ("        set comments \"after the key\"", "% Invalid"),
            ],
        );
        let lines: Vec<&str> = shown.iter().map(|line| line.line.as_str()).collect();
        assert_eq!(
            lines,
            [
                "        set private-key \"<secret:1>\"",
                HIDDEN,
                HIDDEN,
                "        set comments \"after the key\"",
            ]
        );
    }

    #[test]
    fn an_answer_that_quotes_a_line_of_a_key_hides_it_as_the_line_is_hidden() {
        // Alone, the line is only base64: no rule could know it for a key.
        let body = "MIIFDjBABgkqhkiG9w0BBQ0wMzAbBgkqhkiG9w0BBQwwDgQI";
        let shown = refused(
            KEYED,
            &[(body, &format!("% Ambiguous command:  \"{body}\""))],
        );
        assert_eq!(shown[0].line, HIDDEN);
        assert_eq!(shown[0].error, "% Ambiguous command:  \"<hidden>\"");
    }

    #[test]
    fn an_answer_that_quotes_the_refused_line_quotes_it_redacted() {
        let config = "hostname R1\nsnmp-server community Qz9NxCommunity RO\n";
        let shown = refused(
            config,
            &[(
                "snmp-server community Qz9NxCommunity RO",
                "% Ambiguous command:  \"snmp-server community Qz9NxCommunity RO\"",
            )],
        );
        assert_eq!(shown[0].line, "snmp-server community <secret:1> RO");
        assert_eq!(
            shown[0].error,
            "% Ambiguous command:  \"snmp-server community <secret:1> RO\""
        );
    }

    #[test]
    fn an_answer_that_quotes_part_of_the_line_hides_the_values_in_it() {
        // `no …` is quoted from the keyword on, so not as the line reads.
        let config = "no tacacs-server key Qz9NxTacacsKey\n";
        let shown = refused(
            config,
            &[(
                "no tacacs-server key Qz9NxTacacsKey",
                "% Ambiguous command:  \"tacacs-server key Qz9NxTacacsKey\"",
            )],
        );
        assert_eq!(shown[0].line, "no tacacs-server key <secret:1>");
        assert!(!shown[0].error.contains("Qz9Nx"), "{}", shown[0].error);
        assert!(shown[0].error.contains("<secret:1>"), "{}", shown[0].error);
    }

    #[test]
    fn a_placeholder_in_an_answer_is_never_taken_apart() {
        // `secret` is a value here, and also part of every placeholder.
        let config = "snmp-server community secret RO\n";
        let shown = refused(
            config,
            &[(
                "snmp-server community secret RO",
                "% Ambiguous command:  \"snmp-server community secret RO\"",
            )],
        );
        assert_eq!(shown[0].line, "snmp-server community <secret:1:weak> RO");
        assert_eq!(
            shown[0].error,
            "% Ambiguous command:  \"snmp-server community <secret:1:weak> RO\""
        );
    }

    #[test]
    fn only_a_numbered_placeholder_marks_a_line_as_copied_from_a_redacted_answer() {
        let lines = [
            "username ops secret 5 <secret:1>",
            "snmp-server community <secret:2:weak> RO",
            // A device's own masking, and text that only looks like it.
            "snmp-server community <hidden> RO",
            "description <secret> <secret:x> secret:3",
            "hostname R1",
        ];
        assert_eq!(copied_lines(lines), [1, 2]);
        let refused = refuse_copied_config(&lines.map(String::from)).unwrap_err();
        assert_eq!(refused.code, "invalid");
        assert!(refused.message.contains("on lines 1 and 2:"), "{refused:?}");
        assert_eq!(refused.details, Some(json!({"lines": [1, 2]})));
        let unmarked: Vec<String> = lines[2..].iter().map(|line| line.to_string()).collect();
        assert!(refuse_copied_config(&unmarked).is_ok());
    }

    #[test]
    fn a_refusal_names_a_dozen_lines_at_most_and_counts_the_rest() {
        assert_eq!(line_numbers(&[7]), "line 7");
        assert_eq!(line_numbers(&[3, 10]), "lines 3 and 10");
        let many: Vec<usize> = (1..=15).collect();
        assert_eq!(
            line_numbers(&many),
            "lines 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12 and 3 more"
        );
    }

    #[test]
    fn one_pass_puts_in_what_it_finds_and_reads_on_after_it() {
        assert_eq!(
            swap_once(
                "a long value, a value, along",
                &[("long value", "<L>"), ("value", "<V>"), ("<L>", "never")]
            ),
            "a <L>, a <V>, along"
        );
        assert_eq!(swap_once("héllo wörld", &[("wörld", "x")]), "héllo x");
        assert_eq!(swap_once("", &[("a", "b")]), "");
    }
}

// TEMPORARY-TIMING-BEGIN
#[cfg(test)]
mod timing {
    #[allow(unused_imports)]
    use super::*;
    const CONFIG: &str = include_str!("../../nocturne-ai/timing-config.txt");
    fn time(label: &str, mut run: impl FnMut()) {
        let start = std::time::Instant::now();
        run();
        let cold = start.elapsed().as_secs_f64();
        let mut each = Vec::new();
        for _ in 0..3 {
            let start = std::time::Instant::now();
            run();
            each.push(start.elapsed().as_secs_f64());
        }
        each.sort_by(f64::total_cmp);
        println!("TIME {label}: best {:.3} s, median {:.3} s, first {cold:.3} s", each[0], each[1]);
    }
    #[allow(dead_code)]
    fn patterns(only: Option<&str>) -> Vec<String> {
        let (registry, _) = nocturne_drivers::profile::Registry::builtin();
        let mut out: Vec<String> = Vec::new();
        for platform in registry.platforms() {
            if only.is_some_and(|id| platform.profile.id != id) { continue; }
            for pattern in &platform.profile.config.secrets {
                if !out.contains(pattern) { out.push(pattern.clone()); }
            }
        }
        out
    }
    #[test]
    #[ignore]
    fn timing() {
        let ios = patterns(Some("cisco_ios"));
        time("lab text", || {
            let redaction = Redaction { redactor: Redactor::with_rules(&ios).unwrap() };
            std::hint::black_box(redaction.text(CONFIG));
        });
    }
}
// TEMPORARY-TIMING-END
