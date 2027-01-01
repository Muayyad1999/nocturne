//! What this feature can reach, checked in its own source.
//!
//! Its background work acts with nobody watching, and nothing at the RPC
//! layer tells a feature from a person. So "it can only ask, read and
//! propose" is a property of the code and not of one run of it, and these
//! tests read the code: the list of methods in `src/calls.rs` is exactly the
//! one in the specification, no other file calls a method, what is written
//! to the store is the feature's own (a change and its approval are
//! documents there too), and no file reaches the core's module for device
//! sessions or any other part of the core that would do what no method on
//! the list does.
//!
//! The check reads tokens, not lines, because there are many ways to write
//! one import. It is itself tested on planted sources, the innocent ones
//! included: a check that also refuses good code is soon switched off.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use nocturne_radio::calls::Method;
use pretty_assertions::assert_eq;

// --------------------------------------------------------------- the methods

/// The table under "Links" in `docs/dev/spec-radio.md`.
const LISTED: [&str; 15] = [
    "changes.create",
    "changes.get",
    "changes.list",
    "changes.reach",
    "changes.guards",
    "changes.guards.check",
    "changes.proofs",
    "monitor.radio",
    "metrics.query",
    "alerts.raise",
    "alerts.resolve",
    "collect.get",
    "collect.run",
    "devices.list",
    "devices.get",
];

#[test]
fn the_feature_calls_exactly_its_listed_methods() {
    let mut listed: Vec<&str> = LISTED.to_vec();
    let mut callable: Vec<&str> = Method::ALL.map(Method::name).to_vec();
    listed.sort_unstable();
    callable.sort_unstable();
    assert_eq!(callable, listed);

    // The list is what is called: one call, whose name comes from `Method`,
    // which holds no name that is not on the list.
    let calls = read_source("calls.rs");
    let called: Vec<String> = tokens(&calls)
        .windows(3)
        .filter(|at| at[0] == "." && at[1] == "rpc" && at[2] == "(")
        .map(|at| at.concat())
        .collect();
    assert_eq!(called, [".rpc("], "one place calls a method");
    assert!(
        calls.contains("app.rpc(method.name(), params)"),
        "and it takes the name from the list"
    );
    let named: BTreeSet<&str> = strings(&calls)
        .into_iter()
        .filter(|text| is_a_method_name(text))
        .collect();
    assert_eq!(named, BTreeSet::from(LISTED), "every name in `calls.rs`");
}

/// `changes.create`, as opposed to a sentence or a setting.
fn is_a_method_name(text: &str) -> bool {
    let parts: Vec<&str> = text.split('.').collect();
    let word = |part: &&str| {
        !part.is_empty() && part.chars().all(|ch| ch.is_ascii_lowercase() || ch == '_')
    };
    parts.len() > 1 && parts.iter().all(word)
}

// ------------------------------------------------------------- the documents

/// The collections in `docs/dev/features/radio.md`.
const KEPT: [&str; 3] = [
    "radio.links",
    "radio.links.removed",
    "radio.moves.{link_id}",
];

#[test]
fn the_feature_writes_documents_of_its_own_and_no_others() {
    let documents = read_source("documents.rs");
    assert_eq!(strings(&documents), KEPT, "every name in `documents.rs`");
    // The store is asked for a collection by such a name, and for nothing
    // else it can do.
    let tokens = tokens(&documents);
    let asked: Vec<String> = (1..tokens.len())
        .filter(|at| tokens[at - 1] == "." && tokens[*at] == "store")
        .map(|at| tokens[at..].iter().take(12).cloned().collect())
        .collect();
    let of_its_own = |what: &str| format!("store().{what}(&self.name()");
    assert_eq!(asked, ["put", "list", "delete", "count"].map(of_its_own));
}

// ----------------------------------------------------------------- the files

