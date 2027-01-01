//! Every template that ships is written in letters the consoles it is for
//! take as letters: one that were not would be refused only once somebody
//! made a change of it.

use nocturne_automation::builtins;
use nocturne_automation::model::TemplateKind;
use nocturne_drivers::profile::Registry;
use nocturne_drivers::typed;
use regex::Regex;

#[test]
fn every_line_of_a_built_in_template_can_be_typed_on_the_device_types_it_is_for() {
    let (registry, _) = Registry::builtin();
    let code = Regex::new(r"(?s)\{%.*?%\}|\{#.*?#\}").unwrap();
    let value = Regex::new(r"(?s)\{\{.*?\}\}").unwrap();
    let mut lines_seen = 0;
    for template in builtins::all() {
        assert!(!template.profiles.is_empty(), "{}", template.id);
        let text = code.replace_all(&template.body, "");
        let text = value.replace_all(&text, "x");
        for profile in &template.profiles {
            let platform = registry
                .get(profile)
                .unwrap_or_else(|| panic!("{}: no device type `{profile}`", template.id));
            let config = template.kind == TemplateKind::Config;
            for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
                // Its text and its end are on lines of their own.
                if typed::opens_banner(line).is_some() {
                    continue;
                }
                if let Err(problem) = platform.keys_for(line, config) {
                    panic!("{} on {profile}: `{line}`: {problem}", template.id);
                }
                lines_seen += 1;
            }
        }
    }
    assert!(lines_seen > 50, "only {lines_seen} lines were looked at");
}
