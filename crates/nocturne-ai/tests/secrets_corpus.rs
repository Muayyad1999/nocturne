//! The built-in rules held to the corpus of every maker's secret commands.

use nocturne_ai::Redactor;

mod secrets;
use secrets::{PLACES, Wanted, corpus, hold, leaves_ordinary_lines, lost, ordinary, sources};

#[test]
fn the_built_in_rules_hide_every_secret_of_the_corpus_and_nothing_else() {
    hold(
        "the built-in rules",
        &corpus(),
        PLACES,
        Wanted::Exact,
        |text| Redactor::new().redact(text),
    );
}

#[test]
fn a_line_without_a_secret_is_left_exactly_as_it_is() {
    leaves_ordinary_lines("the built-in rules", |text| Redactor::new().redact(text));
}
