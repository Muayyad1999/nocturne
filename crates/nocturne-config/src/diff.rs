//! Comparing configurations: two versions of a device, what a device runs
//! against what it has saved, or two devices.

use std::collections::HashMap;

use nocturne_app::{App, AppError, AppResult, Router};
use nocturne_drivers::hier::{self, TextDiff};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::outline::Outline;
use crate::own::{self, Identity, Own};
use crate::redact::{self, Redaction};
use crate::scope::{self, Target};
use crate::versions::{self, ConfigVersion, Kind};
use crate::{blocking, coverage};

/// How much of a diff falls into one configuration section.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SectionChange {
    /// The section, outermost line first (`["router bgp 65001", "address-family ipv4"]`).
    /// Empty for lines at the top level of the configuration.
    pub path: Vec<String>,
    pub added: usize,
    pub removed: usize,
}

#[derive(Debug, Serialize)]
pub struct DiffResult {
    /// The older (or left) side.
    pub a: ConfigVersion,
    /// The newer (or right) side.
    pub b: ConfigVersion,
    pub diff: TextDiff,
    pub sections: Vec<SectionChange>,
    pub redacted: bool,
    /// With `hide_own`: the lines that differ only in the two devices' own
    /// names and addresses. They are not in the counts, and stand among the
    /// lines of `diff` as unchanged ones.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub own: Option<Own>,
}

/// One side of a comparison.
struct Side {
    version: ConfigVersion,
    text: String,
    /// The device the version belongs to, while it exists.
    target: Option<Target>,
}

impl Side {
    fn of_version(app: &App, id: i64) -> AppResult<Side> {
        let (version, text) = versions::read(app, id)?;
        Ok(Side {
            target: scope::target(app, &version.device_id).ok(),
            version,
            text,
        })
    }

    fn latest_of(app: &App, device: &str, kind: Kind) -> AppResult<Side> {
        let target = scope::target(app, device)?;
        let version = versions::require_latest(app, &target.device.name, &target.device.id, kind)?;
        let (version, text) = versions::read(app, version.id)?;
        Ok(Side {
            version,
            text,
            target: Some(target),
        })
    }

    fn profile(&self) -> &str {
        self.target
            .as_ref()
            .map_or("", |target| target.profile.as_str())
    }

    fn outline(&self, app: &App, text: &str) -> Outline {
        let syntax = self
            .target
            .as_ref()
            .map_or(hier::Syntax::Flat, |target| target.syntax(app));
        Outline::parse(text, syntax)
    }

    fn audit_unredacted(&self, app: &App) {
        let name = self
            .target
            .as_ref()
            .map_or(self.version.device_id.as_str(), |target| {
                target.device.name.as_str()
            });
        versions::audit_unredacted(
            app,
            &self.version.device_id,
            name,
            json!({"version_id": self.version.id, "kind": self.version.kind}),
        );
    }
}

/// Group the changed lines of a diff by the section each one sits in, in the
/// order the sections first appear.
fn sections(diff: &TextDiff, old: &Outline, new: &Outline) -> Vec<SectionChange> {
    let mut sections: Vec<SectionChange> = Vec::new();
    let mut at: HashMap<Vec<String>, usize> = HashMap::new();
    for line in &diff.lines {
        let (path, added) = match (line.tag.as_str(), line.old_line, line.new_line) {
            ("-", Some(no), _) => (old.section_of(no), false),
            ("+", _, Some(no)) => (new.section_of(no), true),
            _ => continue,
        };
        let index = *at.entry(path).or_insert_with_key(|path| {
            sections.push(SectionChange {
                path: path.clone(),
                added: 0,
                removed: 0,
            });
            sections.len() - 1
        });
        if added {
            sections[index].added += 1;
        } else {
            sections[index].removed += 1;
        }
    }
    sections
}

