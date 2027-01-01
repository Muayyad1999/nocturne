//! What the audit trail remembers and the records do not.
//!
//! A record is what it is now: the note on an alert is the last one written,
//! a maintenance window has the end it was given last. Every earlier state
//! was audited when it was written, so where the earlier state is the news —
//! what somebody said before somebody else said something else, the end that
//! had been agreed — it is read from there.

use nocturne_app::AppResult;
use nocturne_app::store::{LogEntry, LogQuery, Store};

use crate::refs::Period;

/// How many entries one page of the trail holds.
const PAGE: u32 = 1_000;
/// How many pages are gone through before the read stops.
const MAX_PAGES: usize = 10;

/// The audit entries of one action, newest first; in the period, or all the
/// trail still has.
pub fn entries(store: &Store, action: &str, period: Option<Period>) -> AppResult<Vec<LogEntry>> {
    let mut found = Vec::new();
    let mut before_id = None;
    for _ in 0..MAX_PAGES {
        let page = store.log_query(&LogQuery {
            stream: Some("audit".into()),
            text: Some(action.to_string()),
            since: period.map(|period| period.since),
            // The store's range includes its end, a period does not.
            until: period.map(|period| period.until - 1),
            before_id,
            limit: Some(PAGE),
            ..LogQuery::default()
        })?;
        let exhausted = (page.len() as u32) < PAGE;
        before_id = page.last().map(|entry| entry.id);
        // The store looks for the words anywhere; an entry whose message
        // merely mentions the action is not one of it.
        found.extend(page.into_iter().filter(|entry| entry.source == action));
        if exhausted {
            break;
        }
    }
    Ok(found)
}

/// The text in backticks, which is how audit messages carry a name.
pub fn quoted(message: &str) -> Option<String> {
    let (_, rest) = message.split_once('`')?;
    // To the last one: a name may hold a backtick of its own.
    let (name, _) = rest.rsplit_once('`')?;
    (!name.is_empty()).then(|| name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_name_is_recovered_from_the_audit_message() {
        assert_eq!(
            quoted("Deleted device `ACC-SW7`").as_deref(),
            Some("ACC-SW7")
        );
        assert_eq!(
            quoted("Saved the maintenance window `the `old` core`").as_deref(),
            Some("the `old` core")
        );
        assert_eq!(quoted("Deleted device").as_deref(), None);
        assert_eq!(quoted("Deleted device ``").as_deref(), None);
    }

    #[test]
    fn an_entry_that_only_mentions_an_action_is_not_one_of_it() {
        let store = Store::in_memory().unwrap();
        let entry = |source: &str, message: &str| LogEntry {
            id: 0,
            ts: 1_000,
            stream: "audit".into(),
            device_id: None,
            severity: None,
            source: source.into(),
            message: message.into(),
            body: None,
        };
        store
            .log_append(&entry("alert.ack", "Acknowledged the alert `x`"))
            .unwrap();
        store
            .log_append(&entry("ops.log.add", "wrote about alert.ack"))
            .unwrap();
        let found = entries(&store, "alert.ack", None).unwrap();
        assert_eq!(
            found
                .iter()
                .map(|entry| entry.source.as_str())
                .collect::<Vec<_>>(),
            ["alert.ack"]
        );
    }

    #[test]
    fn a_trail_longer_than_one_page_is_read_to_its_beginning_and_each_entry_once() {
        let store = Store::in_memory().unwrap();
        for ts in 0..2_500 {
            store
                .log_append(&LogEntry {
                    id: 0,
                    ts,
                    stream: "audit".into(),
                    device_id: None,
                    severity: None,
                    source: "maintenance.save".into(),
                    message: format!("Saved the maintenance window `{ts}`"),
                    body: None,
                })
                .unwrap();
        }
        let times = |period| -> Vec<i64> {
            entries(&store, "maintenance.save", period)
                .unwrap()
                .iter()
                .map(|entry| entry.ts)
                .collect()
        };
        assert_eq!(times(None), (0..2_500).rev().collect::<Vec<_>>());
        // And a period has its first moment, not its last.
        let period = Period {
            since: 10,
            until: 13,
        };
        assert_eq!(times(Some(period)), [12, 11, 10]);
    }
}
