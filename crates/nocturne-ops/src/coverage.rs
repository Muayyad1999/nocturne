//! Whose doing a configuration change was.
//!
//! A backup says that a configuration moved, not who moved it. The change
//! engine writes down, for every device it configures, the version that held
//! what was there before it sent a line (`result.before_version_id`) and the
//! one that holds what it left (`result.after_version_id`). Version ids grow
//! with every configuration the store keeps, so a version later than the
//! first and not later than the second is that change's work — and any other
//! is not, however close in time. Somebody on the console a minute after a
//! change is exactly what a handover is read for, and a rule that goes by
//! the clock hides him behind the change.
//!
//! What cannot be decided is said to be undecided, with the reason. Neither
//! "covered" nor "by hand" is a safe thing to assume.
//!
//! The configuration feature answers the same question on its own page
//! (`config.changes`), from the same versions and more: it knows which one is
//! really a device's first, and whom the device's log names. Where it is there
//! it is asked, so that a handover and that page never tell two stories; what
//! it does not say is worked out here.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Instant;

use nocturne_app::App;
use nocturne_app::store::Store;
use serde::{Deserialize, Serialize};

use crate::configs::ConfigChange;
use crate::refs::{Period, is_false};
use crate::sources::{self, ChangeDetail, ChangeSummary, Gap, Target};

/// How many changes one answer reads whole. A shift in which more of them
/// reached the same devices says "not known" about what is left.
const MAX_LOOKUPS: usize = 60;

/// Two clocks are involved — the change's and the backup's — and both are
/// this process's own, read a moment apart.
const SLACK_MS: i64 = 60_000;

/// The change a version was made by.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MadeBy {
    /// The change's id.
    pub id: String,
    pub title: String,
    /// It was taken back on this device since, so nobody should read its
    /// lines as something that is in force.
    #[serde(default, skip_serializing_if = "is_false")]
    pub undone: bool,
    /// The change is in, and the device would not let go of its dead-man
    /// switch: it takes the change away when it fires. No version stored since
    /// shows that it did; then it would be `undone`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub guard_armed: bool,
    /// Not the change itself, but its dead-man switch: the device has here
    /// again what it had before.
    #[serde(default, skip_serializing_if = "is_false")]
    pub put_back: bool,
}

impl MadeBy {
    /// What became of it on the device, to end a sentence that names it;
    /// empty while it is simply in force.
    pub fn fate(&self) -> &'static str {
        if self.put_back {
            ", whose dead-man switch put back what was there before"
        } else if self.undone {
            ", which was taken back since"
        } else if self.guard_armed {
            ", and its dead-man switch takes it back"
        } else {
            ""
        }
    }
}

/// Who made a version, as far as the records say.
#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    Change(MadeBy),
    /// Every change that could have written it is known, and none did.
    Outside,
    /// It cannot be told, and why.
    Unknown(String),
}

/// A version that moved, and whose doing it was.
#[derive(Clone, Debug, PartialEq)]
pub struct Judged {
    pub change: ConfigChange,
    /// Absent for the first capture of a device: that is nobody's change, and
    /// nobody is asked who made it.
    pub verdict: Option<Verdict>,
    /// Whom the device's own log names for it.
    pub who: Option<String>,
}

impl Judged {
    pub fn made_by(&self) -> Option<&MadeBy> {
        match &self.verdict {
            Some(Verdict::Change(made_by)) => Some(made_by),
            _ => None,
        }
    }

    /// Why it is not known whose doing it was.
    pub fn why(&self) -> Option<&str> {
        match &self.verdict {
            Some(Verdict::Unknown(why)) => Some(why),
            _ => None,
        }
    }
}

/// The list of changes a verdict is reached from.
pub struct Changes<'a> {
    /// Newest first, as `changes.list` answers; the gap when it did not.
    pub listed: Result<&'a [ChangeSummary], &'a Gap>,
    /// More changes exist than were listed.
    pub cut: bool,
}