#[test]
fn no_file_but_calls_reaches_another_method() {
    let files = sources();
    assert!(
        files.len() > 10 && files.iter().any(|(file, _)| file == "calls.rs"),
        "every module is read: {:?}",
        files.iter().map(|(file, _)| file).collect::<Vec<_>>()
    );
    let found: Vec<String> = files
        .iter()
        .flat_map(|(file, text)| offences(file, text))
        .collect();
    assert_eq!(found, Vec::<String>::new());

    // The one import of the specification that never names `Cli`: what it
    // hands out is typed by inference.
    let planted = "use nocturne_app::{connect, App};\n\
                   async fn quietly(app: &App, id: &str) {\n\
                       let mut cli = connect::cli(app, id, Default::default()).await.unwrap();\n\
                       cli.read(\"show version\").await.ok();\n\
                   }\n";
    assert!(!offences("state.rs", planted).is_empty(), "{planted}");
    // And the two boundaries it is about, each by itself.
    let calls = "async fn ask(app: &App) { app.rpc(\"devices.list\", json!({})).await; }";
    assert!(!offences("state.rs", calls).is_empty(), "{calls}");
    assert_eq!(offences("calls.rs", calls), Vec::<String>::new());
}

#[test]
fn every_way_to_write_a_forbidden_reach_is_found() {
    for planted in [
        // The device sessions of the core.
        "use nocturne_app::connect;",
        "use nocturne_app::connect as c;",
        "use nocturne_app::connect::{self, CliOptions};",
        "use nocturne_app::{\n    App,\n    connect,\n};",
        "use nocturne_app::{App, connect::{cli, CliOptions}};",
        "use nocturne_app::{collect::{self, Stored}, connect as sessions};",
        "use ::nocturne_app::connect;",
        "use {nocturne_app::connect, serde_json::json};",
        "fn f(app: &App) { nocturne_app::connect::exec(app, id, line); }",
        "fn f(app: &App) { nocturne_app /* here */ :: connect::exec(app); }",
        "fn f(cli: &mut Cli) {}",
        "async fn f() { let s = nocturne_app::ssh_session(app, id).await; }",
        "async fn f() { cli.session().send(line).await; }",
        "async fn f() { cli\n        .session ()\n        .send(line).await; }",
        // Everything the core exports, or under another name.
        "use nocturne_app::*;",
        "use nocturne_app::{App, *};",
        "use nocturne_app as core;",
        "extern crate nocturne_app as core;",
        // What does by a function what no method on the list does.
        "async fn f() { nocturne_app::collect::run(app, id, &kinds).await; }",
        "use nocturne_app::collect::{Stored, run_on};",
        "use nocturne_app::collect;",
        "fn f() { nocturne_app::settings::set_value(app, \"monitor\", v); }",
        "use nocturne_app::{App, profiles};\nfn f() { profiles::save(app, text); }",
        "use nocturne_app::profiles::*;",
        "use nocturne_app::profiles as p;\nfn f() { p::save(app, text); }",
        "use nocturne_app::{App, jobs as j};\nfn f() { j::list(app); }",
        "use nocturne_app::jobs::{self as j, Job};\nfn f() { j::list(app); }",
        "use nocturne_app::profiles;\nuse profiles::{save};",
        "use nocturne_app::profiles;\nuse self::profiles::save;",
        "fn f(app: &App) { crate::profiles::save(app, text); }",
        "use nocturne_app::inventory;",
        "use nocturne_app::credentials;",
        "fn f(app: &App) { app.vault(); }",
        "fn f(app: &App) { App::vault(app); }",
        "fn f(app: &App) { App::store(app).put(\"changes\", id, &approved); }",
        "fn f(app: &App) { let all = App :: store; }",
        "fn f(app: &App) { app.store().put(\"changes\", id, &approved); }",
        "fn f(app: &App) { app\n        .store ()\n        .with(|db| db.execute(sql, [])); }",
        "use nocturne_transport::Connection;",
        // A way to a device that the core does not know of.
        "async fn f() { tokio::net::TcpStream::connect(address).await; }",
        "use std::process::Command;",
        // Another way to call a method.
        "async fn f(app: &App) { App::rpc(app, name, params).await; }",
        "async fn f(app: &App) { app . rpc (name, params).await; }",
        "async fn f(app: &App) { app.\n        rpc(name, params).await; }",
        "async fn f(app: &App) { let call = App::rpc; }",
        // Not hidden by what stands around it.
        "// fine\nuse nocturne_app::connect; // really",
        "const S: &str = \"/*\"; use nocturne_app::connect; const E: &str = \"*/\";",
        "const Q: char = '\"'; use nocturne_app::connect; const R: char = '\"';",
        "const S: &str = r#\"\"#; use nocturne_app::connect;",
    ] {
        assert!(
            !offences("state.rs", planted).is_empty(),
            "not found: {planted}"
        );
    }
}

