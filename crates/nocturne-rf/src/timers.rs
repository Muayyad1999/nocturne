//! The timers of a radio change, and the limit on them
//! (`docs/dev/spec-radio.md`, `plan.rs`, "Timers").
//!
//! ```text
//! follow              = max(follow_estimate_s, 3 * F, min(3 * G, room))
//! follow_deadline_s   = follow
//! management_return_s = max(the profile's figure, 3 * the largest this link has shown)
//! guard.delay_s       = follow_deadline_s + management_return_s + stable_s + verify_budget_s + confirm_margin_s
//! return_deadline_s   = 2 * follow + the wait of the channel being left
//! outage_worst_s      = guard.delay_s + return_deadline_s
//! ```
//!
//! `F` is the longest follow figure that counts and is not flagged, `G` the
//! longest that counts and is flagged, and `room` the longest follow that
//! keeps the follow deadline, the guard's delay and the way home within
//! `max_deadline_s`.
//!
//! The profile's estimate is the floor: a figure the link has shown only
//! ever lengthens a deadline. None of the four deadlines may exceed
//! `max_deadline_s`; a plan that would, because of a figure that is not
//! flagged, is refused with that figure, and nothing shortens it again. A
//! flagged figure never refuses a plan: it lengthens `follow` only as far as
//! keeps all four deadlines within the limit, and the deadline it sets
//! counts as an estimate. `measured` is true only where a figure that is not
//! flagged set the follow deadline.
//!
//! A figure is flagged when it "may include a restart" of the slave, or when
//! the length of the slave's scan list is known on one side only: known when
//! it was taken and unknown now, or the reverse. Whether such a figure
//! compares with the list the slave walks now cannot be told, and a longer
//! wait before a revert is the safe direction. A figure taken with the list
//! at another known length is forgotten; unknown then and unknown now count
//! as the same length, so that a master-only link learns from its way home.
//!
//! Every follow figure counts for itself: a figure that is not flagged is
//! never capped, so a link whose slave once took longer than the limit
//! allows is refused even beside a longer flagged figure.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::channel::{Channel, Radar};

/// A time this link showed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Figure {
    pub seconds: u32,
    /// When it was seen, milliseconds since the epoch.
    pub at: i64,
    /// The change it was seen in.
    pub change_id: String,
}

/// A follow time: from setting a frequency on the master to the peer
/// registering on it, on the way out or on the way home, taken only where
/// the peer registered inside the deadline that was running.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FollowFigure {
    pub seconds: u32,
    pub at: i64,
    pub change_id: String,
    /// The slave's uptime could not be read before the change was marked, so
    /// the figure may hold a restart of the slave as well as its follow.
    pub may_include_restart: bool,
    /// How many entries the slave's scan list held when the figure was
    /// taken. `None`: the list was not read.
    pub scan_list_len: Option<u32>,
}

impl FollowFigure {
    /// Whether the length of the slave's list is known on one side only:
    /// when the figure was taken, or now.
    fn length_one_sided(&self, now: Option<u32>) -> bool {
        self.scan_list_len.is_some() != now.is_some()
    }

    /// Flagged: it may include a restart, or its list length compares with
    /// now on one side only.
    fn flagged(&self, now: Option<u32>) -> bool {
        self.may_include_restart || self.length_one_sided(now)
    }

    /// Forgotten: taken with the list at another known length than now.
    fn forgotten(&self, now: Option<u32>) -> bool {
        matches!((self.scan_list_len, now), (Some(then), Some(now)) if then != now)
    }
}

/// The profile's timing for the stack: the estimates, which are the floor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Estimates {
    pub follow_estimate_s: u32,
    pub management_return_s: u32,
}

/// The change engine's settings (`changes.radio`) the timers use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimerSettings {
    pub stable_s: u32,
    pub verify_budget_s: u32,
    pub confirm_margin_s: u32,
    pub max_deadline_s: u32,
    /// The wait of a radar channel, or of one whose status is unknown, that
    /// this link has never measured.
    pub unknown_wait_s: u32,
}

/// The channel the change leaves, and the radar waits this link has
/// measured on it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Leaving {
    pub channel: Channel,
    pub radar: Radar,
    pub waits: Vec<Figure>,
}