/// Whose doing each of `moved` was, in the same order. `period` is the one
/// they were read for.
pub async fn judge(
    app: &App,
    moved: Vec<ConfigChange>,
    period: Period,
    changes: &Changes<'_>,
) -> Vec<Judged> {
    let mut told = told(app, &moved, period).await;
    let mut judged: Vec<Judged> = moved
        .into_iter()
        .map(|change| match told.remove(&change.version_id) {
            Some(row) => Judged::told(change, row),
            None => Judged {
                change,
                verdict: None,
                who: None,
            },
        })
        .collect();
    let open: Vec<usize> = judged
        .iter()
        .enumerate()
        .filter(|(_, judged)| judged.verdict.is_none() && !judged.change.first)
        .map(|(index, _)| index)
        .collect();
    let left: Vec<&ConfigChange> = open.iter().map(|index| &judged[*index].change).collect();
    let verdicts = work_out(app, &left, changes).await;
    for (index, verdict) in open.into_iter().zip(verdicts) {
        judged[index].verdict = Some(verdict);
    }
    judged
}

/// What the configuration feature says about these versions, by their ids.
/// Nothing when it is not there or cannot be read: whose doing they were is
/// then worked out here, so nothing is missing from the answer.
async fn told(
    app: &App,
    moved: &[ConfigChange],
    period: Period,
) -> HashMap<i64, sources::ConfigMove> {
    let devices: BTreeSet<&str> = moved
        .iter()
        .map(|change| change.device_id.as_str())
        .collect();
    if devices.is_empty() {
        return HashMap::new();
    }
    let devices: Vec<&str> = devices.into_iter().collect();
    match sources::config_moves(app, period, &devices).await {
        Ok(rows) => rows.into_iter().map(|row| (row.version_id, row)).collect(),
        Err(gap) => {
            if gap.reason != sources::Reason::NotInstalled {
                tracing::warn!(why = %gap.message, "configuration changes are judged without the configuration feature");
            }
            HashMap::new()
        }
    }
}

impl Judged {
    fn told(mut change: ConfigChange, row: sources::ConfigMove) -> Judged {
        // Counted as its own page counts them.
        if let (Some(added), Some(removed)) = (row.added, row.removed) {
            change.lines_added = Some(added);
            change.lines_removed = Some(removed);
        }
        change.first = row.first;
        let verdict = if row.first {
            None
        } else if let Some(by) = row.change {
            Some(Verdict::Change(MadeBy {
                title: by.title.unwrap_or_else(|| "a change of ours".into()),
                // The state of the whole change: one that reached some of its
                // devices only is still in force on those.
                undone: by.state.as_deref() == Some("rolled_back"),
                guard_armed: false,
                id: by.id,
            }))
        } else if row.by_hand {
            Some(Verdict::Outside)
        } else {
            row.why.map(Verdict::Unknown)
        };
        Judged {
            change,
            verdict,
            who: row.who,
        }
    }
}

/// Who made each of `moved`, from the changes and what they wrote down.
async fn work_out(app: &App, moved: &[&ConfigChange], changes: &Changes<'_>) -> Vec<Verdict> {
    let listed = match changes.listed {
        Ok(listed) => listed,
        Err(_) => {
            return moved
                .iter()
                .map(|_| Verdict::Unknown("the list of changes could not be read".into()))
                .collect();
        }
    };
    let put_back = |device_id: &str, before, after| put_back(app.store(), device_id, before, after);
    let deadline = Instant::now() + sources::BUDGET;
    let mut read: BTreeMap<String, Option<ChangeDetail>> = BTreeMap::new();
    let mut verdicts = Vec::with_capacity(moved.len());
    for version in moved {
        let mut undecided: Option<String> = None;
        let mut details: Vec<&str> = Vec::new();
        for change in listed
            .iter()
            .filter(|change| may_have_made(change, version))
        {
            if !read.contains_key(&change.id) {
                if read.len() >= MAX_LOOKUPS || Instant::now() >= deadline {
                    undecided = Some("too many changes reached this device to look through".into());
                    break;
                }
                let detail = sources::change(app, &change.id).await.ok().flatten();
                read.insert(change.id.clone(), detail);
            }
            if read[&change.id].is_none() {
                undecided = Some(format!("the change “{}” could not be read", change.title));
            }
            details.push(&change.id);
        }
        let details: Vec<&ChangeDetail> = details
            .iter()
            .filter_map(|id| read.get(*id).and_then(Option::as_ref))
            .collect();
        // The list is by when a change was made, and the one that is missing
        // may have been made long ago and applied a minute before.
        if changes.cut {
            undecided.get_or_insert_with(|| {
                format!(
                    "only the newest {} changes were looked through",
                    listed.len()
                )
            });
        }
        verdicts.push(decide(version, &details, undecided, &put_back));
    }
    verdicts
}

