//! The timers of a radio change: the estimate as the floor, the follow
//! figures of the link, the radar wait of the channel being left, and the
//! limit on all four deadlines.

use super::{NOV_21, NOV_28, profile_estimates, real_link_settings};
use crate::{
    Because, Channel, Deadline, Figure, FollowBasis, FollowFigure, Leaving, ManagementBasis, Radar,
    TimerInput, WaitBasis, timers,
};

/// A master on 5755/40, a clear channel, whose slave's list holds three
/// entries, with no figures yet.
fn plan() -> TimerInput {
    TimerInput {
        estimates: profile_estimates(),
        settings: real_link_settings(),
        follows: Vec::new(),
        management_returns: Vec::new(),
        scan_list_len: Some(3),
        leaving: Leaving {
            channel: Channel::new(5745, 40, 10),
            radar: Radar::NotRadar,
            waits: Vec::new(),
        },
    }
}

/// A follow figure, taken while the slave's list held three entries.
fn follow(seconds: u32, change: &str, at: i64) -> FollowFigure {
    FollowFigure {
        seconds,
        at,
        change_id: change.to_string(),
        may_include_restart: false,
        scan_list_len: Some(3),
    }
}

fn flagged(seconds: u32, change: &str) -> FollowFigure {
    FollowFigure {
        may_include_restart: true,
        ..follow(seconds, change, NOV_21)
    }
}

fn figure(seconds: u32, change: &str) -> Figure {
    Figure {
        seconds,
        at: NOV_21,
        change_id: change.to_string(),
    }
}

#[test]
fn the_way_home_through_a_radar_channel_waits_for_it() {
    // Leaving a clear channel, the way home is twice the follow time.
    let clear = timers(&plan()).unwrap();
    assert_eq!(clear.follow_deadline_s, 180);
    assert_eq!(clear.return_deadline_s, 360);
    assert_eq!(clear.wait, WaitBasis::NotRadar);

    // T12 (f): leaving a radar channel on which this link has measured no
    // wait, the way home allows `unknown_wait_s` on top: 600 s plus twice
    // the follow time before "did not come back" may be said.
    let mut radar = plan();
    radar.leaving.radar = Radar::Radar;
    let from_radar = timers(&radar).unwrap();
    assert_eq!(from_radar.wait_s, 600);
    assert_eq!(from_radar.wait, WaitBasis::Unknown);
    assert_eq!(from_radar.return_deadline_s, 600 + 2 * 180);
    // The promise at approval is the guard's delay and the way home.
    assert_eq!(from_radar.guard_delay_s, 180 + 120 + 60 + 120 + 30);
    assert_eq!(from_radar.outage_worst_s, 510 + 960);

    // A channel whose radar status is unknown is waited for the same way.
    let mut unknown = plan();
    unknown.leaving.radar = Radar::Unknown;
    assert_eq!(timers(&unknown).unwrap().return_deadline_s, 960);

    // Once this link has measured waits on it, the largest of them.
    radar.leaving.waits = vec![figure(70, "c-1"), figure(95, "c-2")];
    let measured = timers(&radar).unwrap();
    assert_eq!(measured.wait_s, 95);
    assert_eq!(measured.return_deadline_s, 95 + 360);
    assert!(matches!(measured.wait, WaitBasis::Measured { ref figure } if figure.seconds == 95));

    // A clear channel has no wait, whatever was recorded on it once.
    let mut recorded_once = plan();
    recorded_once.leaving.waits = vec![figure(95, "c-2")];
    assert_eq!(timers(&recorded_once).unwrap().return_deadline_s, 360);
}

