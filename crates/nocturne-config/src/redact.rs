//! Hiding secrets in configuration text before it leaves the backend.
//!
//! One [`Redaction`] is used for everything that goes into one response, so a
//! placeholder means the same secret wherever it appears in that response —
//! on both sides of a diff, or on two devices in one search.
//!
//! Redacted text always has exactly as many lines as the text it was made
//! from. Line numbers in search results, diffs and compliance evidence
//! therefore mean the same line whether the configuration is shown redacted
//! or not.

use nocturne_ai::Redactor;
use nocturne_app::{App, profiles};

pub struct Redaction {
    redactor: Redactor,
}

impl Redaction {
    /// The built-in rules plus the `config.secrets` patterns of the given device types.
    pub fn for_profiles<'a>(
        app: &App,
        profile_ids: impl IntoIterator<Item = &'a str>,
    ) -> Redaction {
        let registry = profiles::registry(app);
        let mut patterns: Vec<String> = Vec::new();
        for platform in profile_ids.into_iter().filter_map(|id| registry.get(id)) {
            for pattern in &platform.profile.config.secrets {
                if !patterns.contains(pattern) {
                    patterns.push(pattern.clone());
                }
            }
        }
        Redaction::with_patterns(patterns)
    }

    fn with_patterns(mut patterns: Vec<String>) -> Redaction {
        // Profiles are only loaded when their patterns compile. Should one not,
        // drop that one pattern rather than every profile rule with it.
        patterns.retain(|pattern| regex::Regex::new(pattern).is_ok());
        Redaction {
            redactor: Redactor::with_rules(&patterns).unwrap_or_default(),
        }
    }

    /// Replace every secret in `text` by its placeholder, line for line.
    pub fn text(&self, text: &str) -> String {
        self.redactor.redact_line_for_line(text)
    }
}

/// Whether the built-in rules would hide part of `text` — used to tell a
/// person that what they typed can never match redacted text.
pub fn has_secret(text: &str) -> bool {
    Redactor::new().redact(text) != text
}

/// Whether `text` carries placeholders left by an earlier redaction.
pub fn has_placeholders(text: &str) -> bool {
    Redactor::has_placeholders(text)
}

#[cfg(test)]
#[path = "../../nocturne-ai/tests/secrets/mod.rs"]
mod secrets;

#[cfg(test)]
mod tests {
    use super::secrets::{
        PLACES, Place, Wanted, corpus, corpus_of, hides_what_routeros_prints, hold, hold_together,
        leaves_ordinary_lines, survivor,
    };
    use super::*;
    use nocturne_drivers::profile::Registry;
    use pretty_assertions::assert_eq;

    /// The rules of the engine know what the makers Nocturne ships write; of
    /// any other only its own device type tells.
    #[test]
    fn a_word_only_the_device_type_knows_is_hidden_and_a_broken_pattern_takes_no_other_with_it() {
        let text = "hostname CORE\nsesame hallway\nsesame attic\n";
        let own = r"(?m)^sesame (?P<secret>\S+)".to_string();
        for patterns in [vec![own.clone()], vec!["(".to_string(), own]] {
            assert_eq!(
                Redaction::with_patterns(patterns).text(text),
                "hostname CORE\nsesame <secret:1>\nsesame <secret:2>\n"
            );
        }
        assert_eq!(Redaction::with_patterns(Vec::new()).text(text), text);
    }

    /// The patterns of one device type Nocturne ships, or of all of them.
    fn patterns(only: Option<&str>) -> Vec<String> {
        let (registry, problems) = Registry::builtin();
        assert!(problems.is_empty(), "{problems:?}");
        registry
            .platforms()
            .filter(|platform| only.is_none_or(|id| platform.profile.id == id))
            .flat_map(|platform| platform.profile.config.secrets.clone())
            .collect()
    }

    /// A search or a comparison reads the devices of every type at once, a
    /// page of one device its own.
    #[test]
    fn a_configuration_of_any_maker_is_shown_without_its_secrets_and_whole_otherwise() {
        let all = Redaction::with_patterns(patterns(None));
        hold_together("every device type's rules", &corpus(), PLACES, |text| {
            all.text(text)
        });
        leaves_ordinary_lines("every device type's rules", |text| all.text(text));
        hides_what_routeros_prints("every device type's rules", |text| all.text(text));
        for id in [
            "cisco_ios",
            "cisco_nxos",
            "cisco_xr",
            "arista_eos",
            "hp_procurve",
            "juniper_junos",
            "linux",
            "mikrotik_routeros",
        ] {
            let own = Redaction::with_patterns(patterns(Some(id)));
            hold(id, &corpus_of(id), PLACES, Wanted::Exact, |text| {
                own.text(text)
            });
        }
    }

