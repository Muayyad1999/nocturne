use super::*;
use pretty_assertions::assert_eq;

const MINUTE: i64 = 60_000;
/// Some morning on which all is well.
const START: i64 = WRITTEN + 400 * DAY;

/// A computer with Nocturne on it: the true time, what the computer's clock
/// makes of it, and the count, which sees neither but through the two clocks.
struct Life {
    truth: i64,
    /// By how much the computer's clock is wrong.
    off: i64,
    /// The monotonic clock: starts anywhere at each start of the program.
    mono: i64,
    count: Count,
}

impl Life {
    fn new() -> Life {
        let mut life = Life {
            truth: START,
            off: 0,
            mono: 12_345,
            count: Count::new(),
        };
        life.look();
        life
    }

    fn wall(&self) -> i64 {
        self.truth + self.off
    }

    fn look(&mut self) -> i64 {
        self.count.read(self.truth + self.off, self.mono)
    }

    /// Nocturne runs for so long, looking at the clock every ten minutes.
    fn run(&mut self, time: i64) -> i64 {
        let mut left = time;
        while left > 0 {
            let part = left.min(10 * MINUTE);
            self.truth += part;
            self.mono += part;
            left -= part;
            self.look();
        }
        self.look()
    }

    /// Nocturne is closed for so long and started again.
    fn closed(&mut self, time: i64) -> i64 {
        let saved = self.count.saved().expect("something was counted");
        // As it goes through the database.
        let saved: Saved =
            serde_json::from_str(&serde_json::to_string(&saved).unwrap()).expect("reads back");
        self.truth += time;
        self.mono = 777;
        self.count = Count::resume(saved, self.mono);
        self.look()
    }

    fn doubt(&self) -> Option<Doubt> {
        self.count.doubt
    }

    /// How much deleting is ahead of the truth. Above nothing, something is
    /// deleted that a person wanted kept.
    fn deleting_ahead_by(&self) -> i64 {
        self.count.for_deleting().expect("something was counted") - self.truth
    }
}

/// Milliseconds of 1 January of a year, near enough: these clocks are years out.
fn year(year: i64) -> i64 {
    (year - 1970) * 365 * DAY + (year - 1969) / 4 * DAY
}

#[test]
fn a_clock_that_jumps_nine_years_ahead_is_not_followed_and_is_believed_again_once_put_right() {
    let mut life = Life::new();
    life.run(DAY);
    life.off = 9 * 365 * DAY;
    assert_eq!(life.look(), life.truth);
    assert_eq!(life.doubt(), Some(Doubt::Ahead));
    assert_eq!(life.run(3 * HOUR), life.truth, "the count goes on");
    assert_eq!(life.deleting_ahead_by(), -SLACK_MS);
    // However long nobody looks: a jump while running is never followed.
    assert_eq!(life.run(30 * DAY), life.truth);
    assert_eq!(life.doubt(), Some(Doubt::Ahead));

    life.off = 0;
    assert_eq!(life.look(), life.truth);
    assert_eq!(life.doubt(), None);
}

#[test]
fn an_empty_battery_at_the_start_keeps_the_last_known_time_until_the_clock_is_set() {
    let mut life = Life::new();
    let stopped = life.truth;
    life.off = year(2015) - life.truth;
    assert_eq!(life.closed(10 * DAY), stopped);
    assert_eq!(life.doubt(), Some(Doubt::Behind));
    assert!(!life.count.status(life.wall()).can_confirm);

    life.off = year(2015) - life.truth;
    assert_eq!(life.run(MINUTE), stopped + MINUTE);
    life.off = 0;
    assert_eq!(life.look(), life.truth, "ten days on are a pause");
    assert_eq!(life.doubt(), None);
}