#[test]
fn a_longer_scan_list_forgets_the_measured_follow_time() {
    // The slave once took 150 s to follow, with three entries in its list.
    let mut input = plan();
    input.follows = vec![follow(150, "c-1", NOV_21)];
    let same_list = timers(&input).unwrap();
    assert_eq!(same_list.follow_deadline_s, 450);
    assert!(same_list.measured);

    // A prepare has since added a fourth: the old figure says nothing of how
    // long the longer list takes to walk, and the estimate stands alone.
    input.scan_list_len = Some(4);
    let longer_list = timers(&input).unwrap();
    assert_eq!(longer_list.follow_deadline_s, 180);
    assert!(!longer_list.measured);
    assert_eq!(
        longer_list.follow,
        FollowBasis::Estimate {
            forgotten: vec![follow(150, "c-1", NOV_21)]
        }
    );
    assert_eq!(
        longer_list.follow.words(),
        "estimated: this link's follow times were measured while the slave's list had another length"
    );

    // A figure taken with the list as it is now counts again.
    input.follows.push(FollowFigure {
        scan_list_len: Some(4),
        ..follow(200, "c-2", NOV_28)
    });
    assert_eq!(timers(&input).unwrap().follow_deadline_s, 600);
}

#[test]
fn a_learned_time_never_shortens_a_deadline() {
    // The slave came home in 10 s and the far end once answered in 3 s.
    let mut input = plan();
    input.follows = vec![follow(10, "c-1", NOV_21)];
    input.management_returns = vec![figure(3, "c-1")];
    let timers = timers(&input).unwrap();
    // Not 30 s and 9 s: the profile's estimates are the floor.
    assert_eq!(timers.follow_deadline_s, 180);
    assert_eq!(timers.management_return_s, 120);
    assert_eq!(timers.management, ManagementBasis::Estimate);
    assert!(!timers.measured);
    assert_eq!(
        timers.follow,
        FollowBasis::EstimateAboveFigures {
            longest: follow(10, "c-1", NOV_21)
        }
    );
    assert_eq!(
        timers.follow.words(),
        "the profile's estimate, longer than three times what this link has needed"
    );

    // A far end whose three times is the estimate exactly did not set it:
    // the management return is still the profile's, and says so.
    input.management_returns.push(figure(40, "c-3"));
    let level = crate::timers(&input).unwrap();
    assert_eq!(level.management_return_s, 120);
    assert_eq!(level.management, ManagementBasis::Estimate);

    // A slower far end lengthens the management return, and the guard with
    // it.
    input.management_returns.push(figure(50, "c-2"));
    let slower = crate::timers(&input).unwrap();
    assert_eq!(slower.management_return_s, 150);
    assert_eq!(slower.guard_delay_s, 180 + 150 + 60 + 120 + 30);
    assert!(matches!(
        slower.management,
        ManagementBasis::Measured { ref figure } if figure.seconds == 50
    ));
}

#[test]
fn a_quick_way_home_does_not_shorten_the_next_forward_deadline() {
    // A forward move whose slave took 120 s, then a way home of 15 s.
    let mut input = plan();
    input.follows = vec![follow(120, "c-1", NOV_21), follow(15, "c-2", NOV_28)];
    let next = timers(&input).unwrap();
    assert_eq!(next.follow_deadline_s, 360);
    assert!(matches!(next.follow, FollowBasis::Measured { ref figure } if figure.seconds == 120));

    // With only the quick way home to go on, the estimate: not 45 s, and
    // not 60 s either.
    input.follows = vec![follow(15, "c-2", NOV_28)];
    assert_eq!(timers(&input).unwrap().follow_deadline_s, 180);
}

#[test]
fn a_follow_time_measured_on_the_way_home_sets_the_next_deadline() {
    // The link has never been moved: the estimate, and nothing measured.
    let mut input = plan();
    let first = timers(&input).unwrap();
    assert_eq!(first.follow_deadline_s, 180);
    assert!(!first.measured);
    assert_eq!(
        first.follow.words(),
        "estimated, never measured on this link"
    );

    // That move was put back at the estimated deadline, and on the way home
    // the slave took 250 s to find its master, its uptime read and unbroken.
    input.follows = vec![follow(250, "c-1", NOV_21)];
    let next = timers(&input).unwrap();
    assert_eq!(next.follow_deadline_s, 750);
    assert_eq!(next.return_deadline_s, 1500);
    assert!(next.measured);
    assert_eq!(
        next.follow,
        FollowBasis::Measured {
            figure: follow(250, "c-1", NOV_21)
        }
    );
}