/// Everything the timers are computed from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimerInput {
    pub estimates: Estimates,
    pub settings: TimerSettings,
    /// The follow figures of this link's last three retunes, way out and
    /// way home alike: the caller chooses the three, from its records.
    pub follows: Vec<FollowFigure>,
    /// The times this link's far end took to answer after the peer
    /// registered.
    pub management_returns: Vec<Figure>,
    /// How many entries the slave's scan list holds now. `None`: not read.
    /// A follow figure taken with the list at another known length is
    /// forgotten; one whose length is known on one side only, then or now,
    /// counts and is flagged; a list read neither then nor now (master only)
    /// is taken as unchanged, since a master-only link has no other way to
    /// learn.
    pub scan_list_len: Option<u32>,
    pub leaving: Leaving,
}

/// What set the follow deadline.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FollowBasis {
    /// The profile's estimate: no figure of this link counts. `forgotten`:
    /// the figures left out because the slave's list has had another length
    /// since they were taken.
    Estimate { forgotten: Vec<FollowFigure> },
    /// The profile's estimate, longer than three times the longest figure
    /// that counts.
    EstimateAboveFigures { longest: FollowFigure },
    /// Three times a figure that is not flagged.
    Measured { figure: FollowFigure },
    /// A figure flagged "may include a restart", and only that, lengthening
    /// the deadline only as far as the limit allows (`capped` where it
    /// wanted more). It counts as an estimate.
    MayIncludeRestart { figure: FollowFigure, capped: bool },
    /// A figure measured while the slave's list length was not known on both
    /// sides, lengthening the deadline only as far as the limit allows. It
    /// counts as an estimate. Where the figure may also include a restart
    /// (`figure.may_include_restart`), it is flagged both ways and its words
    /// name both.
    LengthKnownOnOneSide { figure: FollowFigure, capped: bool },
}

impl FollowBasis {
    pub fn measured(&self) -> bool {
        matches!(self, FollowBasis::Measured { .. })
    }

    /// What set the deadline, in the words a person reads beside it at
    /// approval.
    pub fn words(&self) -> &'static str {
        match self {
            FollowBasis::Estimate { forgotten } if forgotten.is_empty() => {
                "estimated, never measured on this link"
            }
            FollowBasis::Estimate { .. } => {
                "estimated: this link's follow times were measured while the slave's list had another length"
            }
            FollowBasis::EstimateAboveFigures { .. } => {
                "the profile's estimate, longer than three times what this link has needed"
            }
            FollowBasis::Measured { .. } => "three times the longest this link has needed",
            FollowBasis::MayIncludeRestart { .. } => {
                "set by a figure that may include a restart of the slave"
            }
            FollowBasis::LengthKnownOnOneSide { figure, .. } if figure.may_include_restart => {
                "set by a figure that may include a restart of the slave and was measured while the \
                 slave's list length was not known on both sides"
            }
            FollowBasis::LengthKnownOnOneSide { .. } => {
                "set by a figure measured while the slave's list length was not known on both sides"
            }
        }
    }
}

/// What set the management return.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ManagementBasis {
    Estimate,
    Measured { figure: Figure },
}

/// What set the wait of the channel being left.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WaitBasis {
    /// Not a radar channel: no wait.
    NotRadar,
    /// The largest wait this link has measured on it.
    Measured { figure: Figure },
    /// Radar, or unknown, and nothing measured: `unknown_wait_s`.
    Unknown,
}

/// The timers of one plan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Timers {
    /// From the `set` to "the peer is registered".
    pub follow_deadline_s: u32,
    /// From "registered" to "the far end answers".
    pub management_return_s: u32,
    /// The guard's delay.
    pub guard_delay_s: u32,
    /// On the way home, before "did not come back" may be said.
    pub return_deadline_s: u32,
    pub outage_worst_s: u32,
    /// The wait of the channel being left, inside `return_deadline_s`.
    pub wait_s: u32,
    /// True only where a figure that is not flagged set the follow
    /// deadline.
    pub measured: bool,
    pub follow: FollowBasis,
    pub management: ManagementBasis,
    pub wait: WaitBasis,
}

/// The four deadlines the limit holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Deadline {
    #[serde(rename = "follow_deadline_s")]
    Follow,
    #[serde(rename = "management_return_s")]
    ManagementReturn,
    #[serde(rename = "guard_delay_s")]
    GuardDelay,
    #[serde(rename = "return_deadline_s")]
    Return,
}

impl Deadline {
    fn words(self) -> &'static str {
        match self {
            Deadline::Follow => "the follow deadline",
            Deadline::ManagementReturn => "the management return",
            Deadline::GuardDelay => "the guard's delay",
            Deadline::Return => "the way home",
        }
    }
}