#[test]
fn a_jump_refused_while_running_is_still_refused_after_a_restart() {
    let mut life = Life::new();
    life.run(DAY);
    // Less than a pause may be, and more than a clock jumps by itself.
    life.off = 20 * DAY;
    life.look();
    assert_eq!(life.doubt(), Some(Doubt::Ahead));
    let counted = life.truth;
    assert_eq!(life.closed(HOUR), counted);
    assert_eq!(life.doubt(), Some(Doubt::Ahead));
    // Nor does running evenly make it right, before the restart or after.
    life.run(10 * DAY);
    assert_eq!(life.doubt(), Some(Doubt::Ahead));
}

#[test]
fn a_night_a_weekend_and_six_weeks_of_holiday_ask_nobody_anything() {
    let mut life = Life::new();
    for pause in [
        14 * HOUR,
        62 * HOUR,
        14 * HOUR,
        42 * DAY,
        14 * HOUR,
        59 * DAY,
    ] {
        life.run(10 * HOUR);
        assert_eq!(life.closed(pause), life.truth, "after {} h", pause / HOUR);
        assert_eq!(life.doubt(), None, "after {} h", pause / HOUR);
    }
    // Nor does a time server that corrects by a minute, or by an hour.
    for step in [MINUTE, -MINUTE, HOUR, -HOUR] {
        life.off = step;
        assert_eq!(life.look(), life.wall());
        assert_eq!(life.doubt(), None);
        life.off = 0;
        life.look();
    }
}

/// The one thing this is for. A life of Nocturne with pauses, sleep and one
/// stretch in which the computer's clock is wrong, by anything from a second
/// to three hundred years, for up to a day of running: nothing is ever
/// deleted that is not too old in truth, not while it is wrong and not after.
#[test]
fn no_wrong_stretch_of_up_to_a_day_moves_deleting_past_what_has_really_gone_by() {
    // A fixed seed: a life that failed can be looked at again.
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut random = move |below: i64| -> i64 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % below.max(1) as u64) as i64
    };
    let (mut believed, mut refused) = (0, 0);
    for life_no in 0..20_000 {
        let mut life = Life::new();
        // Right clocks first, with a pause so that `sure` may lag.
        life.step(random(3 * DAY));
        life.closed(random(50 * DAY));
        life.step(random(4 * DAY));

        // A second as often as a year, and near the limits as often as anywhere.
        let size = match random(4) {
            0 => 1_000 << random(33),
            1 => SLACK_MS - MINUTE + random(2 * MINUTE),
            2 => PAUSE_MS - DAY + random(2 * DAY),
            _ => random(100 * DAY),
        };
        let size = if random(3) > 0 { size } else { -size };
        life.off = size;
        let (mut ran, mut doubted) = (0, false);
        if random(2) == 0 {
            life.closed(random(5 * DAY));
        }
        while ran < DAY {
            let part = random(8 * HOUR).min(DAY - ran);
            ran += part;
            life.step(part);
            doubted |= life.doubt().is_some();
            assert!(life.deleting_ahead_by() <= 0, "life {life_no}, off {size}");
            if random(3) == 0 {
                life.closed(random(5 * DAY));
                doubted |= life.doubt().is_some();
                assert!(life.deleting_ahead_by() <= 0, "life {life_no}, off {size}");
            }
            if random(6) == 0 {
                break;
            }
        }

        life.off = 0;
        life.look();
        assert!(life.deleting_ahead_by() <= 0, "life {life_no}, off {size}");
        if doubted {
            refused += 1;
        } else {
            believed += 1;
            // What was followed ahead is followed back.
            assert!(
                size < 0 || life.doubt().is_none(),
                "life {life_no}, off {size}"
            );
        }
        for _ in 0..5 {
            life.step(random(DAY));
            assert!(life.deleting_ahead_by() <= 0, "life {life_no}, off {size}");
            life.closed(random(3 * DAY));
            assert!(life.deleting_ahead_by() <= 0, "life {life_no}, off {size}");
        }
    }
    assert!(
        believed > 2_000 && refused > 2_000,
        "both kinds have to come up: {believed} believed, {refused} refused"
    );
}