/// Whether a change could have written this version at all: it reached the
/// device (or does not say which ones it reached), it existed by the time the
/// version was stored, and it was not over before the version before it.
fn may_have_made(change: &ChangeSummary, version: &ConfigChange) -> bool {
    change.was_executed()
        && change
            .devices()
            .is_none_or(|devices| devices.contains(&version.device_id))
        && change.created_at <= version.at.saturating_add(SLACK_MS)
        && version
            .previous_at
            .is_none_or(|previous| change.updated_at >= previous.saturating_sub(SLACK_MS))
}

/// The state of a target whose dead-man switch was left armed. The change
/// engine writes it when it gives up on the device, which is before the switch
/// fires, and hears nothing of what came of it.
const GUARD: &str = "guard_fired";

/// The version in which a device has again what version `before` held, when
/// that is the first one after `after`: what a dead-man switch leaves that
/// fired. `None` as long as nothing was stored since, or something else was.
fn put_back(store: &Store, device_id: &str, before: i64, after: i64) -> Option<i64> {
    let versions = store.config_versions(device_id, Some("running")).ok()?;
    let was = versions.iter().find(|version| version.id == before)?;
    versions
        .iter()
        .filter(|version| version.id > after)
        .min_by_key(|version| version.id)
        .filter(|next| next.sha256 == was.sha256)
        .map(|next| next.id)
}