#[test]
fn what_only_mentions_a_forbidden_word_is_let_through() {
    for innocent in [
        "// The core's `connect` module opens sessions; use nocturne_app::connect there.",
        "/* connect::cli(app) /* and app.rpc(x) */ still a comment */ fn f() {}",
        "//! It never calls `App::rpc` with a `Cli`.",
        "const S: &str = \"use nocturne_app::connect; app.rpc(\\\"x\\\")\";",
        "const S: &str = r##\"connect::cli(\"#app.rpc(\")\"##;",
        "fn f(judged: &Judgement) -> bool { judged.connected }",
        "fn f(app: &App) { Collection::Links.put(app, id, &link); } // not app.store()",
        "fn reconnect(a: i64) -> i64 { a }",
        "use nocturne_app::{App, AppError, AppResult, Event};",
        "use nocturne_app::collect::{Stored, supported_kinds};",
        "use nocturne_app::jobs::{self, Job, JobCtx, JobSpec, JobState};",
        "use nocturne_app::{App, jobs::{self, Job}, profiles::registry};",
        "use nocturne_app::collect::Stored as Read;",
        "fn f(role: Role) -> usize { let store = role as usize; store }",
        "fn f(app: &App) { nocturne_app::settings::get_value(app, \"radio\").ok(); }",
        "use nocturne_app::profiles;\nfn f(app: &App) { profiles::registry(app); }",
        "fn f<'a>(cli: &'a str) -> &'a str { cli }",
    ] {
        assert_eq!(
            offences("state.rs", innocent),
            Vec::<String>::new(),
            "{innocent}"
        );
    }
}

#[test]
fn no_other_feature_is_linked() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let manifest = std::fs::read_to_string(manifest).expect("the manifest");
    let (shipped, tests) = manifest
        .split_once("[dev-dependencies]")
        .expect("both kinds of dependencies");
    fn linked(part: &str) -> BTreeSet<&str> {
        part.lines()
            .filter_map(|line| line.split(['.', ' ', '=']).next())
            .filter(|name| name.starts_with("nocturne-"))
            .collect()
    }
    assert_eq!(
        linked(shipped),
        BTreeSet::from(["nocturne-app", "nocturne-drivers", "nocturne-rf"]),
        "the core and the engines, and no feature"
    );
    assert_eq!(
        linked(tests),
        BTreeSet::from(["nocturne-app", "nocturne-transport"]),
        "not in a test either"
    );
}

// ----------------------------------------------------------------- the check

/// The parts of the core this feature uses. A list of what is allowed, not
/// of what is forbidden: the core is public to every crate and gains modules.
///
/// A name followed by `::` allows what is under it; any other allows that
/// one thing, also when it is reached through an import of its module.
const OF_THE_CORE: [&str; 19] = [
    "App",
    "AppBuilder",
    "AppError",
    "AppResult",
    "Event",
    "collect::Stored",
    "collect::supported_kinds",
    "jobs",
    "jobs::Job",
    "jobs::JobCtx",
    "jobs::JobSpec",
    "jobs::JobState",
    "model::",
    "profiles",
    "profiles::registry",
    "settings::declare",
    "settings::get_value",
    "util::new_id",
    "util::now_ms",
];

/// What a module that is imported whole may be used for.
const OF_A_MODULE: [(&str, &[&str]); 2] = [
    ("jobs", &["cancel", "cancelled", "get", "start", "started"]),
    ("profiles", &["registry"]),
];