/// Lines added and removed between two stored texts of one device type, as
/// the comparison of the two shows them.
///
/// The comparison is made of redacted texts, and redacting is by far the most
/// work in it. One value becomes one placeholder on the line where it stood,
/// so the stored texts differ in the same lines; only where a secret runs over
/// several lines do they have to be redacted to be counted.
pub(crate) fn count(app: &App, profile: &str, old: &str, new: &str) -> (usize, usize) {
    let diff = if redact::may_span_lines(old) || redact::may_span_lines(new) {
        let redaction = Redaction::for_profiles(app, [profile]);
        hier::text_diff(&redaction.text(old), &redaction.text(new), None)
    } else {
        hier::text_diff(old, new, None)
    };
    (diff.added, diff.removed)
}

/// Lines a device would lose at a restart, and lines that would come back:
/// what it runs against what it has saved, as far as the two mean different
/// things. Every line of both is returned, with the number it has in its text.
pub(crate) fn unsaved(app: &App, target: &Target, startup: &str, running: &str) -> TextDiff {
    let old = target.comparable_lines(app, startup);
    let new = target.comparable_lines(app, running);
    let text = |lines: &[(String, usize)]| -> String {
        lines.iter().map(|(line, _)| format!("{line}\n")).collect()
    };
    let mut diff = hier::text_diff(&text(&old), &text(&new), None);
    let numbered = |lines: &[(String, usize)], no: Option<usize>| {
        no.and_then(|no| lines.get(no - 1))
            .map(|(_, stands_on)| *stands_on)
    };
    for line in &mut diff.lines {
        line.old_line = numbered(&old, line.old_line);
        line.new_line = numbered(&new, line.new_line);
    }
    diff
}

/// How a comparison is shown.
#[derive(Clone, Copy, Debug)]
struct View {
    /// Unchanged lines around each change.
    context: usize,
    redact: bool,
}

impl View {
    fn new(context: Option<usize>, redact: Option<bool>) -> View {
        View {
            context: context.unwrap_or(DEFAULT_CONTEXT),
            redact: redact.unwrap_or(true),
        }
    }
}

/// What is compared, and how.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum How {
    /// Line by line, as stored.
    Text,
    /// The same, with what two devices must differ in set aside.
    TwoDevices,
    /// By what the lines mean: a startup configuration against a running one.
    Unsaved,
}

fn compare(app: &App, a: Side, b: Side, how: How, view: View) -> DiffResult {
    let (old, new) = if view.redact {
        // One table for both sides: an unchanged secret keeps its placeholder, a changed one gets another.
        let redaction = Redaction::for_profiles(app, [a.profile(), b.profile()]);
        (redaction.text(&a.text), redaction.text(&b.text))
    } else {
        a.audit_unredacted(app);
        if b.version.device_id != a.version.device_id {
            b.audit_unredacted(app);
        }
        (a.text.clone(), b.text.clone())
    };
    let (old_outline, new_outline) = (a.outline(app, &old), b.outline(app, &new));
    let mut own = None;
    let diff = match (how, &a.target) {
        (How::Unsaved, Some(target)) => own::fold(unsaved(app, target, &old, &new), view.context),
        // A device cannot differ from itself in its own name.
        (How::TwoDevices, _) if a.version.device_id != b.version.device_id => {
            let (diff, set_aside) = own::set_aside(
                hier::text_diff(&old, &new, None),
                Identity::of(app, a.target.as_ref(), &old_outline),
                Identity::of(app, b.target.as_ref(), &new_outline),
            );
            own = Some(set_aside);
            own::fold(diff, view.context)
        }
        // Folded here: the engine looks for each line's nearest change among all of
        // them, which two large devices with nothing in common would wait for.
        _ => own::fold(hier::text_diff(&old, &new, None), view.context),
    };
    let sections = sections(&diff, &old_outline, &new_outline);
    DiffResult {
        a: a.version,
        b: b.version,
        diff,
        sections,
        redacted: view.redact,
        own,
    }
}

/// What a device runs against what it has saved, as its last backup read the two.
fn compare_unsaved(app: &App, device: &str, view: View) -> AppResult<DiffResult> {
    let target = scope::target(app, device)?;
    let pair = coverage::last_pair(app, &target)?.map_err(|reason| {
        AppError::invalid(format!(
            "whether `{}` has unsaved lines is not known: {reason}",
            target.device.name
        ))
    })?;
    let side = |(version, text): (ConfigVersion, String)| Side {
        version,
        text,
        target: Some(target.clone()),
    };
    let (startup, running) = (side(pair.startup), side(pair.running));
    Ok(compare(app, startup, running, How::Unsaved, view))
}