impl Life {
    /// Nocturne runs for so long and looks at the clock only at the end, as
    /// after a sleep.
    fn step(&mut self, time: i64) -> i64 {
        self.truth += time;
        self.mono += time;
        self.look()
    }
}

/// The two clocks tick at different parts of a millisecond, and a storm of
/// log lines asks four times in each. What they tremble by must not add up.
#[test]
fn a_million_readings_in_a_few_minutes_move_the_time_for_deleting_by_those_minutes() {
    for lag in [0, 40 * DAY] {
        let mut count = Count::from_evidence(START - lag, 0);
        count.read(START, 0);
        let before = count.for_deleting().unwrap();
        for quarter in 1..=1_000_000_i64 {
            let micros = quarter * 250;
            count.read(START + (micros + 600) / 1_000, micros / 1_000);
        }
        let went_by = 250_000;
        let moved = count.for_deleting().unwrap() - before;
        let expected = if lag == 0 {
            went_by
        } else {
            (1 + CATCH_UP) * went_by
        };
        assert!(
            (moved - expected).abs() <= 2,
            "with a lag of {} days it moved by {moved} ms, not {expected}",
            lag / DAY
        );
    }
}

#[test]
fn half_a_year_closed_asks_once_and_goes_on_counting_until_it_is_answered() {
    let mut life = Life::new();
    let stopped = life.truth;
    assert_eq!(life.closed(180 * DAY), stopped);
    assert_eq!(life.doubt(), Some(Doubt::Ahead));
    assert_eq!(life.run(HOUR), stopped + HOUR);
    assert_eq!(life.closed(HOUR), stopped + HOUR);
    assert_eq!(life.doubt(), Some(Doubt::Ahead));

    let asked = life.wall();
    let status = life.count.confirm(asked, life.wall(), life.mono).unwrap();
    assert_eq!((status.doubt, status.kept_longer_ms), (None, 0));
    assert_eq!(life.look(), life.truth);
    assert_eq!(life.closed(DAY), life.truth);
    assert_eq!(life.doubt(), None, "answered is answered");
}

/// A server that was switched off for three months is right about the date,
/// and nobody sits in front of it to say so.
#[test]
fn a_clock_ahead_after_a_pause_is_followed_when_it_has_run_evenly_for_three_days() {
    let mut life = Life::new();
    life.closed(90 * DAY);
    assert_eq!(life.doubt(), Some(Doubt::Ahead));
    let sure = life.count.own.unwrap().sure;
    // Switched off each night: what counts is the time it ran.
    for _ in 0..7 {
        life.run(10 * HOUR);
        assert_eq!(life.doubt(), Some(Doubt::Ahead));
        life.closed(14 * HOUR);
    }
    assert_eq!(life.run(2 * HOUR), life.truth);
    assert_eq!(life.doubt(), None);
    assert_eq!(life.count.ended, Some(Ended::Settled));
    // Nothing is deleted for it at once.
    assert_eq!(life.count.own.unwrap().sure, sure + SETTLED_MS);
}

#[test]
fn a_clock_that_is_moved_while_it_is_doubted_has_to_run_evenly_from_there() {
    let mut life = Life::new();
    life.closed(90 * DAY);
    life.run(2 * DAY + 20 * HOUR);
    life.off = 11 * MINUTE;
    life.run(2 * DAY + 20 * HOUR);
    assert_eq!(life.doubt(), Some(Doubt::Ahead));
    // Set back while Nocturne was closed: not a clock that went on.
    life.off = -DAY;
    life.closed(HOUR);
    life.run(2 * DAY + 20 * HOUR);
    assert_eq!(life.doubt(), Some(Doubt::Ahead));
    life.run(5 * HOUR);
    assert_eq!(life.doubt(), None);
}

