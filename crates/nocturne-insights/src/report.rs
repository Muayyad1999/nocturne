//! What one check produced in one scan: its findings, and — just as
//! important — which devices it could actually decide for.
//!
//! "Nothing found" and "not checked" are different answers, and the whole
//! feature is only trustworthy if it can tell them apart. A check that cannot
//! decide for a device calls [`CheckReport::skip`] with the reason; a check
//! that decided calls [`CheckReport::ok`]. Only a device marked `ok` counts
//! as a clean scan for the resolve logic, so a device that drops out of
//! collection never silently resolves its own open findings.
//!
//! The same holds one level down, for the one thing a finding is about. An
//! alert ends with its finding, so "not found this time" has to be told apart
//! from five other answers, and each has a method:
//!
//! * [`CheckReport::undecided`] — it could not be judged: one class of a QoS
//!   policy measured too briefly since a failed read, one link of a switch
//!   whose far end did not answer. The finding is held as it is.
//! * [`CheckReport::stands`] — it is still so, though what showed it is no
//!   longer there to be seen: an uplink that is still down an hour after its
//!   neighbour aged out of the table.
//! * [`CheckReport::over`] — it cannot be so any more, because the thing it
//!   is about is gone. The finding ends at once, and says that.
//! * [`CheckReport::missing`] — the last reading did not have the thing it is
//!   about. One reading can be cut short, so the finding is held, and over
//!   when the next one does not have it either.
//! * [`CheckReport::nothing`] — there is nothing of the kind on the device to
//!   judge: a switch with no link, a configuration with no `line vty`. Not a
//!   verdict, so the coverage still says "not evaluated", but a finding about
//!   one it used to have is over.

use std::collections::{BTreeMap, BTreeSet};

use crate::model::{Finding, insight_id};

/// One check's outcome over the devices of a scan.
#[derive(Clone, Debug, Default)]
pub struct CheckReport {
    pub check: &'static str,
    pub findings: Vec<Finding>,
    evaluated: BTreeSet<String>,
    skipped: BTreeMap<String, &'static str>,
    /// Devices that have nothing this check could be about.
    nothing: BTreeMap<String, &'static str>,
    /// Insight ids of the subjects it judged by themselves, on devices the
    /// scan may not have been about.
    judged: BTreeSet<String>,
    /// Of those, the ones a log line decided and not what was collected.
    proven: BTreeSet<String>,
    /// Insight ids of the subjects it could not judge.
    undecided: BTreeSet<String>,
    /// Insight ids of the findings that are still true.
    standing: BTreeSet<String>,
    /// Insight ids of the findings that are over, and why.
    over: BTreeMap<String, String>,
    /// Insight ids of the findings about something the last reading lacked,
    /// and when the first reading without it was taken.
    missing: BTreeMap<String, i64>,
}

impl CheckReport {
    pub fn new(check: &'static str) -> CheckReport {
        CheckReport {
            check,
            ..CheckReport::default()
        }
    }

    /// The check reached a verdict for this device.
    pub fn ok(&mut self, device_id: &str) {
        if !self.evaluated.contains(device_id) {
            self.evaluated.insert(device_id.to_string());
        }
    }

    /// The check reached a verdict for this one thing on the device, and a
    /// finding about it that was not found again is clean. What it says about
    /// the rest of the device is another matter: a scan of one switch judges
    /// the far end of its uplink, and nothing else over there.
    pub fn judged(&mut self, device_id: &str, subject: &str) {
        self.judged
            .insert(insight_id(self.check, device_id, subject));
    }

    /// As [`CheckReport::judged`], where a line in the log says that it is
    /// over: that is no less true for being read twice, and no later reading
    /// of the device has to confirm it.
    pub fn proven(&mut self, device_id: &str, subject: &str) {
        self.judged(device_id, subject);
        self.proven
            .insert(insight_id(self.check, device_id, subject));
    }

    /// The check could not decide for this device, and why. The first reason
    /// wins: it is the one closest to the missing data.
    pub fn skip(&mut self, device_id: &str, reason: &'static str) {
        if !self.skipped.contains_key(device_id) {
            self.skipped.insert(device_id.to_string(), reason);
        }
    }

    /// As [`CheckReport::skip`], where the reason is that the device has
    /// nothing of what this check is about — and was read recently enough to
    /// say so.
    pub fn nothing(&mut self, device_id: &str, reason: &'static str) {
        self.skip(device_id, reason);
        self.nothing.entry(device_id.to_string()).or_insert(reason);
    }

