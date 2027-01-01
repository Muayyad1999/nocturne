//! The detections decided from the audit trail: `unredacted_config_views`,
//! `unredacted_terminal_views`, `secrets_changed` and `failed_unlocks`.
//!
//! The trail has no actor. Nocturne has one operator identity per instance,
//! so none of these can say who — only what was done, how often, and which
//! audit entries say so.

use std::collections::HashMap;

use serde_json::{Value, json};

use nocturne_app::App;
use nocturne_app::store::{LogEntry, LogQuery};

use super::compact;
use crate::DetectState;
use crate::catalogue::{
    FAILED_UNLOCKS, SECRETS_CHANGED, UNREDACTED_CONFIG_VIEWS, UNREDACTED_TERMINAL_VIEWS,
};
use crate::hits;
use crate::model::{Finding, Hit, Severity};
use crate::settings::{Settings, Threshold};
use crate::sources::Gap;

pub const VIEW_UNREDACTED: &str = "config.view_unredacted";
/// A terminal's scrollback or a session log read with its secrets showing
/// (`nocturne-terminal/src/api.rs`, `snapshot`; `src/logs.rs`, `read`).
pub const TERMINAL_VIEW_UNREDACTED: &str = "terminal.view_unredacted";
pub const CREDENTIAL_SAVE: &str = "credential.save";
pub const CREDENTIAL_DELETE: &str = "credential.delete";
pub const VAULT_SET_PASSWORD: &str = "vault.set_password";
pub const VAULT_WRONG_PASSWORD: &str = "vault.wrong_password";
pub const SERVER_TOKEN_REFUSED: &str = "server.token_refused";

/// The audit actions any of these detections reads.
pub fn is_watched(action: &str) -> bool {
    matches!(
        action,
        VIEW_UNREDACTED
            | TERMINAL_VIEW_UNREDACTED
            | CREDENTIAL_SAVE
            | CREDENTIAL_DELETE
            | VAULT_SET_PASSWORD
            | VAULT_WRONG_PASSWORD
            | SERVER_TOKEN_REFUSED
    )
}

const TRAIL: &str = "the audit trail";
const NO_USERS: &str = "Nocturne has one operator identity, not users, so this cannot say who.";
/// The most audit entries one window is read as. A window with more of one
/// action than this is over any threshold many times already.
const WINDOW_CAP: u32 = 5_000;
/// How many entry ids a hit names. The count is exact either way.
const NAMED: usize = 50;

/// How many times that is read of the views, of which one look at a run over
/// the whole network writes thousands.
const PAGES: usize = 10;

/// The entries of one action in a window, oldest first.
fn entries(app: &App, action: &str, since: i64, until: i64) -> Result<Vec<LogEntry>, Gap> {
    let (mut entries, _) = page(app, action, since, until, None)?;
    entries.reverse();
    Ok(entries)
}

/// The same, as far back as [`PAGES`] go.
fn many_entries(app: &App, action: &str, since: i64, until: i64) -> Result<Vec<LogEntry>, Gap> {
    let mut entries = Vec::new();
    let mut before = None;
    for _ in 0..PAGES {
        let (more, last) = page(app, action, since, until, before)?;
        entries.extend(more);
        before = last;
        if before.is_none() {
            break;
        }
    }
    entries.reverse();
    Ok(entries)
}

/// One page of them, newest first, and where the next one begins.
fn page(
    app: &App,
    action: &str,
    since: i64,
    until: i64,
    before_id: Option<i64>,
) -> Result<(Vec<LogEntry>, Option<i64>), Gap> {
    let read = app
        .store()
        .log_query(&LogQuery {
            stream: Some("audit".into()),
            since: Some(since),
            until: Some(until),
            // The store matches a substring of the action; the exact action
            // is checked below.
            text: Some(action.to_string()),
            limit: Some(WINDOW_CAP),
            before_id,
            ..LogQuery::default()
        })
        .map_err(|err| Gap::failed(TRAIL, err.message))?;
    let next = (read.len() == WINDOW_CAP as usize)
        .then(|| read.last().map(|entry| entry.id))
        .flatten();
    let entries = read.into_iter().filter(|entry| entry.source == action);
    Ok((entries.collect(), next))
}

