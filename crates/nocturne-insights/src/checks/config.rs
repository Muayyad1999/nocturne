//! What the stored configurations say about how the devices are looked after.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use nocturne_ai::Redactor;
use nocturne_app::model::Transport;
use nocturne_drivers::hier::ConfigTree;
use regex::Regex;

use crate::checks::skip_rest;
use crate::model::{Finding, Severity, Suggestion};
use crate::report::CheckReport;
use crate::settings::Settings;
use crate::words;
use crate::world::{Config, DeviceData, Saved, Startup, World};

/// Lines that differ between two reads of an unchanged device. The platform's
/// own `config.ignore` patterns are applied as well (they are why the
/// configuration feature can tell an unchanged device from a changed one);
/// these are the ones common to IOS-style platforms.
static VOLATILE: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"^!\s*Last configuration change",
        r"^!\s*NVRAM config last updated",
        r"^!\s*No configuration change since last restart",
        r"^Current configuration",
        r"^Building configuration",
        r"^!\s*Time:",
        r"^ntp clock-period",
        // Certificate and key material is re-encoded on write by some images.
        r"^\s*quit$",
    ]
    .iter()
    .filter_map(|pattern| Regex::new(pattern).ok())
    .collect()
});

fn is_volatile(line: &str, extra: &[Regex]) -> bool {
    let trimmed = line.trim();
    trimmed.is_empty()
        || trimmed == "!"
        || trimmed == "end"
        || VOLATILE.iter().any(|pattern| pattern.is_match(trimmed))
        || extra.iter().any(|pattern| pattern.is_match(trimmed))
}

/// A configuration reduced to the lines that are actually configuration,
/// counted — so that a move of a line is not reported as two changes.
fn meaningful(text: &str, data: &DeviceData) -> BTreeMap<String, usize> {
    let tree = ConfigTree::parse(text, data.syntax);
    let mut lines: BTreeMap<String, usize> = BTreeMap::new();
    for line in tree.render().lines() {
        if is_volatile(line, &data.config_ignore) {
            continue;
        }
        *lines.entry(line.trim_end().to_string()).or_insert(0) += 1;
    }
    lines
}

// ----------------------------------------------------------- unsaved config

/// The device would come back from a power cut with a different configuration.
///
/// Look-alikes this stays quiet about:
///
/// * **Volatile lines.** `! Last configuration change at …`, `! NVRAM config
///   last updated …`, `ntp clock-period`, and whatever else the platform's
///   profile lists as display rather than configuration. Those differ between
///   any two reads and are not unsaved work.
/// * **Two configurations from two backups.** Only what one backup read, in
///   one session, can be compared: a device may well have been saved between
///   two of them. The store keeps a configuration once however often it is
///   read again, so its times do not say which two belong together — the
///   configuration feature does (`config.unsaved`). Where it is not there to
///   be asked, two snapshots stored close together are taken for a pair.
/// * **A configuration newer than the last backup.** Nocturne stores the
///   running configuration after a change it made; the startup configuration
///   it has is from before.
pub fn unsaved_config(world: &World, settings: &Settings, report: &mut CheckReport) {
    let window = i64::from(settings.thresholds.saved_pair_window_minutes) * 60_000;
    let redactor = Redactor::new();
    for data in world.targets() {
        let Some(running) = data.config.as_ref() else {
            report.skip(data.id(), "no running configuration stored");
            continue;
        };
        let Some(startup) = data.startup.as_ref() else {
            report.skip(
                data.id(),
                "no startup configuration stored, so there is nothing to compare the running one with",
            );
            continue;
        };
        let read_at = match pair(world, data, running, startup, window) {
            Pair::Together(at) => at,
            Pair::Saved => {
                report.ok(data.id());
                continue;
            }
            Pair::Not(reason) => {
                report.skip(data.id(), reason);
                continue;
            }
        };
        report.ok(data.id());
        let running_lines = meaningful(&running.tree.render(), data);
        let startup_lines = meaningful(&startup.text, data);
        if running_lines == startup_lines {
            continue;
        }
        let mut added: Vec<String> = Vec::new();
        let mut removed: Vec<String> = Vec::new();
        for (line, count) in &running_lines {
            let before = startup_lines.get(line).copied().unwrap_or(0);
            for _ in before..*count {
                added.push(line.clone());
            }
        }
        for (line, count) in &startup_lines {
            let after = running_lines.get(line).copied().unwrap_or(0);
            for _ in after..*count {
                removed.push(line.clone());
            }
        }
        if added.is_empty() && removed.is_empty() {
            continue;
        }
        let sample = |lines: &[String]| -> String {
            let shown: Vec<String> = lines
                .iter()
                .take(5)
                .map(|line| redactor.redact(line.trim()))
                .collect();
            let more = lines.len().saturating_sub(shown.len());
            if more > 0 {
                format!("{} … and {more} more", shown.join(" / "))
            } else {
                shown.join(" / ")
            }
        };
        let mut finding = Finding::new(
            "unsaved_config",
            data.id(),
            "running-config",
            format!(
                "{} has {} that {} not saved",
                data.name(),
                words::count(added.len() + removed.len(), "configuration line"),
                if added.len() + removed.len() == 1 {
                    "is"
                } else {
                    "are"
                }
            ),
        )
        .detail(
            "The running configuration differs from the one the device would load after a \
             restart. Whatever was changed will be silently undone by the next power cut or \
             reload — which is exactly when nobody will remember what it was.",
        )
        .evidence(
            "Snapshots",
            format!(
                "running version {} and startup version {}, read together at {}",
                running.version_id,
                startup.version_id,
                words::utc(read_at)
            ),
        );
        if !added.is_empty() {
            finding = finding.evidence("Only in running", sample(&added));
        }
        if !removed.is_empty() {
            finding = finding.evidence("Only in startup", sample(&removed));
        }
        report.found(finding.suggest(
            Suggestion::text(
                "Look at the difference before saving it: an unsaved configuration is sometimes a \
                 change somebody is still testing. If it is right, save it; if it is not, reload \
                 is the cheapest rollback you will ever get.",
            )
            .commands(vec![
                "show archive config differences nvram:startup-config system:running-config"
                    .to_string(),
            ]),
        ));
    }
    skip_rest(world, report, "no stored configuration");
}