/// A figure this link has shown that made a deadline too long.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Because {
    Follow { figure: FollowFigure },
    ManagementReturn { figure: Figure },
    RadarWait { figure: Figure, channel: Channel },
}

impl fmt::Display for Because {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Because::Follow { figure } => write!(
                f,
                "this link's slave took {} s to find its master on {}",
                figure.seconds,
                utc_date(figure.at)
            ),
            Because::ManagementReturn { figure } => write!(
                f,
                "this link's far end took {} s to answer after its link came back on {}",
                figure.seconds,
                utc_date(figure.at)
            ),
            Because::RadarWait { figure, channel } => write!(
                f,
                "this link's master waited {} s for radar on {} on {}",
                figure.seconds,
                channel,
                utc_date(figure.at)
            ),
        }
    }
}

/// A plan refused because a deadline would exceed `max_deadline_s`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TooLong {
    /// The longest deadline over the limit.
    pub deadline: Deadline,
    pub seconds: u64,
    pub max_deadline_s: u32,
    /// The figures this link has shown that set a deadline over the limit.
    /// Empty: the profile's estimates and the settings did, alone.
    pub because: Vec<Because>,
}

impl fmt::Display for TooLong {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.because.is_empty() {
            return write!(
                f,
                "the profile's estimates and the settings would make {} {} s; no deadline may exceed {} s",
                self.deadline.words(),
                self.seconds,
                self.max_deadline_s
            );
        }
        for (i, because) in self.because.iter().enumerate() {
            if i > 0 {
                f.write_str(", and ")?;
            }
            write!(f, "{because}")?;
        }
        write!(
            f,
            "; Nocturne will not wait {} s: no deadline may exceed {} s, and a time this link has shown is never shortened",
            self.seconds, self.max_deadline_s
        )
    }
}

impl std::error::Error for TooLong {}