/// The newest audit entry an earlier hit already counted.
///
/// A threshold that has been reported starts again from nothing: the sixth
/// view after a hit on the fifth is the first of the next five, not another
/// hit. This is read from the stored hits rather than remembered, so a
/// restart does not report the same entries twice. With `what`, only a hit
/// of that kind is a mark, however many of the other kind are newer. Hits of
/// one kind are recorded in the order their entries were judged, so the
/// newest has counted furthest.
fn already_counted(app: &App, detection: &str, what: Option<&str>, since: i64) -> Result<i64, Gap> {
    let through = |hit: &Hit| hit.evidence["through_audit_id"].as_i64();
    let newest = hits::newest(app, detection, since, |hit| {
        what.is_none_or(|what| hit.evidence["what"] == what) && through(hit).is_some()
    })
    .map_err(|err| Gap::failed("the stored hits", err.message))?;
    Ok(newest.as_ref().and_then(through).unwrap_or(0))
}

fn ids(entries: &[&LogEntry]) -> Vec<i64> {
    // The newest are the ones that tipped it over.
    entries
        .iter()
        .rev()
        .take(NAMED)
        .map(|entry| entry.id)
        .collect()
}

/// How long the entries about one automation run are one look at it. Opening a
/// run writes one for each device whose secrets it shows, and the page asks
/// for the run and for its comparison.
const ONE_LOOK_MS: i64 = 60_000;

/// The automation run an entry is about, if it is about one.
fn run_of(view: &LogEntry) -> Option<&str> {
    view.body.as_ref()?["run_id"].as_str()
}

/// `views`, oldest first, as the looks they were: the entries that name the
/// same run within a minute of the first are one, every other is its own.
fn looks(views: &[LogEntry]) -> Vec<Vec<&LogEntry>> {
    let mut looks: Vec<Vec<&LogEntry>> = Vec::new();
    let mut open: HashMap<&str, usize> = HashMap::new();
    for view in views {
        let run = run_of(view);
        if let Some(look) = run.and_then(|run| open.get(run)).copied()
            && view.ts - looks[look][0].ts < ONE_LOOK_MS
        {
            looks[look].push(view);
            continue;
        }
        if let Some(run) = run {
            open.insert(run, looks.len());
        }
        looks.push(vec![view]);
    }
    looks
}