#[test]
fn a_deadline_over_the_limit_is_refused_with_the_figure_that_made_it() {
    // 300 s is the most a slave may once have needed: the way home is then
    // 1800 s, the limit itself.
    let mut input = plan();
    input.follows = vec![follow(300, "c-1", NOV_21)];
    assert_eq!(timers(&input).unwrap().return_deadline_s, 1800);

    // 301 s makes the way home 1806 s.
    input.follows = vec![follow(301, "c-1", NOV_21), follow(40, "c-2", NOV_28)];
    let refused = timers(&input).unwrap_err();
    assert_eq!(refused.deadline, Deadline::Return);
    assert_eq!(refused.seconds, 1806);
    assert_eq!(
        refused.because,
        vec![Because::Follow {
            figure: follow(301, "c-1", NOV_21)
        }]
    );
    assert_eq!(
        refused.to_string(),
        "this link's slave took 301 s to find its master on 2026-11-21; Nocturne will not wait 1806 s: \
         no deadline may exceed 1800 s, and a time this link has shown is never shortened"
    );

    // Leaving a radar channel, whose wait the way home must also allow, the
    // most is 200 s.
    input.leaving.radar = Radar::Radar;
    input.follows = vec![follow(200, "c-1", NOV_21)];
    assert_eq!(timers(&input).unwrap().return_deadline_s, 1800);
    input.follows = vec![follow(201, "c-1", NOV_21)];
    let refused = timers(&input).unwrap_err();
    assert_eq!(refused.seconds, 600 + 2 * 603);

    // A far end that once took 600 s to answer makes the guard's delay too
    // long, and is named for it.
    let mut slow_far_end = plan();
    slow_far_end.management_returns = vec![figure(600, "c-3")];
    let refused = timers(&slow_far_end).unwrap_err();
    assert_eq!(refused.deadline, Deadline::GuardDelay);
    assert_eq!(refused.seconds, 180 + 1800 + 60 + 120 + 30);
    assert_eq!(
        refused.because,
        vec![Because::ManagementReturn {
            figure: figure(600, "c-3")
        }]
    );

    // A radar wait this link measured on the channel it would leave.
    let mut long_wait = plan();
    long_wait.leaving.radar = Radar::Radar;
    long_wait.leaving.waits = vec![figure(1500, "c-4")];
    let refused = timers(&long_wait).unwrap_err();
    assert_eq!(refused.seconds, 1500 + 360);
    assert_eq!(
        refused.to_string(),
        "this link's master waited 1500 s for radar on 5755/40 on 2026-11-21; Nocturne will not wait \
         1860 s: no deadline may exceed 1800 s, and a time this link has shown is never shortened"
    );

    // The limit itself is allowed, and one second more is not.
    let mut to_the_second = long_wait.clone();
    to_the_second.leaving.waits = vec![figure(1440, "c-4")];
    assert_eq!(timers(&to_the_second).unwrap().return_deadline_s, 1800);
    to_the_second.leaving.waits = vec![figure(1441, "c-4")];
    assert_eq!(timers(&to_the_second).unwrap_err().seconds, 1801);

    // Each deadline over the limit has figures of its own, and every one is
    // named: both have to be put right before the link can be moved.
    let mut two = plan();
    two.management_returns = vec![figure(600, "c-3")];
    two.leaving = long_wait.leaving.clone();
    let refused = timers(&two).unwrap_err();
    assert_eq!(
        (refused.deadline, refused.seconds),
        (Deadline::GuardDelay, 2190)
    );
    assert_eq!(
        refused.to_string(),
        "this link's far end took 600 s to answer after its link came back on 2026-11-21, and this \
         link's master waited 1500 s for radar on 5755/40 on 2026-11-21; Nocturne will not wait \
         2190 s: no deadline may exceed 1800 s, and a time this link has shown is never shortened"
    );

    // The guard's delay holds the wait for the slave and the far end's answer:
    // where it alone is over the limit, both figures made it.
    let mut together = plan();
    together.follows = vec![follow(200, "c-8", NOV_21)];
    together.management_returns = vec![figure(400, "c-9")];
    let refused = timers(&together).unwrap_err();
    assert_eq!(
        (refused.deadline, refused.seconds),
        (Deadline::GuardDelay, 600 + 1200 + 60 + 120 + 30)
    );
    assert_eq!(
        refused.because,
        vec![
            Because::Follow {
                figure: follow(200, "c-8", NOV_21)
            },
            Because::ManagementReturn {
                figure: figure(400, "c-9")
            }
        ]
    );

    // Of several deadlines over the limit, the longest is the one named: a
    // 650 s figure makes the follow 1950 s, the guard's delay 2280 s and the
    // way home 3900 s.
    let mut several = plan();
    several.follows = vec![follow(650, "c-5", NOV_21)];
    let refused = timers(&several).unwrap_err();
    assert_eq!(
        (refused.deadline, refused.seconds),
        (Deadline::Return, 3900)
    );

    // Of two as long, the one that passes first: a follow of 909 s with a far
    // end that takes 699 s to answer holds the guard for as long as the way
    // home may take.
    let mut level = plan();
    level.follows = vec![follow(303, "c-6", NOV_21)];
    level.management_returns = vec![figure(233, "c-7")];
    let refused = timers(&level).unwrap_err();
    assert_eq!(909 + 699 + 60 + 120 + 30, 2 * 909);
    assert_eq!(
        (refused.deadline, refused.seconds),
        (Deadline::GuardDelay, 1818)
    );

    // Where no figure of the link is to blame, the refusal says so.
    let mut settings_alone = plan();
    settings_alone.estimates.follow_estimate_s = 1000;
    let refused = timers(&settings_alone).unwrap_err();
    assert!(refused.because.is_empty());
    assert_eq!(
        refused.to_string(),
        "the profile's estimates and the settings would make the way home 2000 s; no deadline may exceed 1800 s"
    );
}