    /// The check could not judge `subject` on this device in this scan,
    /// whatever it decided about the rest of the device. An open finding
    /// about it stays as it is: a scan that could not look is not a scan in
    /// which the problem was gone.
    pub fn undecided(&mut self, device_id: &str, subject: &str) {
        self.undecided
            .insert(insight_id(self.check, device_id, subject));
    }

    /// A finding the check has open is still true, though this scan could
    /// not have found it anew.
    pub fn stands(&mut self, insight_id: &str) {
        self.standing.insert(insight_id.to_string());
    }

    /// A finding the check has open is over because what it is about is not
    /// there any more. `why` is a whole sentence without its full stop: it is
    /// what the finding, and its alert, say from now on.
    pub fn over(&mut self, insight_id: &str, why: impl Into<String>) {
        self.over
            .entry(insight_id.to_string())
            .or_insert_with(|| why.into());
    }

    /// What a finding the check has open is about was not in the last
    /// reading. `since` is when the first reading without it was taken.
    pub fn missing(&mut self, insight_id: &str, since: i64) {
        self.missing.insert(insight_id.to_string(), since);
    }

    /// Record a finding. Its device, and every device it names as related,
    /// have evidently been evaluated.
    pub fn found(&mut self, finding: Finding) {
        self.ok(&finding.device_id);
        for related in &finding.related {
            let device_id = related.device_id.clone();
            self.evaluated.insert(device_id);
        }
        self.findings.push(finding);
    }

    /// Devices this check decided for.
    pub fn evaluated(&self) -> &BTreeSet<String> {
        &self.evaluated
    }

    /// Devices it could not decide for, with the reason — a device that was
    /// evaluated at all (one interface decided, another not) counts as
    /// evaluated and is not listed here.
    pub fn skips(&self) -> impl Iterator<Item = (&str, &'static str)> {
        self.skipped
            .iter()
            .filter(|(device_id, _)| !self.evaluated.contains(*device_id))
            .map(|(device_id, reason)| (device_id.as_str(), *reason))
    }

    /// Devices with nothing this check could be about, unless it decided for
    /// them after all.
    pub fn nothings(&self) -> impl Iterator<Item = (&str, &'static str)> {
        self.nothing
            .iter()
            .filter(|(device_id, _)| !self.evaluated.contains(*device_id))
            .map(|(device_id, reason)| (device_id.as_str(), *reason))
    }

    pub fn judged_ids(&self) -> &BTreeSet<String> {
        &self.judged
    }

    pub fn proven_ids(&self) -> &BTreeSet<String> {
        &self.proven
    }

    /// The insight ids of the subjects this check could not judge.
    pub fn undecided_ids(&self) -> &BTreeSet<String> {
        &self.undecided
    }

    pub fn standing_ids(&self) -> &BTreeSet<String> {
        &self.standing
    }

    pub fn over_ids(&self) -> &BTreeMap<String, String> {
        &self.over
    }

    pub fn missing_ids(&self) -> &BTreeMap<String, i64> {
        &self.missing
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_that_was_decided_for_is_not_also_reported_as_skipped() {
        let mut report = CheckReport::new("duplex_mismatch");
        report.skip("a", "no interface data");
        report.ok("a");
        report.skip("b", "no interface data");
        report.skip("b", "no link");
        assert_eq!(
            report.skips().collect::<Vec<_>>(),
            [("b", "no interface data")]
        );
        assert_eq!(report.evaluated().len(), 1);
    }

    #[test]
    fn a_device_with_nothing_to_judge_is_still_reported_as_not_evaluated() {
        let mut report = CheckReport::new("duplex_mismatch");
        report.nothing("a", "no link");
        report.nothing("b", "no link");
        report.ok("b");
        assert_eq!(report.skips().collect::<Vec<_>>(), [("a", "no link")]);
        assert_eq!(report.nothings().collect::<Vec<_>>(), [("a", "no link")]);
    }

    #[test]
    fn a_subject_that_could_not_be_judged_is_held_by_its_insight_id_and_decides_nothing() {
        let mut report = CheckReport::new("qos_class_dropping");
        report.undecided("a", "Gi0/0 out WAN/BULK");
        let finding = Finding::new("qos_class_dropping", "a", "Gi0/0 out WAN/BULK", "x");
        assert!(report.undecided_ids().contains(&finding.id()));
        assert!(
            report.evaluated().is_empty() && report.skips().count() == 0,
            "the device itself is neither decided nor skipped by it"
        );
    }

    #[test]
    fn a_finding_marks_both_ends_evaluated() {
        let mut report = CheckReport::new("duplex_mismatch");
        report.found(
            Finding::new("duplex_mismatch", "a", "Gi0/1", "half/full").related("b", "SW2", "Gi0/2"),
        );
        assert!(report.evaluated().contains("a") && report.evaluated().contains("b"));
    }
}