/// The timers of a plan, or the refusal that names the figure that made one
/// too long.
pub fn timers(input: &TimerInput) -> Result<Timers, TooLong> {
    let settings = &input.settings;
    let max = u64::from(settings.max_deadline_s);
    let margins = u64::from(settings.stable_s)
        + u64::from(settings.verify_budget_s)
        + u64::from(settings.confirm_margin_s);

    let management_estimate = u64::from(input.estimates.management_return_s);
    let (management_return, management) = match longest(input.management_returns.iter()) {
        Some(figure) if 3 * u64::from(figure.seconds) > management_estimate => (
            3 * u64::from(figure.seconds),
            ManagementBasis::Measured {
                figure: figure.clone(),
            },
        ),
        _ => (management_estimate, ManagementBasis::Estimate),
    };

    let (wait, wait_basis) = match input.leaving.radar {
        Radar::NotRadar => (0, WaitBasis::NotRadar),
        Radar::Radar | Radar::Unknown => match longest(input.leaving.waits.iter()) {
            Some(figure) => (
                u64::from(figure.seconds),
                WaitBasis::Measured {
                    figure: figure.clone(),
                },
            ),
            None => (u64::from(settings.unknown_wait_s), WaitBasis::Unknown),
        },
    };

    // A figure taken while the slave's list had another length says nothing
    // of how long it walks the list it has now.
    let now = input.scan_list_len;
    let (forgotten, counting): (Vec<&FollowFigure>, Vec<&FollowFigure>) = input
        .follows
        .iter()
        .partition(|figure| figure.forgotten(now));
    let unflagged = longest_follow(counting.iter().copied().filter(|f| !f.flagged(now)));
    let flagged = longest_follow(counting.iter().copied().filter(|f| f.flagged(now)));

    let estimate = u64::from(input.estimates.follow_estimate_s);
    let by_measured = unflagged.map_or(0, |figure| 3 * u64::from(figure.seconds));
    let flagged_wants = flagged.map_or(0, |figure| 3 * u64::from(figure.seconds));
    // The longest follow that keeps every deadline it enters within the
    // limit: the follow deadline itself, the guard's delay and the way home.
    let room = max
        .min(max.saturating_sub(management_return + margins))
        .min(max.saturating_sub(wait) / 2);
    let by_flagged = flagged_wants.min(room);
    let follow = estimate.max(by_measured).max(by_flagged);

    // A tie with the estimate goes to the estimate: a figure only counts as
    // having set the deadline where it lengthened it.
    let basis = match longest_follow(counting.iter().copied()) {
        None => FollowBasis::Estimate {
            forgotten: forgotten.into_iter().cloned().collect(),
        },
        Some(longest) => match (unflagged, flagged) {
            (Some(figure), _) if by_measured > estimate && by_measured >= by_flagged => {
                FollowBasis::Measured {
                    figure: figure.clone(),
                }
            }
            (_, Some(figure)) if flagged_wants > estimate && figure.length_one_sided(now) => {
                FollowBasis::LengthKnownOnOneSide {
                    figure: figure.clone(),
                    capped: flagged_wants > room,
                }
            }
            (_, Some(figure)) if flagged_wants > estimate => FollowBasis::MayIncludeRestart {
                figure: figure.clone(),
                capped: flagged_wants > room,
            },
            _ => FollowBasis::EstimateAboveFigures {
                longest: longest.clone(),
            },
        },
    };

    let guard_delay = follow + management_return + margins;
    let return_deadline = 2 * follow + wait;
    let deadlines = [
        (Deadline::Follow, follow),
        (Deadline::ManagementReturn, management_return),
        (Deadline::GuardDelay, guard_delay),
        (Deadline::Return, return_deadline),
    ];
    let over: Vec<(Deadline, u64)> = deadlines
        .iter()
        .copied()
        .filter(|(_, seconds)| *seconds > max)
        .collect();
    // The longest over the limit is the one named; of equal ones, the first.
    let longest_over = over
        .iter()
        .copied()
        .reduce(|longest, next| if next.1 > longest.1 { next } else { longest });
    if let Some((deadline, seconds)) = longest_over {
        let mut because: Vec<Because> = Vec::new();
        let mut add = |cause: Because| {
            if !because.contains(&cause) {
                because.push(cause);
            }
        };
        for (each, _) in &over {
            let uses_follow = !matches!(each, Deadline::ManagementReturn);
            let uses_management = matches!(each, Deadline::ManagementReturn | Deadline::GuardDelay);
            let uses_wait = matches!(each, Deadline::Return);
            if uses_follow && let FollowBasis::Measured { figure } = &basis {
                add(Because::Follow {
                    figure: figure.clone(),
                });
            }
            if uses_management && let ManagementBasis::Measured { figure } = &management {
                add(Because::ManagementReturn {
                    figure: figure.clone(),
                });
            }
            if uses_wait && let WaitBasis::Measured { figure } = &wait_basis {
                add(Because::RadarWait {
                    figure: figure.clone(),
                    channel: input.leaving.channel,
                });
            }
        }
        return Err(TooLong {
            deadline,
            seconds,
            max_deadline_s: settings.max_deadline_s,
            because,
        });
    }

    Ok(Timers {
        follow_deadline_s: to_u32(follow),
        management_return_s: to_u32(management_return),
        guard_delay_s: to_u32(guard_delay),
        return_deadline_s: to_u32(return_deadline),
        outage_worst_s: to_u32(guard_delay + return_deadline),
        wait_s: to_u32(wait),
        measured: basis.measured(),
        follow: basis,
        management,
        wait: wait_basis,
    })
}

/// The longest figure; of equal ones, the latest.
fn longest<'a>(figures: impl Iterator<Item = &'a Figure>) -> Option<&'a Figure> {
    figures.max_by(|a, b| {
        a.seconds
            .cmp(&b.seconds)
            .then(a.at.cmp(&b.at))
            .then_with(|| b.change_id.cmp(&a.change_id))
    })
}

/// The longest follow figure; of equal ones, the latest. Two that differ in
/// their flags alone are told apart by those: the order the figures are given
/// in never decides which one is named.
fn longest_follow<'a>(figures: impl Iterator<Item = &'a FollowFigure>) -> Option<&'a FollowFigure> {
    figures.max_by(|a, b| {
        a.seconds
            .cmp(&b.seconds)
            .then(a.at.cmp(&b.at))
            .then_with(|| b.change_id.cmp(&a.change_id))
            .then(a.may_include_restart.cmp(&b.may_include_restart))
            .then(a.scan_list_len.cmp(&b.scan_list_len))
    })
}

fn to_u32(seconds: u64) -> u32 {
    u32::try_from(seconds).unwrap_or(u32::MAX)
}

/// `YYYY-MM-DD` in UTC for milliseconds since the epoch: the engine reads no
/// clock and knows no time zone.
fn utc_date(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    // Howard Hinnant's days-to-civil, in whole numbers.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}