#[test]
fn what_lags_after_a_holiday_is_made_up_while_nocturne_runs() {
    let mut life = Life::new();
    life.closed(31 * DAY);
    let lag = |life: &Life| life.count.status(life.wall()).kept_longer_ms;
    assert_eq!(lag(&life), 30 * DAY);
    life.run(5 * DAY);
    assert_eq!(lag(&life), 20 * DAY);
    life.run(10 * DAY);
    assert_eq!(lag(&life), 0);
    life.run(10 * DAY);
    assert_eq!(life.deleting_ahead_by(), -SLACK_MS, "and no further");
}

/// The computer on a desk: eight hours on working days. It must not keep its
/// records a little longer each week, for ever.
#[test]
fn office_hours_do_not_add_up() {
    let mut life = Life::new();
    for _ in 0..52 {
        for day in 0..5 {
            life.run(8 * HOUR);
            life.closed(if day < 4 { 16 * HOUR } else { 64 * HOUR });
        }
    }
    let lag = life.count.status(life.wall()).kept_longer_ms;
    assert!(lag < 2 * DAY, "{} hours after a year", lag / HOUR);
}

/// On Windows the monotonic clock goes on while the computer sleeps.
#[test]
fn three_weeks_asleep_ask_nobody_when_the_count_went_on() {
    let mut life = Life::new();
    assert_eq!(life.step(21 * DAY), life.truth);
    assert_eq!(life.doubt(), None);
    assert_eq!(life.deleting_ahead_by(), -SLACK_MS);
}

#[test]
fn a_computer_twenty_days_ahead_after_a_pause_is_followed_back_at_once_when_it_is_corrected() {
    let mut life = Life::new();
    life.off = 20 * DAY;
    assert_eq!(life.closed(2 * DAY), life.wall(), "a pause like any other");
    life.run(20 * HOUR);
    assert!(life.deleting_ahead_by() <= 0);
    life.off = 0;
    assert_eq!(life.look(), life.truth);
    assert_eq!(life.doubt(), None);
    assert!(life.deleting_ahead_by() <= 0);
}

#[test]
fn the_time_that_is_sure_is_never_later_than_the_time_nocturne_goes_by() {
    let mut life = Life::new();
    for off in [2 * DAY, -2 * DAY, 2 * DAY, 0, HOUR, 0] {
        life.off = off;
        life.look();
        let own = life.count.own.unwrap();
        assert!(own.sure <= own.now, "{off}: {own:?}");
    }
}

#[test]
fn a_new_installation_on_a_computer_before_this_was_written_counts_nothing() {
    let mut count = Count::new();
    let wall = year(2015);
    assert_eq!(count.read(wall, 0), wall);
    let status = count.status(wall);
    assert_eq!(
        (status.doubt, status.counted, status.can_confirm),
        (Some(Doubt::Behind), None, false)
    );
    assert_eq!(count.for_deleting(), None, "nothing is known to be old");
    assert!(count.saved().is_none(), "nor is it worth keeping");
    assert_eq!(count.confirm(wall, wall, 1).unwrap_err().code, "conflict");

    assert_eq!(count.read(START, 2), START);
    assert_eq!(count.status(START).doubt, None);
}

#[test]
fn a_confirmed_date_is_gone_by_and_one_that_changed_since_it_was_shown_is_refused() {
    let mut life = Life::new();
    life.off = 30 * DAY;
    life.look();
    let shown = life.wall();
    life.off = 300 * DAY;
    let refused = life
        .count
        .confirm(shown, life.wall(), life.mono)
        .unwrap_err();
    assert_eq!(refused.code, "conflict");
    assert!(refused.message.contains("has changed"), "{refused}");
    assert_eq!(life.doubt(), Some(Doubt::Ahead));

    let shown = life.wall();
    life.step(50 * MINUTE);
    life.count.confirm(shown, life.wall(), life.mono).unwrap();
    assert_eq!(life.look(), life.wall());
    assert_eq!(
        life.count.for_deleting(),
        Some(life.wall() - SLACK_MS),
        "this press is the way to a large deletion"
    );
}