    /// A collection that quotes what a command printed asks the device type's
    /// own patterns and nothing else (`Platform::secrets_in`). They need not
    /// know every command, the built-in rules do; but a value one of them
    /// stops in the middle of leaves its rest to be read.
    #[test]
    fn what_a_device_types_own_pattern_finds_of_a_secret_it_finds_whole() {
        let (registry, _) = Registry::builtin();
        let mut found_whole = 0;
        let mut cut: Vec<String> = Vec::new();
        for platform in registry.platforms() {
            let id = platform.profile.id.as_str();
            for entry in corpus_of(id) {
                let text = entry
                    .at(Place::Middle, &entry.text)
                    .expect("any entry stands in a configuration");
                let found = platform.secrets_in(&text);
                let mut shown = text.clone();
                for secret in &found {
                    shown = shown.replace(secret.value, "<hidden>");
                }
                for value in &entry.values {
                    // A password of several words that no quote closes: a
                    // pattern cannot tell its rest from an option behind it.
                    // The built-in rules take the line to its end.
                    if value.contains(' ') && !entry.text.contains('"') {
                        continue;
                    }
                    let start = text.find(value.as_str()).expect("the value is there");
                    let touched = found.iter().any(|secret| {
                        let at = secret.value.as_ptr() as usize - text.as_ptr() as usize;
                        at < start + value.len() && start < at + secret.value.len()
                    });
                    if touched {
                        found_whole += 1;
                        if let Some(rest) = survivor(value, &shown) {
                            cut.push(format!("{id}: {rest:?} is left of {:?}", entry.text));
                        }
                    }
                }
            }
        }
        assert!(cut.is_empty(), "{} cut: {cut:#?}", cut.len());
        assert!(found_whole > 300, "only {found_whole} were found at all");
    }

    #[test]
    fn what_is_shown_has_a_line_for_every_line_of_the_configuration() {
        for end in ["\n", "\r\n"] {
            let config: String = corpus()
                .iter()
                .map(|entry| entry.text.replace('\n', end) + end)
                .collect();
            let shown = Redaction::with_patterns(patterns(None)).text(&config);
            assert_eq!(shown.lines().count(), config.lines().count());
            assert!(shown.ends_with(end));
        }
    }

    fn redact(text: &str) -> String {
        Redaction::with_patterns(Vec::new()).text(text)
    }

    #[test]
    fn single_line_secrets_stay_on_their_line() {
        let config =
            "hostname R1\nenable secret 5 $1$abcd$efghijklmnopqrstuvwxyz\nntp server 192.0.2.1\n";
        assert_eq!(
            redact(config),
            "hostname R1\nenable secret 5 <secret:1>\nntp server 192.0.2.1\n"
        );
    }

    #[test]
    fn a_multi_line_secret_keeps_the_line_numbers_after_it() {
        let config = "\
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
        let redacted = redact(config);
        assert!(!redacted.contains("MIIFDjBABgkqhkiG9w0BBQ0w"), "{redacted}");
        assert!(
            !redacted.contains("c2VjcmV0IGtleSBtYXRlcmlhbCBnb2VzIGhlcmU"),
            "{redacted}"
        );
        let before: Vec<&str> = config.lines().collect();
        let after: Vec<&str> = redacted.lines().collect();
        assert_eq!(after.len(), before.len());
        assert_eq!(after[2], "        set private-key \"<secret:1>\"");
        assert_eq!(&after[3..6], ["", "", ""]);
        // Everything after the key is where it was.
        assert_eq!(after[6..], before[6..]);
        assert!(redacted.ends_with("end\n"));
    }

    #[test]
    fn secret_and_placeholder_detection() {
        assert!(has_secret("snmp-server community S3cr3t RO"));
        assert!(!has_secret("snmp-server location Building 2"));
        assert!(has_placeholders("enable secret 5 <secret:3>"));
        assert!(!has_placeholders("enable secret 5 $1$abc"));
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
        time("config text", || {
            let redaction = Redaction::with_patterns(ios.clone());
            std::hint::black_box(redaction.text(CONFIG));
        });
    }
}
// TEMPORARY-TIMING-END
