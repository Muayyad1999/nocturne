//! Running the lab radio's schedule: when an entry is due, and its lines with
//! nobody at a console. Every instant is the one the entry was armed at plus
//! its interval, an event of its own in the world's queue.

use std::collections::BTreeMap;

use crate::api::{NodeId, SimTime};
use crate::device::cli::Next;
use crate::device::ios::{IosShell, Mode};
use crate::device::schedule::{Schedule, lines};
use crate::sim::World;
use crate::sim::fx::{Fx, Timer};
use crate::sim::node::Node;

const SECOND: u64 = 1_000_000;
/// A device's log is a fixed number of lines; the oldest marks go first.
const MARKS: usize = 500;

/// How an entry stands since its node started.
#[derive(Clone, Debug)]
pub(crate) struct ScheduleRun {
    /// The timer that counts: one armed for an entry that was removed and
    /// added again since is not this one's.
    token: u32,
    /// The node's clock at the next run, as it was worked out on arming. A
    /// clock that is stepped afterwards moves away from it: the run comes when
    /// its time has passed, whatever the two then say.
    pub(crate) next_shown_ms: i64,
    /// Runs since the node last started.
    pub(crate) count: u32,
}

pub(crate) type ScheduleRuns = BTreeMap<String, ScheduleRun>;

impl Node {
    /// Count an entry's time from now: it was added, or the node starts with
    /// it in its configuration.
    pub(crate) fn arm_schedule(&mut self, fx: &mut Fx, name: &str, entry: &Schedule) {
        self.schedule_tokens = self.schedule_tokens.wrapping_add(1);
        let wait_s = if self.faulty.runs_at_once {
            0
        } else {
            entry.interval_s
        };
        let token = self.schedule_tokens;
        self.schedule_runs.insert(
            name.to_string(),
            ScheduleRun {
                token,
                next_shown_ms: self.clock_ms(fx.now) + i64::from(wait_s) * 1000,
                count: 0,
            },
        );
        fx.arm(u64::from(wait_s) * SECOND, due(name, token, false));
    }

    pub(crate) fn mark(&mut self, now: SimTime, text: String) {
        if self.marks.len() >= MARKS {
            self.marks.pop_front();
        }
        let at = self.clock_ms(now);
        self.marks.push_back((at, text));
    }
}

fn due(name: &str, token: u32, late: bool) -> Timer {
    Timer::Schedule {
        name: name.to_string(),
        token,
        late,
    }
}

impl World {
    /// An entry is due. Its next run is counted from this one before its
    /// lines run, because one of them may remove it.
    pub(crate) fn schedule_due(&mut self, id: NodeId, name: &str, token: u32, late: bool) {
        let Some(node) = self.nodes.get(&id) else {
            return;
        };
        let armed = node
            .schedule_runs
            .get(name)
            .is_some_and(|run| run.token == token);
        let Some(entry) = node.cfg.schedules.get(name).filter(|_| armed).cloned() else {
            return;
        };
        let late_s = node.faulty.runs_late_s;
        if late_s > 0 && !late {
            self.with_node(id, |_, fx| {
                fx.arm(u64::from(late_s) * SECOND, due(name, token, true));
            });
            return;
        }
        self.with_node(id, |node, fx| {
            let next = node.clock_ms(fx.now) + i64::from(entry.interval_s) * 1000;
            if let Some(run) = node.schedule_runs.get_mut(name) {
                run.count = run.count.saturating_add(1);
                run.next_shown_ms = next;
            }
            fx.arm(
                u64::from(entry.interval_s) * SECOND,
                due(name, token, false),
            );
            fx.changed = true;
        });
        self.run_lines(id, name, &entry.body);
    }

    /// Run an entry's lines as the privileged prompt would, one after the
    /// other, until one is refused. There is no console: what they print is
    /// lost, and a line that needs somebody to wait for it or to answer it
    /// (a ping, a scan, a reload) gets nobody, and ends the run too.
    fn run_lines(&mut self, id: NodeId, name: &str, body: &str) {
        let mut shell = IosShell::automation(Mode::Priv);
        shell.scheduled = Some(name.to_string());
        for line in lines(body) {
            let Some(reply) = self.with_node(id, |node, fx| shell.execute(node, fx, line)) else {
                return;
            };
            // A job is stopped before anything sees that it began, so a scan
            // that ends here never took the radio off the air.
            let alone = match reply.next {
                Next::Prompt => false,
                Next::Job(job) | Next::Connect { proc: job, .. } => {
                    self.stop_job(id, job);
                    if let Some(node) = self.nodes.get_mut(&id) {
                        node.procs.remove(job);
                    }
                    true
                }
                _ => true,
            };
            if reply.touched {
                self.mark_dirty(id);
                self.touch();
                self.reconcile();
            }
            if reply.error || alone {
                break;
            }
            let stops = self.nodes.get(&id).is_some_and(|node| {
                node.faulty.stops_after_remove && !node.cfg.schedules.contains_key(name)
            });
            if stops {
                break;
            }
        }
        if shell.in_config() {
            self.with_node(id, |node, fx| shell.leave_config(node, fx));
        }
    }
}