/// Whether the two configurations stored for a device say anything about each
/// other.
enum Pair {
    /// One backup read both, then.
    Together(i64),
    /// One backup read both, and they were the same.
    Saved,
    Not(&'static str),
}

const NO_PAIR: &str = "the last backup did not read both the running and the startup \
     configuration, so there are no two that can be compared";
const SINCE_CHANGED: &str = "the running configuration was stored again since the last backup that \
     read the startup configuration, so whether it was saved is not known until the next one";

fn pair(
    world: &World,
    data: &DeviceData,
    running: &Config,
    startup: &Startup,
    window: i64,
) -> Pair {
    // What the change pipeline stored, and no backup read since.
    let from_a_change = matches!(running.source.as_str(), "pre-change" | "post-change")
        && world
            .backups
            .as_ref()
            .and_then(|backups| backups.get(data.id()))
            .is_none_or(|read_at| *read_at <= running.taken_at);
    let Some(saved) = world.saved.as_ref() else {
        return if from_a_change || (running.taken_at - startup.taken_at).abs() > window {
            Pair::Not(
                "the running and startup snapshots were not captured close enough together to be \
                 compared",
            )
        } else {
            Pair::Together(running.taken_at.max(startup.taken_at))
        };
    };
    match saved.get(data.id()) {
        None | Some(Saved::NoPair) => Pair::Not(NO_PAIR),
        Some(Saved::Yes) if from_a_change => Pair::Not(SINCE_CHANGED),
        Some(Saved::Yes) => Pair::Saved,
        Some(Saved::No {
            running: version,
            startup: other,
            read_at,
        }) => {
            if *version == running.version_id && *other == startup.version_id {
                Pair::Together(*read_at)
            } else {
                Pair::Not(SINCE_CHANGED)
            }
        }
    }
}

// --------------------------------------------------------- no recent backup

/// There is no recent copy of the device's configuration.
///
/// Look-alikes this stays quiet about:
///
/// * **A device with no CLI access at all** (monitored over ICMP or SNMP
///   only) cannot be backed up.
/// * **A device whose type has no command that prints a configuration** — a
///   simulated PC or server, a type that only knows how to look. There is
///   nothing to have a copy of.
/// * **A configuration nobody changed.** The store keeps it once, with the
///   time it was new; how old the copy is is when a backup last read it.
pub fn no_recent_backup(world: &World, settings: &Settings, report: &mut CheckReport) {
    if !world.config_feature {
        skip_rest(
            world,
            report,
            "the configuration feature is not installed, so nothing is taking backups",
        );
        return;
    }
    let age = i64::from(settings.thresholds.backup_age_days) * 86_400_000;
    for data in world.targets() {
        if data.device.transport == Transport::None {
            report.nothing(
                data.id(),
                "the device has no CLI access, so there is nothing to back up",
            );
            continue;
        }
        if data.no_config_command {
            report.nothing(
                data.id(),
                "its device type has no command that prints a configuration, so there is nothing \
                 to back up",
            );
            continue;
        }
        report.ok(data.id());
        let read_again = world
            .backups
            .as_ref()
            .and_then(|backups| backups.get(data.id()))
            .copied();
        let newest = data
            .config
            .as_ref()
            .map(|config| config.taken_at.max(read_again.unwrap_or(config.taken_at)));
        let old = |at: i64| words::count(((world.now - at) / 86_400_000) as usize, "day");
        match newest {
            Some(at) if world.now - at <= age => {}
            // An ageing backup is lower than one that never happened: on a
            // fleet whose schedule has stopped, every device says this.
            Some(at) => report.found(
                Finding::new(
                    "no_recent_backup",
                    data.id(),
                    "running-config",
                    format!(
                        "The newest configuration backup of {} is {} old",
                        data.name(),
                        old(at)
                    ),
                )
                .severity(Severity::Low)
                .detail(
                    "Without a recent copy there is nothing to compare today's configuration \
                     with, nothing to restore after a hardware failure, and no way to tell what \
                     somebody changed.",
                )
                .evidence("Newest backup", words::utc(at))
                .evidence(
                    "Reported from",
                    words::count(settings.thresholds.backup_age_days as usize, "day"),
                )
                .suggest(Suggestion::text(
                    "Check why the schedule is not reaching this device — credentials and \
                     reachability are the usual reasons — rather than taking one backup by hand.",
                )),
            ),
            None => report.found(
                Finding::new(
                    "no_recent_backup",
                    data.id(),
                    "running-config",
                    format!("{} has never been backed up", data.name()),
                )
                .detail(
                    "Nocturne holds no configuration for this device at all, so it cannot tell \
                     you what changed, cannot check it for compliance, and cannot put it back \
                     after a failure.",
                )
                .evidence("Stored versions", "none".to_string())
                .suggest(Suggestion::text(
                    "Back it up once by hand to see what fails: credentials, reachability and the \
                     device type are what usually stop it.",
                )),
            ),
        }
    }
    skip_rest(world, report, "no device to check");
}

// ------------------------------------------- changed outside the pipeline

/// The configuration changed, and no Nocturne change accounts for it.
///
/// Look-alikes this stays quiet about:
///
/// * **Changes Nocturne made.** Any applied change for the device within the
///   window, and the snapshots the pipeline takes itself (`pre-change`,
///   `post-change`), account for the difference.
/// * **Old news.** A change older than the backup-age threshold has been
///   there long enough to have been seen; it is not re-reported for ever.
pub fn config_changed_outside_nocturne(
    world: &World,
    settings: &Settings,
    report: &mut CheckReport,
) {
    let Some(applied) = world.applied_changes.as_ref() else {
        skip_rest(
            world,
            report,
            "the changes feature is not installed or did not answer, so Nocturne's own changes \
             cannot be ruled out",
        );
        return;
    };
    let window = i64::from(settings.thresholds.change_window_minutes) * 60_000;
    let recent = i64::from(settings.thresholds.backup_age_days) * 86_400_000;

    for data in world.targets() {
        let versions = match world.store().config_versions(data.id(), Some("running")) {
            Ok(versions) => versions,
            Err(_) => {
                report.skip(
                    data.id(),
                    "the stored configuration versions could not be read",
                );
                continue;
            }
        };
        if versions.len() < 2 {
            report.skip(
                data.id(),
                "fewer than two stored configurations, so no change can be seen",
            );
            continue;
        }
        report.ok(data.id());
        let newest = &versions[0];
        let previous = &versions[1];
        if world.now - newest.taken_at > recent {
            for held in world.held("config_changed_outside_nocturne", data.id()) {
                report.over(
                    &held.id,
                    format!(
                        "the change is more than {} old, and is not reported for longer than that",
                        words::count(settings.thresholds.backup_age_days as usize, "day")
                    ),
                );
            }
            continue;
        }
        if matches!(newest.source.as_str(), "pre-change" | "post-change") {
            continue;
        }
        let covered = applied
            .get(data.id())
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .find(|change| (change.at - newest.taken_at).abs() <= window);
        if covered.is_some() {
            continue;
        }
        report.found(
            Finding::new(
                "config_changed_outside_nocturne",
                data.id(),
                format!("version {}", newest.id),
                format!(
                    "{}'s configuration changed and no Nocturne change explains it",
                    data.name()
                ),
            )
            .detail(
                "Somebody configured this device directly. That is not forbidden, but it means \
                 the change was not planned, not reviewed and cannot be rolled back — and the \
                 next person to look will not know it happened.",
            )
            .evidence(
                "First seen changed",
                format!("{} (version {})", words::utc(newest.taken_at), newest.id),
            )
            .evidence(
                "Previous version",
                format!(
                    "{} (version {})",
                    words::utc(previous.taken_at),
                    previous.id
                ),
            )
            .evidence("How it was captured", newest.source.clone())
            .evidence(
                "Window searched for a Nocturne change",
                format!(
                    "{} before and after",
                    words::count(settings.thresholds.change_window_minutes as usize, "minute")
                ),
            )
            .suggest(
                Suggestion::text(
                    "Read the difference between the two stored versions and decide whether it \
                     should stay. If it should, record it; if it should not, the previous version \
                     is still there to restore.",
                )
                .commands(vec!["show archive config differences".to_string()]),
            ),
        );
    }
    skip_rest(world, report, "no stored configuration versions");
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