/// The verdict on one version, from the changes that were read. `undecided`
/// is what could not be read; it only matters when nothing else settles it.
/// `put_back` is [`put_back`].
fn decide(
    version: &ConfigChange,
    changes: &[&ChangeDetail],
    undecided: Option<String>,
    put_back: &dyn Fn(&str, i64, i64) -> Option<i64>,
) -> Verdict {
    let results = |wanted: &str| -> Vec<(&ChangeDetail, &Target)> {
        changes
            .iter()
            .flat_map(|change| change.targets.iter().map(move |target| (*change, target)))
            .filter(|(_, target)| target.device_id == wanted)
            .filter(|(_, target)| {
                target
                    .result
                    .as_ref()
                    .is_some_and(sources::TargetResult::touched_device)
            })
            .collect()
    };
    let mut unsettled: BTreeSet<String> = undecided.into_iter().collect();
    for (change, target) in results(&version.device_id) {
        let Some(result) = &target.result else {
            continue;
        };
        match (result.before_version_id, result.after_version_id) {
            (Some(before), Some(after)) => {
                let back = (result.state == GUARD)
                    .then(|| put_back(&version.device_id, before, after))
                    .flatten();
                // What its dead-man switch brought back is its work too, and
                // nobody typed it.
                if (before < version.version_id && version.version_id <= after)
                    || back == Some(version.version_id)
                {
                    return Verdict::Change(MadeBy {
                        id: change.id.clone(),
                        title: change.title.clone(),
                        // Only this says that the device has back what it
                        // had. One that failed, or whose way back failed too,
                        // has left its lines there, and "it was taken back"
                        // would send whoever reads it away from them.
                        put_back: back == Some(version.version_id),
                        undone: result.state == "rolled_back"
                            || back.is_some_and(|back| back != version.version_id),
                        guard_armed: result.state == GUARD && back.is_none(),
                    });
                }
                // The reload may bring back something else than was there
                // before: what was last saved on the device.
                if result.state == GUARD
                    && version.version_id > after
                    && version
                        .previous_version_id
                        .is_none_or(|previous| previous <= after)
                {
                    unsettled.insert(format!(
                        "the dead-man switch of the change “{}” was left armed and may have put it back",
                        change.title
                    ));
                }
            }
            (None, Some(after)) if version.version_id <= after => {
                unsettled.insert(format!(
                    "the change “{}” did not write down what was there before it",
                    change.title
                ));
            }
            (None, Some(_)) => {}
            (before, None) => {
                // Only the first version after the change's own "before" can
                // hold what it left; a later one replaced that already.
                // Without a "before", the first one after it was done.
                let first_after = match before {
                    Some(before) => {
                        before < version.version_id
                            && version
                                .previous_version_id
                                .is_none_or(|previous| previous <= before)
                    }
                    None => result
                        .finished()
                        .zip(version.previous_at)
                        .is_none_or(|(finished, previous)| previous <= finished),
                };
                let while_at_work = result
                    .started()
                    .is_some_and(|started| version.at.saturating_add(SLACK_MS) >= started)
                    && result
                        .finished()
                        .is_none_or(|finished| version.at <= finished.saturating_add(SLACK_MS));
                if !first_after {
                    continue;
                }
                if result.state == "rolled_back" && !while_at_work {
                    // It put back what was there and checked that. What came
                    // afterwards is not its work.
                    continue;
                }
                unsettled.insert(if while_at_work && result.state != "applied" {
                    format!(
                        "it was captured while the change “{}” was at work",
                        change.title
                    )
                } else {
                    format!(
                        "the change “{}” did not write down what it left",
                        change.title
                    )
                });
            }
        }
    }
    match unsettled.into_iter().next() {
        Some(why) => Verdict::Unknown(why),
        None => Verdict::Outside,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};

    fn version(id: i64, previous: i64, at: i64) -> ConfigChange {
        ConfigChange {
            device_id: "d1".into(),
            version_id: id,
            previous_version_id: Some(previous),
            previous_at: Some(at - 3_600_000),
            at,
            lines_added: Some(1),
            lines_removed: Some(0),
            lines: 40,
            source: "scheduled".into(),
            note: String::new(),
            first: false,
        }
    }

    fn change(title: &str, result: Value) -> ChangeDetail {
        serde_json::from_value(json!({
            "id": format!("id of {title}"), "title": title, "state": "applied",
            "created_at": 1_000_000, "updated_at": 2_000_000,
            "targets": [{"device_id": "d1", "result": result}],
        }))
        .unwrap()
    }

    fn verdict(version: &ConfigChange, change: &ChangeDetail) -> Verdict {
        decide(version, &[change], None, &|_, _, _| None)
    }

    #[test]
    fn a_version_between_what_a_change_found_and_what_it_left_is_its_work() {
        let shut = change(
            "Shut Gi0/3",
            json!({"state": "applied", "before_version_id": 10, "after_version_id": 12,
                   "started_at": 1_500_000, "finished_at": 1_600_000}),
        );
        for id in [11, 12] {
            assert_eq!(
                verdict(&version(id, id - 1, 1_600_000), &shut),
                Verdict::Change(MadeBy {
                    id: "id of Shut Gi0/3".into(),
                    title: "Shut Gi0/3".into(),
                    ..MadeBy::default()
                }),
                "version {id}"
            );
        }
    }

    #[test]
    fn a_hand_on_the_console_a_minute_later_is_not_covered_by_the_change_before_it() {
        let shut = change(
            "Shut Gi0/3",
            json!({"state": "applied", "before_version_id": 10, "after_version_id": 12,
                   "started_at": 1_500_000, "finished_at": 1_600_000}),
        );
        // The version after the change's own, ten seconds later.
        assert_eq!(
            verdict(&version(13, 12, 1_610_000), &shut),
            Verdict::Outside
        );
        // And what the change found on the device before it sent anything:
        // its own backup stored it, somebody else had made it.
        assert_eq!(verdict(&version(10, 9, 1_500_000), &shut), Verdict::Outside);
    }

    #[test]
    fn what_a_change_left_on_one_device_does_not_cover_a_hand_on_another() {
        // Version ids count through all devices. d2 took long, so its two ends
        // lie around what somebody typed on d1 after the change was done there.
        let both: ChangeDetail = serde_json::from_value(json!({
            "id": "c", "title": "Add VLAN 20", "state": "applied",
            "created_at": 1_000_000, "updated_at": 2_000_000,
            "targets": [
                {"device_id": "d1", "result":
                    {"state": "applied", "before_version_id": 10, "after_version_id": 12}},
                {"device_id": "d2", "result":
                    {"state": "applied", "before_version_id": 11, "after_version_id": 15}},
            ],
        }))
        .unwrap();
        assert!(matches!(
            verdict(&version(12, 10, 1_600_000), &both),
            Verdict::Change(_)
        ));
        assert_eq!(
            verdict(&version(14, 12, 1_610_000), &both),
            Verdict::Outside
        );
    }

    #[test]
    fn a_change_that_was_taken_back_is_named_and_not_called_in_force() {
        let undone = change(
            "Shut Gi0/3",
            json!({"state": "rolled_back", "before_version_id": 10, "after_version_id": 12}),
        );
        assert_eq!(
            verdict(&version(12, 10, 1_600_000), &undone),
            Verdict::Change(MadeBy {
                id: "id of Shut Gi0/3".into(),
                title: "Shut Gi0/3".into(),
                undone: true,
                ..MadeBy::default()
            })
        );
    }

    #[test]
    fn a_change_whose_way_back_failed_is_not_called_taken_back() {
        for (state, taken_back) in [
            ("rolled_back", true),
            ("guard_fired", false),
            ("rollback_failed", false),
            ("left_as_is", false),
            ("failed", false),
            ("applying", false),
        ] {
            let stuck = change(
                "Shut Gi0/3",
                json!({"state": state, "before_version_id": 10, "after_version_id": 12}),
            );
            let Verdict::Change(made_by) = verdict(&version(12, 10, 1_600_000), &stuck) else {
                panic!("{state}: the version is that change's work");
            };
            assert_eq!(made_by.undone, taken_back, "{state}");
        }
    }

    #[test]
    fn what_a_dead_man_switch_brings_back_is_not_called_a_hand_on_the_console() {
        // The change passed its checks, its switch could not be cancelled, and
        // the device reloads over it some minutes later.
        let left = change(
            "Shut Gi0/3",
            json!({"state": "guard_fired", "before_version_id": 10, "after_version_id": 12,
                   "started_at": 1_500_000, "finished_at": 1_600_000}),
        );
        let Verdict::Change(made_by) = verdict(&version(12, 10, 1_600_000), &left) else {
            panic!("the version is that change's work");
        };
        assert!(made_by.guard_armed && !made_by.undone, "{made_by:?}");
        assert_eq!(made_by.fate(), ", and its dead-man switch takes it back");
        assert_eq!(
            verdict(&version(13, 12, 5_000_000), &left),
            // Something else than was there before is running: what the reload
            // brought back may be what was saved on the device last.
            Verdict::Unknown(
                "the dead-man switch of the change “Shut Gi0/3” was left armed and may have put it back"
                    .into()
            )
        );
        // The one after that has nothing to do with it any more.
        assert_eq!(
            verdict(&version(14, 13, 9_000_000), &left),
            Verdict::Outside
        );
    }

    #[test]
    fn a_change_that_skipped_the_device_made_nothing_on_it() {
        let skipped = change(
            "Shut Gi0/3",
            json!({"state": "skipped", "before_version_id": 10, "after_version_id": 12}),
        );
        assert_eq!(
            verdict(&version(12, 10, 1_600_000), &skipped),
            Verdict::Outside
        );
    }

    #[test]
    fn a_change_that_did_not_write_down_what_it_left_leaves_it_open() {
        let silent = change(
            "Shut Gi0/3",
            json!({"state": "applied", "before_version_id": 10, "after_version_id": null,
                   "started_at": 1_500_000, "finished_at": 1_600_000}),
        );
        assert_eq!(
            verdict(&version(11, 10, 5_000_000), &silent),
            Verdict::Unknown("the change “Shut Gi0/3” did not write down what it left".into())
        );
        // The version after that one has nothing to do with it any more.
        assert_eq!(
            verdict(&version(12, 11, 6_000_000), &silent),
            Verdict::Outside
        );
    }

    #[test]
    fn a_change_that_wrote_down_nothing_leaves_open_what_was_captured_first_after_it() {
        let old = change(
            "Shut Gi0/3",
            json!({"state": "applied", "before_version_id": null, "after_version_id": null,
                   "started_at": 1_500_000, "finished_at": 1_600_000}),
        );
        let captured = |at: i64, previous_at: i64| {
            let mut version = version(12, 11, at);
            version.previous_at = Some(previous_at);
            verdict(&version, &old)
        };
        let open =
            Verdict::Unknown("the change “Shut Gi0/3” did not write down what it left".into());
        assert_eq!(captured(1_700_000, 1_400_000), open);
        // The capture before it fell into the change, so what the change did
        // after that is in this one too.
        assert_eq!(captured(1_700_000, 1_550_000), open);
        // The one before it was taken when the change was done.
        assert_eq!(captured(1_900_000, 1_650_000), Verdict::Outside);
    }

    #[test]
    fn a_change_that_put_everything_back_does_not_answer_for_what_came_later() {
        let reverted = change(
            "Shut Gi0/3",
            json!({"state": "rolled_back", "before_version_id": 10, "after_version_id": null,
                   "started_at": 1_500_000, "finished_at": 1_600_000}),
        );
        assert_eq!(
            verdict(&version(11, 10, 5_000_000), &reverted),
            Verdict::Outside
        );
        // A backup that ran in the middle of it saw something in between.
        assert_eq!(
            verdict(&version(11, 10, 1_550_000), &reverted),
            Verdict::Unknown("it was captured while the change “Shut Gi0/3” was at work".into())
        );
    }

    #[test]
    fn what_could_not_be_read_only_matters_when_nothing_else_settles_it() {
        let shut = change(
            "Shut Gi0/3",
            json!({"state": "applied", "before_version_id": 10, "after_version_id": 12}),
        );
        let unread = "the change “X” could not be read".to_string();
        assert!(matches!(
            decide(
                &version(12, 10, 1),
                &[&shut],
                Some(unread.clone()),
                &|_, _, _| None
            ),
            Verdict::Change(_)
        ));
        assert_eq!(
            decide(
                &version(13, 12, 1),
                &[&shut],
                Some(unread.clone()),
                &|_, _, _| None
            ),
            Verdict::Unknown(unread)
        );
    }

    #[test]
    fn only_a_change_that_was_there_and_reached_the_device_is_asked() {
        let summary = |fields: Value| -> ChangeSummary {
            let mut row = json!({"id": "c", "title": "t", "state": "applied",
                                 "created_at": 10_000_000, "updated_at": 11_000_000,
                                 "devices": [{"device_id": "d1"}]});
            for (key, value) in fields.as_object().unwrap() {
                row[key] = value.clone();
            }
            serde_json::from_value(row).unwrap()
        };
        // Stored at 12 000 s, the version before it an hour earlier.
        let version = version(12, 10, 12_000_000);
        assert!(may_have_made(&summary(json!({})), &version));
        assert!(!may_have_made(
            &summary(json!({"state": "planned"})),
            &version
        ));
        assert!(!may_have_made(
            &summary(json!({"devices": [{"device_id": "d2"}]})),
            &version
        ));
        assert!(!may_have_made(
            &summary(json!({"created_at": 13_000_000, "updated_at": 14_000_000})),
            &version
        ));
        assert!(
            !may_have_made(
                &summary(json!({"created_at": 1_000_000, "updated_at": 2_000_000})),
                &version
            ),
            "over before the version before this one was stored"
        );
        // A list that does not say which devices a change reached rules
        // nothing out.
        assert!(may_have_made(&summary(json!({"devices": null})), &version));
    }
}
