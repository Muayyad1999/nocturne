//! There is one place that asks the computer what time it is,
//! `nocturne_app::clock`. Whatever else asks it follows a wrong clock into
//! 2036 on its own, which is how records came to be deleted that were not
//! old. So whoever asks is on this list, with the reason.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Every way a crate in this workspace has of asking for the time of day.
const ASKS: &[&str] = &[
    "SystemTime::now",
    "Utc::now",
    "Local::now",
    "OffsetDateTime::now",
    "UnixTime::now",
];

/// Who may, how often, and why.
const MAY: &[(&str, usize, &str)] = &[
    (
        "crates/nocturne-app/src/clock.rs",
        1,
        "the one clock itself",
    ),
    (
        "crates/nocturne-ai/src/provider/mod.rs",
        1,
        "an engine without the application: how long until a date a model's server names",
    ),
    (
        "crates/nocturne-snmp/src/client/mod.rs",
        1,
        "an engine without the application: bits for an id where the system has none, not a time",
    ),
    (
        "crates/nocturne-ops/src/timefmt.rs",
        1,
        "the computer's time zone, not its time",
    ),
    (
        "crates/nocturne-terminal/src/sessionlog.rs",
        3,
        "the computer's time in the text of a session's log file, which nothing reads back",
    ),
    (
        "crates/nocturne-assistant/src/prompt.rs",
        1,
        "the date the model is told, in words",
    ),
    (
        "crates/nocturne-monitor/src/smtp.rs",
        1,
        "the date line of a mail, which mail servers judge by their own clock",
    ),
    (
        "crates/nocturne-netprobe/src/tls/test_support.rs",
        1,
        "tests: certificates that are valid around today",
    ),
];

fn sources(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("a source directory") {
        let path = entry.expect("a directory entry").path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|end| end == "rs") {
            found.push(path);
        }
    }
}

#[test]
fn nothing_but_the_one_clock_asks_the_computer_what_time_it_is() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("the workspace");
    let mut files = Vec::new();
    for entry in std::fs::read_dir(root.join("crates")).expect("the crates") {
        let src = entry.expect("a crate").path().join("src");
        if src.is_dir() {
            sources(&src, &mut files);
        }
    }
    sources(&root.join("apps/desktop/src-tauri/src"), &mut files);
    assert!(files.len() > 200, "only {} files were read", files.len());

    let mut asks: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for file in files {
        let text = std::fs::read_to_string(&file).expect("a source file");
        let name = file
            .strip_prefix(root)
            .expect("inside the workspace")
            .to_string_lossy()
            .replace('\\', "/");
        for (at, line) in text.lines().enumerate() {
            let code = !line.trim_start().starts_with("//");
            if code && ASKS.iter().any(|ask| line.contains(ask)) {
                let found = format!("{name}:{}: {}", at + 1, line.trim());
                asks.entry(name.clone()).or_default().push(found);
            }
        }
    }
    for (file, count, why) in MAY {
        let found = asks.remove(*file).unwrap_or_default();
        assert_eq!(
            found.len(),
            *count,
            "{file} may ask {count} times ({why}), and asks here:\n{}",
            found.join("\n")
        );
    }
    let others: Vec<String> = asks.into_values().flatten().collect();
    assert!(
        others.is_empty(),
        "ask `nocturne_app::util::now_ms()` instead:\n{}",
        others.join("\n")
    );
}