fn line(store: &Store, stream: &str, ts: i64) {
    store
        .log_append(&crate::store::LogEntry {
            id: 0,
            ts,
            stream: stream.into(),
            device_id: None,
            severity: Some(6),
            source: "test".into(),
            message: "something happened".into(),
            body: None,
        })
        .unwrap();
}

#[test]
fn the_first_start_of_this_version_goes_on_from_the_newest_entry_and_judges_the_computer_by_it() {
    let store = Store::in_memory().unwrap();
    assert_eq!(newest_on_record(&store, START).unwrap(), None);
    line(&store, "audit", START - 5 * DAY);
    line(&store, "audit", START);
    let nine_years_on = START + 9 * 365 * DAY;
    assert_eq!(
        newest_on_record(&store, nine_years_on).unwrap(),
        Some(START)
    );

    let mut count = Count::from_evidence(START, 0);
    assert_eq!(count.read(nine_years_on, 10), START + 10);
    assert_eq!(count.doubt, Some(Doubt::Ahead));
    // An update after six weeks is a pause like any other.
    let mut count = Count::from_evidence(START, 0);
    assert_eq!(count.read(START + 42 * DAY, 10), START + 42 * DAY);
    assert_eq!(count.doubt, None);
}

/// A server nobody touches for three months writes no audit entry, and its
/// update must not ask whether today is today.
#[test]
fn what_was_measured_or_received_says_what_time_it_is_as_well() {
    let store = Store::in_memory().unwrap();
    line(&store, "audit", START - 90 * DAY);
    line(&store, "syslog", START - 4 * DAY);
    assert_eq!(
        newest_on_record(&store, START).unwrap(),
        Some(START - 4 * DAY)
    );
    let quiet = store.series_id("dev1", "up", "").unwrap();
    store.series_id("dev1", "cpu.pct", "").unwrap();
    store
        .samples_insert(&[(quiet, START - DAY, 1.0), (quiet, START - 2 * DAY, 1.0)])
        .unwrap();
    assert_eq!(newest_on_record(&store, START).unwrap(), Some(START - DAY));
}

/// An hour of a wrong clock under an earlier version left dates of 2036. An
/// update of a computer that is right by now does not go on from there.
#[test]
fn a_date_that_has_not_come_is_no_evidence() {
    let store = Store::in_memory().unwrap();
    line(&store, "audit", START);
    line(&store, "audit", START + 9 * 365 * DAY);
    let series = store.series_id("dev1", "up", "").unwrap();
    store
        .samples_insert(&[(series, START + 9 * 365 * DAY, 1.0)])
        .unwrap();
    assert_eq!(newest_on_record(&store, START + HOUR).unwrap(), Some(START));
    // Unless the computer itself cannot be right: then nothing says which is.
    assert_eq!(
        newest_on_record(&store, year(2015)).unwrap(),
        Some(START + 9 * 365 * DAY)
    );
}

#[test]
fn a_list_keeps_its_newest_and_a_date_that_has_not_come_pushes_nothing_out() {
    let now = START;
    let items = vec![
        ("2036", now + 9 * 365 * DAY),
        ("third", now - 3),
        ("just now", now),
        ("a moment ahead", now + MINUTE),
        ("second", now - 2),
    ];
    let let_go = |keep| -> Vec<&str> {
        surplus(items.clone(), keep, now, |item| item.1)
            .into_iter()
            .map(|item| item.0)
            .collect()
    };
    assert_eq!(let_go(4), Vec::<&str>::new());
    assert_eq!(let_go(3), ["third"]);
    assert_eq!(let_go(1), ["third", "second", "just now"]);
    assert_eq!(let_go(0).len(), 4);
}

#[test]
fn days_are_named_as_a_calendar_names_them() {
    for (at, text) in [
        (0, "1 January 1970"),
        (WRITTEN, "1 December 2026"),
        (WRITTEN - 1, "30 November 2026"),
        (951_782_400_000, "29 February 2000"),
        (2_086_560_000_000, "14 February 2036"),
    ] {
        assert_eq!(day_text(at), text);
    }
}