/// `unredacted_config_views` and `unredacted_terminal_views`: `<n>
/// unredacted configuration views in <m> minutes`, or terminal views. Both
/// are held to the one threshold setting, and counted apart.
pub fn unredacted_views(
    app: &App,
    settings: &Settings,
    entry: &LogEntry,
) -> Result<Option<Finding>, Gap> {
    let (detection, action, viewed, recorded) = match entry.source.as_str() {
        VIEW_UNREDACTED => (
            UNREDACTED_CONFIG_VIEWS,
            VIEW_UNREDACTED,
            "configuration",
            "every view of a configuration with its secrets showing is recorded",
        ),
        TERMINAL_VIEW_UNREDACTED => (
            UNREDACTED_TERMINAL_VIEWS,
            TERMINAL_VIEW_UNREDACTED,
            "terminal",
            "every read of a terminal's output or of a session log with its secrets showing is recorded",
        ),
        _ => return Ok(None),
    };
    // The entries after the first change nothing of how many looks there were,
    // and a run over the whole network writes thousands at once: each of them
    // would read all the others.
    let state = app.state::<DetectState>();
    if run_of(entry).is_some_and(|run| state.in_a_look_already_judged(run, entry.ts)) {
        return Ok(None);
    }
    let threshold = settings.unredacted_views;
    let since = entry.ts - threshold.window_ms();
    let counted = already_counted(app, detection, None, since)?;
    // From a little earlier, to see where a look that reaches into the window
    // began. One that began before the window, or that an earlier hit counted
    // by its first entry, is not new for the entries that came after.
    let views = many_entries(app, action, since - ONE_LOOK_MS, entry.ts)?;
    let looks = looks(&views);
    if let Some(run) = run_of(entry)
        && let Some(look) = looks.iter().rfind(|look| run_of(look[0]) == Some(run))
    {
        state.judged_look(run, look[0].ts + ONE_LOOK_MS);
    }
    let fresh: Vec<Vec<&LogEntry>> = looks
        .into_iter()
        .filter(|look| look[0].id > counted && look[0].ts >= since)
        .collect();
    let count = fresh.len();
    if (count as u64) < u64::from(threshold.count) {
        return Ok(None);
    }
    // One entry says what was looked at; the others of a look only on which
    // device.
    let firsts: Vec<&LogEntry> = fresh.iter().map(|look| look[0]).collect();
    let mut devices: Vec<&str> = fresh
        .iter()
        .flatten()
        .filter_map(|view| view.device_id.as_deref())
        .collect();
    devices.sort_unstable();
    devices.dedup();
    devices.truncate(NAMED);
    Ok(Some(Finding {
        place: None,
        detection,
        at: entry.ts,
        // It is about the reader, not about any one device.
        device_id: None,
        severity: Severity::Medium,
        title: format!(
            "{count} unredacted {viewed} views in {} minutes",
            threshold.window_min
        ),
        evidence: json!({
            "decided_from": "audit",
            "action": action,
            "count": count,
            "window_min": threshold.window_min,
            "audit_entry_ids": ids(&firsts),
            "through_audit_id": fresh.iter().flatten().map(|view| view.id).max(),
            "device_ids": devices,
            "who": NO_USERS,
        }),
        key: "views".into(),
        detail: format!("Decided from the audit trail: {recorded}. {NO_USERS}"),
    }))
}

/// `secrets_changed`: a credential was saved or deleted, or the master
/// password was set, changed or removed.
pub fn secrets_changed(entry: &LogEntry) -> Option<Finding> {
    let (title, severity, key) = match entry.source.as_str() {
        // Which credential is in the audit entry the evidence names.
        CREDENTIAL_SAVE => {
            let body = entry.body.as_ref();
            let wrote = |part: &str| {
                body.and_then(|body| body[part].as_array())
                    .is_some_and(|names| !names.is_empty())
            };
            match body.and_then(|body| body["change"].as_str()) {
                // Somebody setting the application up. It is in the audit
                // trail; it is not something to be told about. Before this
                // was told apart every first device anybody added came with
                // an alert.
                Some("created") => return None,
                Some("updated")
                    if wrote("secrets_replaced")
                        || wrote("secrets_removed")
                        || wrote("secrets_added") =>
                {
                    (
                        "The secrets of a stored credential were changed".to_string(),
                        Severity::Info,
                        "credential_saved",
                    )
                }
                // A name, a user or a note was edited: no secret moved.
                Some("updated") => return None,
                // An entry that does not say what the save was (written by
                // a version before it did) is not guessed at.
                _ => return None,
            }
        }
        CREDENTIAL_DELETE => (
            "A credential was deleted".to_string(),
            Severity::Info,
            "credential_deleted",
        ),
        VAULT_SET_PASSWORD => {
            let change = entry
                .body
                .as_ref()
                .and_then(|body| body["change"].as_str())
                .unwrap_or_default();
            // A key of its own for each: the alert list keeps an open
            // alert's title and announces it once, so a removal raised under
            // the key of an open "was set" alert would read "was set" and
            // reach nobody.
            match change {
                // Without it the key file holds the vault key in the clear:
                // the one change here that weakens something.
                "removed" => (
                    "The vault's master password was removed".to_string(),
                    Severity::High,
                    "master_password_removed",
                ),
                "changed" => (
                    "The vault's master password was changed".to_string(),
                    Severity::Info,
                    "master_password_changed",
                ),
                "set" => (
                    "The vault's master password was set".to_string(),
                    Severity::Info,
                    "master_password_set",
                ),
                // Asked to remove a password that was not there: nothing
                // about the vault's secrets changed.
                "unchanged" => return None,
                // An entry that does not say which is not turned into one
                // of the three.
                _ => (
                    "The vault's master password was set, changed or removed".to_string(),
                    Severity::Info,
                    "master_password",
                ),
            }
        }
        _ => return None,
    };
    Some(Finding {
        place: None,
        detection: SECRETS_CHANGED,
        at: entry.ts,
        device_id: None,
        severity,
        title,
        evidence: json!({
            "decided_from": "audit",
            "action": entry.source,
            "audit_entry_id": entry.id,
            "who": NO_USERS,
        }),
        key: key.into(),
        detail: format!("Decided from the audit trail. {NO_USERS}"),
    })
}