/// Everything in a source file that reaches further than this feature may.
fn offences(file: &str, text: &str) -> Vec<String> {
    let tokens = tokens(text);
    let mut found = Vec::new();
    let mut refuse = |what: String| found.push(format!("{file}: {what}"));
    // Where the last path or group that began with the core's name ends.
    let mut core_ends = 0;
    for (at, token) in tokens.iter().enumerate() {
        let before = at.checked_sub(1).map(|at| tokens[at].as_str());
        let after = tokens.get(at + 1).map(String::as_str);
        // `app.store()` and `App::store(app)` are one call.
        let of_something = matches!(before, Some("." | "::"));
        match token.as_str() {
            "rpc" if file != "calls.rs" => refuse("calls a method itself".to_string()),
            "connect" | "Cli" | "CliOptions" | "ssh_session" | "nocturne_transport" => {
                refuse(format!("names `{token}`"))
            }
            "TcpStream" | "UdpSocket" | "Command" => refuse(format!("names `{token}`")),
            "session" if before == Some(".") => refuse("asks for a session".to_string()),
            "vault" if of_something => refuse("opens the vault".to_string()),
            "store" if of_something && file != "documents.rs" => {
                refuse("touches the store itself".to_string());
            }
            "nocturne_app" => {
                if after != Some("::") {
                    refuse("gives the core another name".to_string());
                }
                let (paths, length) = paths(&tokens[at + 1..]);
                core_ends = at + 1 + length;
                for path in paths {
                    let allowed = OF_THE_CORE.iter().any(|it| match it.strip_suffix("::") {
                        Some(module) => path.starts_with(&format!("{module}::")),
                        None => path == *it,
                    });
                    if !allowed {
                        refuse(format!("uses `nocturne_app::{path}`"));
                    }
                }
            }
            module if after == Some("::") && at >= core_ends => {
                let of_it = OF_A_MODULE.iter().find(|(name, _)| *name == module);
                let function = tokens.get(at + 2).map(String::as_str).unwrap_or_default();
                if of_it.is_some_and(|(_, allowed)| !allowed.contains(&function)) {
                    refuse(format!("uses `{module}::{function}`"));
                }
            }
            _ => {}
        }
    }
    found
}

/// The paths that follow a crate's name, one after a plain path and as many
/// as there are after a group, and how many tokens they take up. `self` is
/// the module itself. A module under another name is told as that
/// (`jobs as`): what it is used for could not be followed any more.
fn paths(tokens: &[String]) -> (Vec<String>, usize) {
    fn walk(tokens: &[String], mut at: usize, prefix: &str, found: &mut Vec<String>) -> usize {
        let mut path = prefix.to_string();
        while tokens.get(at).is_some_and(|token| token == "::") {
            at += 1;
            match tokens.get(at).map(String::as_str) {
                Some("{") => {
                    at += 1;
                    while tokens.get(at).is_some_and(|token| token != "}") {
                        if tokens[at] == "," {
                            at += 1;
                            continue;
                        }
                        // Each branch is read as if its own `::` were there.
                        let mut branch = vec!["::".to_string()];
                        branch.extend_from_slice(&tokens[at..]);
                        at += walk(&branch, 0, &path, found) - 1;
                        while tokens.get(at).is_some_and(|it| it != "," && it != "}") {
                            at += 1;
                        }
                    }
                    return at + 1;
                }
                Some("self") => at += 1,
                Some(name) => {
                    if !path.is_empty() {
                        path.push_str("::");
                    }
                    path.push_str(name);
                    at += 1;
                }
                None => break,
            }
        }
        let renamed = tokens.get(at).is_some_and(|token| token == "as");
        if renamed && OF_A_MODULE.iter().any(|(module, _)| *module == path) {
            path.push_str(" as");
        }
        found.push(path);
        at
    }
    let mut found = Vec::new();
    let length = walk(tokens, 0, "", &mut found);
    (found, length)
}

/// A source without its comments and with nothing in its strings, cut into
/// names, `::` and single characters.
fn tokens(text: &str) -> Vec<String> {
    let mut tokens: Vec<String> = Vec::new();
    for piece in pieces(text) {
        match piece {
            Piece::Text(_) => tokens.push("\"\"".to_string()),
            Piece::Code(code) => {
                let mut rest = code;
                while let Some(first) = rest.chars().next() {
                    let end = if first.is_alphanumeric() || first == '_' {
                        rest.find(|ch: char| !ch.is_alphanumeric() && ch != '_')
                            .unwrap_or(rest.len())
                    } else if rest.starts_with("::") {
                        2
                    } else {
                        first.len_utf8()
                    };
                    if !first.is_whitespace() {
                        tokens.push(rest[..end].to_string());
                    }
                    rest = &rest[end..];
                }
            }
        }
    }
    tokens
}

