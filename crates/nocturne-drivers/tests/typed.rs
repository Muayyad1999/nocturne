//! A device receives exactly the text somebody approved, or nothing.
//!
//! Everything here is said about a console with a line editor (see
//! `console`): what it ran is held against what was asked for.

mod console;

use std::sync::{Arc, Mutex};

use console::{Habits, Seen, console};
use nocturne_drivers::profile::Registry;
use nocturne_drivers::session::{CliSession, Credentials, SessionOptions};

/// A session on a console that reads what is typed with these habits, driven
/// with a device type as it ships. What the login typed is forgotten.
async fn session(profile: &str, habits: Habits) -> (CliSession, Arc<Mutex<Seen>>) {
    let (registry, errors) = Registry::builtin();
    assert!(errors.is_empty(), "{errors:?}");
    let platform = registry.get(profile).expect("a built-in device type");
    let (console, seen) = console(habits);
    let session = CliSession::start(
        Box::new(console),
        platform,
        &Credentials::default(),
        &SessionOptions::default(),
        None,
    )
    .await
    .expect("a login");
    *seen.lock().unwrap() = Seen::default();
    (session, seen)
}

fn lines(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| line.to_string()).collect()
}

fn typed(seen: &Arc<Mutex<Seen>>) -> (Vec<u8>, Vec<String>) {
    let mut seen = seen.lock().unwrap();
    let seen = std::mem::take(&mut *seen);
    (seen.bytes, seen.ran)
}

#[tokio::test(start_paused = true)]
async fn a_change_with_a_key_press_hidden_in_a_line_types_nothing_at_all() {
    let (mut session, seen) = session("cisco_ios", Habits::ios()).await;
    // Ctrl+U takes back what stands before it: what is left is a command
    // nobody read, on a line that looks like a description.
    let result = session
        .configure(&lines(&[
            "interface GigabitEthernet0/1",
            "description x\u{15}do erase startup-config",
        ]))
        .await;
    let (bytes, ran) = typed(&seen);
    assert!(result.is_err(), "{result:?}");
    assert!(ran.is_empty() && bytes.is_empty(), "the device ran {ran:?}");
}

#[tokio::test(start_paused = true)]
async fn a_letter_the_console_would_take_for_a_key_is_refused_like_the_key() {
    let (mut session, seen) = session("cisco_ios", Habits::ios()).await;
    for line in [
        // CA 8A: with the top bits off, `J` and Enter.
        "description J\u{28a}do reload",
        // C6 95: `F` and Ctrl+U.
        "description \u{195}do reload",
        // An honest description, half of which would be run.
        "description مكتب علي",
        "description bureau d\u{e9}port\u{e9}",
    ] {
        let result = session
            .configure(&lines(&["interface GigabitEthernet0/1", line]))
            .await;
        let (bytes, ran) = typed(&seen);
        assert!(result.is_err(), "`{line}` was typed");
        assert!(ran.is_empty() && bytes.is_empty(), "the device ran {ran:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_question_mark_reaches_the_device_as_a_letter_and_is_not_answered_with_help() {
    let (mut session, seen) = session("cisco_ios", Habits::ios()).await;
    for line in ["description who?", "username a secret pa?ss"] {
        let result = session.configure(&lines(&[line])).await.unwrap();
        assert!(result.ok(), "{result:?}");
        assert_eq!(
            typed(&seen).1,
            ["configure terminal", line, "end"],
            "what the device was told is what was asked for"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_tab_is_not_typed_because_it_completes_the_word_before_it() {
    let (mut session, seen) = session("cisco_ios", Habits::ios()).await;
    let result = session.exec("show ver\tsion").await;
    let (bytes, ran) = typed(&seen);
    assert!(result.is_err(), "{result:?}");
    assert!(ran.is_empty() && bytes.is_empty(), "the device ran {ran:?}");
}

#[tokio::test(start_paused = true)]
async fn a_line_longer_than_the_console_takes_is_refused_instead_of_cut() {
    let (mut session, seen) = session("cisco_ios", Habits::ios()).await;
    let fits = format!("description {}", "x".repeat(254 - "description ".len()));
    let result = session.configure(std::slice::from_ref(&fits)).await.unwrap();
    assert!(result.ok(), "{result:?}");
    assert_eq!(typed(&seen).1, ["configure terminal", &fits, "end"]);

    let result = session.configure(&[format!("{fits}x")]).await;
    let (bytes, ran) = typed(&seen);
    assert!(result.is_err(), "{result:?}");
    assert!(ran.is_empty() && bytes.is_empty(), "the device ran {ran:?}");
}