/// The day the refusal of a plan names for a follow figure taken at `at`.
fn day_named(at: i64) -> String {
    let mut input = plan();
    input.follows = vec![follow(301, "c-1", at)];
    let sentence = timers(&input).unwrap_err().to_string();
    let on = sentence.find(" on ").expect("a day") + 4;
    sentence[on..on + 10].to_string()
}

#[test]
fn the_day_a_refusal_names_is_the_calendars_day_in_utc() {
    // Whatever the machine's zone: the last millisecond of 21 November and the
    // first of the 22nd, a leap day, and a figure from before 1970.
    let midnight = NOV_21 + 76_800_000;
    assert_eq!(day_named(midnight - 1), "2026-11-21");
    assert_eq!(day_named(midnight), "2026-11-22");
    assert_eq!(day_named(1_835_438_400_000), "2028-02-29");
    assert_eq!(day_named(-1), "1969-12-31");

    // Eight centuries counted month by month, as a calendar on a wall has
    // them: the first and the last moment of every month. 1700, 1800, 1900,
    // 2100, 2200 and 2300 are no leap years, 1600, 2000 and 2400 are.
    let leap = |year: i64| year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let mut first_day = -135_140;
    for year in 1600..=2400 {
        if year == 1970 {
            assert_eq!(first_day, 0, "the premise: days are counted from 1970");
        }
        let february = if leap(year) { 29 } else { 28 };
        let months = [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
        for (month, length) in (1..).zip(months) {
            let first = first_day * 86_400_000;
            let last = first + length * 86_400_000 - 1;
            assert_eq!(day_named(first), format!("{year}-{month:02}-01"));
            assert_eq!(day_named(last), format!("{year}-{month:02}-{length}"));
            first_day += length;
        }
    }
}

#[test]
fn a_flagged_figure_is_named_where_it_lengthened_the_wait_and_as_cut_where_it_wanted_more() {
    // Flagged for a restart that cannot be ruled out, and for a list whose
    // length is known now and was not when the figure was taken.
    let may_include_restart = |seconds| flagged(seconds, "c-1");
    let length_unknown_then = |seconds| FollowFigure {
        scan_list_len: None,
        ..follow(seconds, "c-1", NOV_21)
    };
    let set_by = |figure: &FollowFigure| {
        let mut input = plan();
        input.follows = vec![figure.clone()];
        let timers = timers(&input).unwrap();
        (timers.follow_deadline_s, timers.follow)
    };
    // Three times 60 s is the profile's estimate, which stands without it.
    for longest in [may_include_restart(60), length_unknown_then(60)] {
        assert_eq!(
            set_by(&longest),
            (180, FollowBasis::EstimateAboveFigures { longest })
        );
    }
    // Three times 300 s is all the room the limit leaves: nothing was taken
    // from it. Of one second more, something is.
    for (seconds, capped) in [(300, false), (301, true)] {
        let figure = may_include_restart(seconds);
        assert_eq!(
            set_by(&figure),
            (900, FollowBasis::MayIncludeRestart { figure, capped })
        );
        let figure = length_unknown_then(seconds);
        assert_eq!(
            set_by(&figure),
            (900, FollowBasis::LengthKnownOnOneSide { figure, capped })
        );
    }
}

#[test]
fn a_follow_figure_that_may_include_a_restart_never_refuses_the_link() {
    // Master only: the slave's uptime cannot be read, and the figure of
    // 305 s may hold a restart. Three times it would be 915 s; it lengthens
    // the follow only as far as keeps every deadline within 1800 s.
    let mut input = plan();
    input.scan_list_len = None;
    input.follows = vec![FollowFigure {
        scan_list_len: None,
        ..flagged(305, "c-1")
    }];
    let capped = timers(&input).unwrap();
    assert_eq!(capped.follow_deadline_s, 900);
    assert_eq!(capped.return_deadline_s, 1800);
    assert!(capped.guard_delay_s <= 1800);
    // And the deadline it set counts as an estimate.
    assert!(!capped.measured);
    assert!(matches!(
        capped.follow,
        FollowBasis::MayIncludeRestart { capped: true, ref figure } if figure.seconds == 305
    ));
    assert_eq!(
        capped.follow.words(),
        "set by a figure that may include a restart of the slave"
    );

    // However long the figure, the plan stands.
    input.follows[0].seconds = 5000;
    assert_eq!(timers(&input).unwrap().follow_deadline_s, 900);

    // Leaving a radar channel, the way home keeps room for the wait.
    input.leaving.radar = Radar::Radar;
    let from_radar = timers(&input).unwrap();
    assert_eq!(from_radar.follow_deadline_s, 600);
    assert_eq!(from_radar.return_deadline_s, 1800);

    // Below the cap it is taken as it is, and still counts as an estimate.
    let mut modest = plan();
    modest.follows = vec![flagged(100, "c-1")];
    let modest = timers(&modest).unwrap();
    assert_eq!(modest.follow_deadline_s, 300);
    assert!(matches!(
        modest.follow,
        FollowBasis::MayIncludeRestart { capped: false, .. }
    ));
    assert!(!modest.measured);

    // The guard's delay is one of the four deadlines as well: a far end that
    // once took 400 s to answer makes the management return 1200 s, so the
    // follow may be 1800 - 1200 - 60 - 120 - 30 = 390 s at most, and is.
    let mut slow_far_end = plan();
    slow_far_end.follows = vec![flagged(305, "c-1")];
    slow_far_end.management_returns = vec![figure(400, "c-2")];
    let held = timers(&slow_far_end).unwrap();
    assert_eq!(held.management_return_s, 1200);
    assert_eq!(held.follow_deadline_s, 390);
    assert_eq!(held.guard_delay_s, 1800);
    assert!(matches!(
        held.follow,
        FollowBasis::MayIncludeRestart { capped: true, .. }
    ));

    // A figure that is not flagged is never capped, whatever stands beside it.
    let mut beside = plan();
    beside.follows = vec![flagged(400, "c-1"), follow(310, "c-2", NOV_28)];
    let refused = timers(&beside).unwrap_err();
    assert_eq!(
        refused.because,
        vec![Because::Follow {
            figure: follow(310, "c-2", NOV_28)
        }]
    );
}

#[test]
fn a_follow_figure_whose_list_length_is_known_on_one_side_only_is_flagged() {
    // A slave once took 305 s to follow, with three entries in its list, and
    // its uptime was read: the figure holds no restart. Its list cannot be
    // read now, so whether 305 s says anything of the list it walks today
    // cannot be told. Counted as it is, three times it would make the way
    // home 1830 s and refuse the plan; forgotten, the next move would wait
    // the estimate alone. Flagged, it lengthens the follow as far as the
    // limit allows, refuses nothing, and counts as an estimate.
    let one_side_words =
        "set by a figure measured while the slave's list length was not known on both sides";
    let mut known_then = plan();
    known_then.scan_list_len = None;
    known_then.follows = vec![follow(305, "c-1", NOV_21)];
    let flagged_then = timers(&known_then).expect("a flagged figure never refuses the plan");
    assert_eq!(flagged_then.follow_deadline_s, 900);
    assert_eq!(flagged_then.return_deadline_s, 1800);
    assert!(!flagged_then.measured);
    assert_eq!(flagged_then.follow.words(), one_side_words);

    // The reverse: a way home that read nothing of a list never read, and a
    // list read now.
    let mut known_now = plan();
    known_now.follows = vec![FollowFigure {
        scan_list_len: None,
        ..follow(305, "c-1", NOV_21)
    }];
    let flagged_now = timers(&known_now).expect("a flagged figure never refuses the plan");
    assert_eq!(flagged_now.follow_deadline_s, 900);
    assert!(!flagged_now.measured);
    assert_eq!(flagged_now.follow.words(), one_side_words);

    // Under the cap it is taken as it is, and still counts as an estimate.
    known_then.follows = vec![follow(100, "c-1", NOV_21)];
    let modest = timers(&known_then).unwrap();
    assert_eq!((modest.follow_deadline_s, modest.measured), (300, false));
    assert_eq!(modest.follow.words(), one_side_words);

    // A figure flagged both ways is named for both.
    known_then.follows = vec![flagged(100, "c-1")];
    assert_eq!(
        timers(&known_then).unwrap().follow.words(),
        "set by a figure that may include a restart of the slave and was measured while the \
         slave's list length was not known on both sides"
    );

    // Unknown then and unknown now still count as the same length: the
    // figure is not flagged, sets a measured deadline, and a long one is
    // refused with it.
    let mut neither = plan();
    neither.scan_list_len = None;
    neither.follows = vec![FollowFigure {
        scan_list_len: None,
        ..follow(250, "c-1", NOV_21)
    }];
    let same = timers(&neither).unwrap();
    assert_eq!((same.follow_deadline_s, same.measured), (750, true));
    neither.follows[0].seconds = 305;
    let refused = timers(&neither).unwrap_err();
    assert_eq!(refused.seconds, 1830);
    assert_eq!(
        refused.because,
        vec![Because::Follow {
            figure: neither.follows[0].clone()
        }]
    );

    // Known on both sides at another length, it is still forgotten.
    let mut longer = plan();
    longer.scan_list_len = Some(4);
    longer.follows = vec![follow(305, "c-1", NOV_21)];
    let forgotten = timers(&longer).unwrap();
    assert_eq!(forgotten.follow_deadline_s, 180);
    assert!(
        matches!(forgotten.follow, FollowBasis::Estimate { ref forgotten } if forgotten.len() == 1)
    );
}

#[test]
fn measured_is_true_only_where_a_measured_figure_set_the_deadline() {
    let measured = |follows: Vec<FollowFigure>| {
        let mut input = plan();
        input.follows = follows;
        let timers = timers(&input).unwrap();
        assert_eq!(timers.measured, timers.follow.measured());
        (timers.follow_deadline_s, timers.measured)
    };
    // No figure: the estimate.
    assert_eq!(measured(vec![]), (180, false));
    // Figures under the floor, or on it: the estimate set the deadline.
    assert_eq!(measured(vec![follow(50, "c-1", NOV_21)]), (180, false));
    assert_eq!(measured(vec![follow(60, "c-1", NOV_21)]), (180, false));
    // A figure that lengthened it.
    assert_eq!(measured(vec![follow(61, "c-1", NOV_21)]), (183, true));
    // A flagged figure that set it counts as an estimate.
    assert_eq!(measured(vec![flagged(100, "c-1")]), (300, false));
    assert_eq!(
        measured(vec![flagged(100, "c-1"), follow(90, "c-2", NOV_28)]),
        (300, false)
    );
    // A measured figure longer than the flagged one sets it; so does one
    // that sets the same deadline on its own.
    assert_eq!(
        measured(vec![flagged(90, "c-1"), follow(100, "c-2", NOV_28)]),
        (300, true)
    );
    assert_eq!(
        measured(vec![flagged(100, "c-1"), follow(100, "c-2", NOV_28)]),
        (300, true)
    );
}

#[test]
fn the_order_of_the_figures_never_decides_what_set_a_deadline() {
    let orders = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    let in_every_order = |input: &TimerInput| {
        let mut answers = Vec::new();
        for order in orders {
            let mut given = input.clone();
            given.follows = order.map(|i| input.follows[i].clone()).to_vec();
            given.management_returns = order.map(|i| input.management_returns[i].clone()).to_vec();
            given.leaving.waits = order.map(|i| input.leaving.waits[i].clone()).to_vec();
            answers.push(timers(&given));
        }
        assert!(answers.iter().all(|answer| *answer == answers[0]));
        answers.swap_remove(0)
    };

    // Of equal times the latest is named; of those of one moment, the one of
    // the first change.
    let at = |figure: Figure, at: i64| Figure { at, ..figure };
    let mut input = plan();
    input.follows = vec![
        follow(100, "c-1", NOV_21),
        follow(100, "c-2", NOV_28),
        follow(100, "c-3", NOV_28),
    ];
    input.management_returns = vec![
        at(figure(50, "c-2"), NOV_21),
        at(figure(50, "c-1"), NOV_21),
        at(figure(50, "c-3"), NOV_21),
    ];
    input.leaving.radar = Radar::Radar;
    input.leaving.waits = vec![
        at(figure(70, "c-3"), NOV_28),
        at(figure(70, "c-1"), NOV_21),
        at(figure(70, "c-2"), NOV_21),
    ];
    let named = in_every_order(&input).unwrap();
    assert_eq!(
        named.follow,
        FollowBasis::Measured {
            figure: input.follows[1].clone()
        }
    );
    assert_eq!(
        named.management,
        ManagementBasis::Measured {
            figure: input.management_returns[1].clone()
        }
    );
    assert_eq!(
        named.wait,
        WaitBasis::Measured {
            figure: input.leaving.waits[0].clone()
        }
    );

    // Told apart by their flags alone: a restart that cannot be ruled out,
    // and a list whose length was read then and is not now.
    input.scan_list_len = None;
    input.follows = vec![
        flagged(100, "c-1"),
        follow(100, "c-1", NOV_21),
        FollowFigure {
            scan_list_len: None,
            ..flagged(100, "c-1")
        },
    ];
    let named = in_every_order(&input).unwrap();
    assert_eq!(
        named.follow,
        FollowBasis::LengthKnownOnOneSide {
            figure: input.follows[0].clone(),
            capped: false
        }
    );
}