/// How many attempts one audit entry stands for.
fn attempts(entry: &LogEntry) -> u64 {
    match entry.source.as_str() {
        VAULT_WRONG_PASSWORD => 1,
        // The server folds a minute of refused requests into one entry.
        // Only the ones that tried a token are guesses.
        SERVER_TOKEN_REFUSED => entry
            .body
            .as_ref()
            .and_then(|body| body["bad_token"].as_u64())
            .unwrap_or(0),
        _ => 0,
    }
}

/// `failed_unlocks`: repeated wrong vault passwords, or repeated requests to
/// the server with a wrong token. The two are counted apart: five of one and
/// none of the other is a finding, two of each is not.
pub fn failed_unlocks(
    app: &App,
    settings: &Settings,
    entry: &LogEntry,
) -> Result<Option<Finding>, Gap> {
    let (what, action) = match entry.source.as_str() {
        VAULT_WRONG_PASSWORD => ("vault", VAULT_WRONG_PASSWORD),
        SERVER_TOKEN_REFUSED => ("server", SERVER_TOKEN_REFUSED),
        _ => return Ok(None),
    };
    let threshold: Threshold = settings.failed_unlocks;
    let since = entry.ts - threshold.window_ms();
    let counted = already_counted(app, FAILED_UNLOCKS, Some(what), since)?;
    let refused = entries(app, action, since, entry.ts)?;
    let fresh: Vec<&LogEntry> = refused
        .iter()
        .filter(|refusal| refusal.id > counted && attempts(refusal) > 0)
        .collect();
    let count: u64 = fresh.iter().map(|refusal| attempts(refusal)).sum();
    if count < u64::from(threshold.count) {
        return Ok(None);
    }
    let (title, detail) = match what {
        "vault" => (
            format!(
                "{count} wrong vault passwords in {} minutes",
                threshold.window_min
            ),
            "Decided from the audit trail: every wrong master password is recorded, never the password that was tried.",
        ),
        _ => (
            format!(
                "{count} requests to the server with a wrong access token in {} minutes",
                threshold.window_min
            ),
            "Decided from the audit trail: the server records the requests it refused, a minute at a time, never the token that was tried.",
        ),
    };
    // Where the requests came from, when the server said so. Behind a
    // reverse proxy this is the proxy.
    let mut from: Vec<&str> = fresh
        .iter()
        .filter_map(|refusal| refusal.body.as_ref())
        .filter_map(|body| body["from"].as_array())
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    from.sort_unstable();
    from.dedup();
    Ok(Some(Finding {
        place: None,
        detection: FAILED_UNLOCKS,
        at: entry.ts,
        device_id: None,
        severity: Severity::High,
        title,
        evidence: compact(json!({
            "decided_from": "audit",
            "what": what,
            "action": action,
            "count": count,
            "window_min": threshold.window_min,
            "audit_entry_ids": ids(&fresh),
            "through_audit_id": fresh.last().map(|refusal| refusal.id),
            "from": (!from.is_empty()).then_some(from),
        })),
        key: what.into(),
        detail: detail.into(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(action: &str, body: Option<Value>) -> LogEntry {
        LogEntry {
            id: 7,
            ts: 1_763_000_000_000,
            stream: "audit".into(),
            device_id: None,
            severity: Some(6),
            source: action.into(),
            message: "…".into(),
            body,
        }
    }

    #[test]
    fn a_save_is_a_hit_only_when_it_says_a_stored_credentials_secret_moved() {
        let save = |body: Option<Value>| secrets_changed(&entry(CREDENTIAL_SAVE, body));
        let said = |change: &str, added: &[&str], replaced: &[&str], removed: &[&str]| {
            Some(json!({
                "change": change, "secrets_added": added,
                "secrets_replaced": replaced, "secrets_removed": removed,
            }))
        };
        for moved in [
            said("updated", &[], &["password"], &[]),
            said("updated", &["enable"], &[], &[]),
            said("updated", &[], &[], &["snmp_community"]),
        ] {
            let finding = save(moved.clone()).unwrap_or_else(|| panic!("{moved:?} is a hit"));
            assert_eq!(
                finding.title,
                "The secrets of a stored credential were changed"
            );
            assert_eq!(finding.severity, Severity::Info);
        }
        // A new credential, an edit that moved no secret, and an entry from
        // before the trail said which it was: none is guessed into a hit.
        for quiet in [
            said("created", &["password"], &[], &[]),
            said("updated", &[], &[], &[]),
            Some(json!({"change": "updated"})),
            Some(json!({})),
            None,
        ] {
            assert!(save(quiet.clone()).is_none(), "{quiet:?} is not a hit");
        }
    }

    #[test]
    fn only_a_removed_master_password_is_more_than_information() {
        for (change, severity, word, key) in [
            ("set", Severity::Info, "was set", "master_password_set"),
            (
                "changed",
                Severity::Info,
                "was changed",
                "master_password_changed",
            ),
            (
                "removed",
                Severity::High,
                "was removed",
                "master_password_removed",
            ),
        ] {
            let finding =
                secrets_changed(&entry(VAULT_SET_PASSWORD, Some(json!({"change": change}))))
                    .unwrap();
            assert_eq!(finding.severity, severity, "{change}");
            assert!(finding.title.ends_with(word), "{}", finding.title);
            // Each its own alert, so none is shown under another's title.
            assert_eq!(finding.key, key);
        }
    }

    #[test]
    fn removing_a_master_password_that_was_not_there_changed_no_secret() {
        assert_eq!(
            secrets_changed(&entry(
                VAULT_SET_PASSWORD,
                Some(json!({"change": "unchanged"}))
            )),
            None
        );
    }

    #[test]
    fn an_entry_that_does_not_say_what_happened_to_the_password_is_not_guessed_at() {
        let finding = secrets_changed(&entry(VAULT_SET_PASSWORD, None)).unwrap();
        assert_eq!(finding.severity, Severity::Info);
        assert_eq!(
            finding.title,
            "The vault's master password was set, changed or removed"
        );
    }

    #[test]
    fn a_request_with_no_token_is_not_a_guess() {
        let refused = entry(
            SERVER_TOKEN_REFUSED,
            Some(json!({"count": 9, "bad_token": 2, "missing_token": 7})),
        );
        assert_eq!(attempts(&refused), 2);
        assert_eq!(attempts(&entry(VAULT_WRONG_PASSWORD, None)), 1);
        assert_eq!(attempts(&entry(SERVER_TOKEN_REFUSED, None)), 0);
        assert_eq!(attempts(&entry("credential.save", None)), 0);
    }
}