#[derive(Deserialize)]
struct DiffParams {
    a: Option<i64>,
    b: Option<i64>,
    device_id: Option<String>,
    kind: Option<Kind>,
    /// With `device_id`: its running against its startup configuration.
    #[serde(default)]
    unsaved: bool,
    context: Option<usize>,
    redact: Option<bool>,
}

/// A device (its latest version) or one particular version.
#[derive(Deserialize)]
struct SideRef {
    device_id: Option<String>,
    version_id: Option<i64>,
    kind: Option<Kind>,
}

impl SideRef {
    fn resolve(&self, app: &App, name: &str, kind: Option<Kind>) -> AppResult<Side> {
        match (&self.version_id, &self.device_id) {
            (Some(id), None) => Side::of_version(app, *id),
            (None, Some(device)) => {
                Side::latest_of(app, device, self.kind.or(kind).unwrap_or_default())
            }
            _ => Err(AppError::invalid(format!(
                "`{name}` must name either a device (`device_id`, its latest configuration) or a version (`version_id`)"
            ))),
        }
    }
}

#[derive(Deserialize)]
struct CompareParams {
    a: SideRef,
    b: SideRef,
    kind: Option<Kind>,
    /// Set aside the lines that differ only in the devices' own names and addresses.
    #[serde(default)]
    hide_own: bool,
    context: Option<usize>,
    redact: Option<bool>,
}

const DEFAULT_CONTEXT: usize = 3;

/// The two sides `config.diff` was asked for.
fn sides(app: &App, params: &DiffParams) -> AppResult<(Side, Side)> {
    match (params.a, params.b, &params.device_id) {
        (Some(a), Some(b), _) => Ok((Side::of_version(app, a)?, Side::of_version(app, b)?)),
        (None, None, Some(device)) => {
            let target = scope::target(app, device)?;
            let kind = params.kind.unwrap_or_default();
            let newest = versions::newest(app, &target.device.id, kind, 2)?;
            let [latest, previous] = newest.as_slice() else {
                return Err(match newest.len() {
                    0 => versions::no_backup(&target.device.name, kind),
                    _ => AppError::invalid(format!(
                        "`{}` has only one stored {} version, so there is nothing to compare it with yet",
                        target.device.name,
                        kind.label()
                    )),
                });
            };
            Ok((
                Side::of_version(app, previous.id)?,
                Side::of_version(app, latest.id)?,
            ))
        }
        _ => Err(AppError::invalid(
            "name two versions (`a` and `b`), or a `device_id` to compare its latest configuration with the one before, or with `unsaved` what it runs with what it has saved",
        )),
    }
}

pub(crate) fn register(router: &mut Router) {
    router.add("config.diff", |app: App, params: DiffParams| async move {
        blocking(move || {
            let view = View::new(params.context, params.redact);
            if params.unsaved {
                return match (&params.device_id, params.a, params.b, params.kind) {
                    (Some(device), None, None, None) => compare_unsaved(&app, device, view),
                    _ => Err(AppError::invalid(
                        "`unsaved` compares the running with the startup configuration of one device: name it with `device_id`, and nothing else",
                    )),
                };
            }
            let (a, b) = sides(&app, &params)?;
            Ok(compare(&app, a, b, How::Text, view))
        })
        .await
    });

    router.add(
        "config.compare",
        |app: App, params: CompareParams| async move {
            blocking(move || {
                let a = params.a.resolve(&app, "a", params.kind)?;
                let b = params.b.resolve(&app, "b", params.kind)?;
                let how = if params.hide_own {
                    How::TwoDevices
                } else {
                    How::Text
                };
                let view = View::new(params.context, params.redact);
                Ok(compare(&app, a, b, how, view))
            })
            .await
        },
    );
}