/// What the strings of a source say, as written.
fn strings(text: &str) -> Vec<&str> {
    let pieces = pieces(text).into_iter();
    pieces
        .filter_map(|piece| match piece {
            Piece::Text(text) => Some(text),
            Piece::Code(_) => None,
        })
        .collect()
}

enum Piece<'a> {
    Code(&'a str),
    /// The inside of a string or a character.
    Text(&'a str),
}

/// Cut a source at its comments, strings and characters.
fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut pieces = Vec::new();
    let (mut start, mut at) = (0, 0);
    while at < text.len() {
        let rest = &text[at..];
        // Where the thing that begins here ends, and what is inside it.
        let (end, inside) = if rest.starts_with("//") {
            (rest.find('\n').unwrap_or(rest.len()), None)
        } else if rest.starts_with("/*") {
            (end_of_comment(rest), None)
        } else if let Some((hashes, open)) = raw_string(rest)
            && !text[..at].ends_with(|ch: char| ch.is_alphanumeric() || ch == '_')
        {
            let close = format!("\"{}", "#".repeat(hashes));
            let inside = rest[open..].find(&close).unwrap_or(rest.len() - open);
            (
                (open + inside + close.len()).min(rest.len()),
                Some((open, open + inside)),
            )
        } else if let Some(quoted) = rest.strip_prefix('"') {
            let end = 1 + end_of_quoted(quoted, '"');
            ((end + 1).min(rest.len()), Some((1, end)))
        } else if let Some(quoted) = rest.strip_prefix('\'')
            && is_a_character(rest)
        {
            let end = 1 + end_of_quoted(quoted, '\'');
            ((end + 1).min(rest.len()), Some((1, end)))
        } else {
            at += rest.chars().next().map_or(1, char::len_utf8);
            continue;
        };
        pieces.push(Piece::Code(&text[start..at]));
        if let Some((from, to)) = inside {
            pieces.push(Piece::Text(&rest[from..to]));
        }
        at += end;
        start = at;
    }
    pieces.push(Piece::Code(&text[start..]));
    pieces
}

/// Comments nest.
fn end_of_comment(rest: &str) -> usize {
    let (mut depth, mut at) = (0, 0);
    while at < rest.len() {
        if rest[at..].starts_with("/*") {
            depth += 1;
            at += 2;
        } else if rest[at..].starts_with("*/") {
            depth -= 1;
            at += 2;
            if depth == 0 {
                return at;
            }
        } else {
            at += rest[at..].chars().next().map_or(1, char::len_utf8);
        }
    }
    rest.len()
}

/// `r"`, `r#"`, `br"`: how many hashes, and where its text begins.
fn raw_string(rest: &str) -> Option<(usize, usize)> {
    let after = rest.strip_prefix("br").or_else(|| rest.strip_prefix('r'))?;
    let hashes = after.len() - after.trim_start_matches('#').len();
    after[hashes..]
        .starts_with('"')
        .then(|| (hashes, rest.len() - after.len() + hashes + 1))
}

fn end_of_quoted(rest: &str, quote: char) -> usize {
    let mut escaped = false;
    for (at, ch) in rest.char_indices() {
        match ch {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            _ if ch == quote => return at,
            _ => {}
        }
    }
    rest.len()
}

/// `'a'` or `'\n'`, and not the lifetime `'a`.
fn is_a_character(rest: &str) -> bool {
    let mut chars = rest.chars().skip(1);
    match chars.next() {
        Some('\\') => true,
        Some(_) => chars.next() == Some('\''),
        None => false,
    }
}

// --------------------------------------------------------------- the sources

fn src() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn read_source(name: &str) -> String {
    let path = src().join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

/// Every source file under `src/`, by its path within it.
fn sources() -> Vec<(String, String)> {
    fn walk(dir: &Path, prefix: &str, found: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).expect("the source directory") {
            let path = entry.expect("an entry").path();
            let name = path.file_name().and_then(|name| name.to_str());
            let name = format!("{prefix}{}", name.expect("a readable name"));
            if path.is_dir() {
                walk(&path, &format!("{name}/"), found);
            } else if name.ends_with(".rs") {
                let text = std::fs::read_to_string(&path).expect("a source file");
                found.push((name, text));
            }
        }
    }
    let mut found = Vec::new();
    walk(&src(), "", &mut found);
    found.sort();
    found
}
