//! Random lives of customers, held against a reckoning done on paper.
//!
//! Plans are sold, amended, moved to another tariff, ended, taken back and
//! closed with the account, and billed by the month, by days, one plan at a
//! time and in runs, while the business changes its offset from UTC. Beside
//! each step stands a book of this file's own, kept in dates: which terms
//! were agreed for which days, and which bill has charged each. It shares
//! nothing with the engine but the questions put to it through `App::rpc`.
//!
//! What has to hold, whatever the order:
//!
//! * no day of a plan is on two bills that count;
//! * a bill, and a run, either charges a day of the period or names it;
//! * a day is charged at the terms that were in force on it, and a whole
//!   month at one price comes to that price;
//! * what was issued never changes.
//!
//! The dates all lie in the past, so every run of this test is the same one.
//! `NOCTURNE_ISP_HISTORIES=10000 cargo test -p nocturne-isp --test histories`
//! lives that many. What is agreed for a day still to come cannot be lived in
//! the past: a second test lives the same histories around today. Its days
//! are others tomorrow, so it is run by hand, with `-- --ignored`.

mod common;

use std::collections::BTreeMap;

use chrono::{Datelike, Days, NaiveDate};
use common::{Isp, list};
use serde_json::{Value, json};

/// Customers of one ISP, who share its runs and its calendar.
const CUSTOMERS: usize = 25;
/// What happens to each of them, in rounds.
const ROUNDS: usize = 14;
/// Over how many days the things that happen are spread.
const DAYS: u64 = 500;

/// A generator of its own (splitmix64): the seed is the whole story.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % sides
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[usize::try_from(self.roll(from.len() as u64)).expect("small")]
    }
}

fn date(text: &str) -> NaiveDate {
    text.parse().unwrap_or_else(|_| panic!("a date: {text}"))
}

fn plus(day: NaiveDate, days: u64) -> NaiveDate {
    day.checked_add_days(Days::new(days)).expect("a day")
}

fn until(first: NaiveDate, last: NaiveDate) -> impl Iterator<Item = NaiveDate> {
    first.iter_days().take_while(move |day| *day <= last)
}

fn month_end(day: NaiveDate) -> NaiveDate {
    until(day, plus(day, 31))
        .take_while(|other| other.month() == day.month())
        .last()
        .expect("a day")
}

/// The day an instant falls on, so many minutes ahead of UTC.
fn day_at(instant: &Value, offset_minutes: i64) -> NaiveDate {
    let moved = instant.as_i64().expect("an instant") + offset_minutes * 60_000;
    let epoch = date("1970-01-01");
    let days = moved.div_euclid(86_400_000);
    epoch
        .checked_add_signed(chrono::TimeDelta::days(days))
        .expect("a day")
}

/// So much of a price, half a unit rounded up, as on a calculator.
fn part(price: i64, days: i64, of: i64) -> i64 {
    (2 * price * days + of).div_euclid(2 * of)
}

#[derive(Clone, Debug)]
struct Terms {
    id: String,
    first: NaiveDate,
    /// The last day they were agreed for; `None` while they go on.
    last: Option<NaiveDate>,
    /// Ended on the very day that was its last, and not when that is over.
    over: bool,
    mbit: i64,
    price: i64,
    period: &'static str,
}

impl Terms {
    /// In force, or still to begin: what the engine calls active.
    fn goes_on(&self, today: NaiveDate) -> bool {
        !self.over && self.last.is_none_or(|last| last >= today)
    }

    fn on(&self, day: NaiveDate) -> bool {
        self.first <= day && self.last.is_none_or(|last| day <= last)
    }
}

/// A plan on paper.
#[derive(Debug, Default)]
struct Plan {
    /// Oldest first, and only those that had a day.
    terms: Vec<Terms>,
    /// Terms that were agreed and never had one.
    never: Vec<String>,
    /// Which bill has charged a day, and for how much a whole period.
    charged: BTreeMap<NaiveDate, (String, i64)>,
}

impl Plan {
    fn on(&self, day: NaiveDate) -> Option<&Terms> {
        self.terms.iter().find(|terms| terms.on(day))
    }

    fn is(&self, id: &str) -> bool {
        self.terms.iter().any(|terms| terms.id == id) || self.never.iter().any(|known| known == id)
    }

    /// Days of a period that no bill has, with the terms they are at.
    fn open(&self, first: NaiveDate, last: NaiveDate, monthly: bool) -> Vec<NaiveDate> {
        until(first, last)
            .filter(|day| !self.charged.contains_key(day))
            .filter(|day| {
                self.on(*day)
                    .is_some_and(|terms| (terms.period == "monthly") == monthly)
            })
            .collect()
    }
}

#[derive(Debug)]
struct Customer {
    id: String,
    currency: &'static str,
    state: &'static str,
    plans: Vec<Plan>,
    /// Every invoice that was issued, as it was then.
    sent: BTreeMap<String, Value>,
    drafts: Vec<String>,
    story: Vec<String>,
}

/// What the whole test came across, so that a generator that stopped making
/// interesting histories fails instead of passing.
#[derive(Debug, Default)]
struct Seen {
    bills: usize,
    refused: BTreeMap<String, usize>,
    steps: BTreeMap<&'static str, usize>,
    months_on_one_bill: usize,
    months_on_several: usize,
    own_periods: usize,
    left_out_by_name: usize,
}

const TARIFFS: [(&str, &str, i64, &str, i64, &str); 10] = [
    ("Home", "IQD", 50, "flat", 35_000, "monthly"),
    ("Shop", "IQD", 20, "per_mbit", 1_333, "monthly"),
    ("Tower", "IQD", 100, "flat", 100_001, "monthly"),
    ("School", "IQD", 30, "flat", 250_000, "quarterly"),
    ("Mosque", "IQD", 10, "flat", 365_000, "yearly"),
    ("Basic", "USD", 10, "flat", 2_501, "monthly"),
    ("Office", "USD", 15, "per_mbit", 437, "monthly"),
    ("Cent", "USD", 5, "flat", 1, "monthly"),
    ("Hotel", "USD", 80, "flat", 29_999, "quarterly"),
    ("Bank", "USD", 200, "flat", 199_999, "yearly"),
];

fn period_price(tariff: &(&str, &str, i64, &str, i64, &str)) -> i64 {
    if tariff.3 == "flat" {
        tariff.4
    } else {
        tariff.4 * tariff.2
    }
}

/// Write a bill into the paper book, refusing what may not be on it.
fn take_in(customer: &mut Customer, invoice: &Value, seen: &mut Seen) {
    let told = format!("{:#?}\n{invoice:#}", customer.story);
    let id = invoice["id"].as_str().expect("an id").to_string();
    let offset = invoice["utc_offset_minutes"].as_i64().expect("an offset");
    let lines = list(&invoice["lines"]);
    let sum: i64 = lines
        .iter()
        .map(|line| line["amount"]["minor"].as_i64().expect("whole units"))
        .sum();
    assert_eq!(invoice["total"]["minor"], json!(sum), "{told}");
    // Rounded to what there are notes for, and by less than the next one.
    if let Some(step) = invoice["rounding"].as_i64() {
        let off: i64 = lines
            .iter()
            .filter(|line| line["kind"] == "rounding")
            .map(|line| line["amount"]["minor"].as_i64().expect("whole units"))
            .sum();
        assert!(sum % step == 0 || sum < step, "{told}");
        assert!(2 * off.abs() <= step, "{told}");
    }
    let window = (
        day_at(&invoice["period_start"], offset),
        day_at(&invoice["period_end"], offset)
            .pred_opt()
            .expect("the day before"),
    );
    // plan, price, and the last day of the month the days are parts of.
    type Same = (usize, i64, NaiveDate);
    let mut stretches: Vec<(Same, NaiveDate, NaiveDate, i64, i64)> = Vec::new();
    for line in lines.iter().filter(|line| line["kind"] == "subscription") {
        let terms_id = line["subscription_id"].as_str().expect("a plan");
        let first = day_at(&line["period_start"], offset);
        let last = day_at(&line["period_end"], offset)
            .pred_opt()
            .expect("the day before");
        let at = customer
            .plans
            .iter()
            .position(|plan| plan.is(terms_id))
            .unwrap_or_else(|| panic!("a plan nobody sold: {told}"));
        let plan = &mut customer.plans[at];
        let mut price = 0;
        let mut monthly = true;
        for day in until(first, last) {
            let terms = plan
                .on(day)
                .unwrap_or_else(|| panic!("charged for {day}, on no plan: {told}"));
            assert_eq!(terms.id, terms_id, "{day} is a day of other terms: {told}");
            price = terms.price;
            monthly = terms.period == "monthly";
            if let Some((other, _)) = plan.charged.insert(day, (id.clone(), price)) {
                panic!("{day} is on {other} and on this one: {told}");
            }
        }
        let amount = line["amount"]["minor"].as_i64().expect("whole units");
        let days = (last - first).num_days() + 1;
        if monthly {
            // A month is one of the calendar's, or the one the bill is for:
            // from the 14th to the 13th is a month somebody asked for.
            let (begins, ends) = if invoice["span"] == "monthly" {
                window
            } else {
                (first.with_day(1).expect("the 1st"), month_end(first))
            };
            assert!(
                begins <= first && last <= ends,
                "one line, one month: {told}"
            );
            let of = (ends - begins).num_days() + 1;
            let key = (at, price, ends);
            match stretches.last_mut() {
                Some((same, _, end, sum, _)) if *same == key && plus(*end, 1) == first => {
                    *end = last;
                    *sum += amount;
                }
                _ => stretches.push((key, first, last, amount, of)),
            }
            // Parts that are rounded together differ from the sum on a
            // calculator by less than one unit each.
            assert!((amount - part(price, days, of)).abs() <= 1, "{told}");
        } else {
            seen.own_periods += 1;
            let of = line["prorated"]["period_days"].as_i64().unwrap_or(days);
            assert!(
                (89..=92).contains(&of) || (365..=366).contains(&of),
                "a quarter or a year of {of} days: {told}"
            );
            assert!((amount - part(price, days, of)).abs() <= 1, "{told}");
        }
        if let Some(whole) = line["full_period_price"]["minor"].as_i64() {
            assert_eq!(whole, price, "the price of those terms: {told}");
        }
    }
    for ((_, price, _), first, last, amount, of) in &stretches {
        let days = (*last - *first).num_days() + 1;
        assert_eq!(
            *amount,
            part(*price, days, *of),
            "{first} to {last} is {days} of {of} days at {price}: {told}"
        );
    }
    seen.bills += 1;
}

/// The rows under this key in an answer: beside its reason in a run, and in
/// the details of a refusal.
fn rows(answer: &Value, key: &str) -> Vec<Value> {
    [&answer[key], &answer["details"][key]]
        .into_iter()
        .filter_map(Value::as_array)
        .flatten()
        .cloned()
        .collect()
}

/// Every day of the period that is on no bill after this answer is named in
/// it: the plan and the day, or the plan and that it is billed for a quarter
/// or a year of its own.
fn nothing_is_passed_over(
    customer: &Customer,
    first: NaiveDate,
    last: NaiveDate,
    only: Option<usize>,
    answer: &Value,
    seen: &mut Seen,
) {
    let unbilled = rows(answer, "unbilled");
    let mut apart = rows(answer, "skipped");
    apart.extend(rows(answer, "skipped_subscriptions"));
    for (at, plan) in customer.plans.iter().enumerate() {
        if only.is_some_and(|only| only != at) {
            continue;
        }
        let of_it = |row: &&Value| plan.is(row["subscription_id"].as_str().expect("an id"));
        let named = |day: NaiveDate| {
            unbilled.iter().filter(of_it).any(|row| {
                let end = |key: &str| date(row[key].as_str().expect("a day"));
                end("first_day") <= day && day <= end("last_day")
            })
        };
        let billed_apart = apart
            .iter()
            .filter(of_it)
            .any(|row| row["code"] == "own_period");
        for (monthly, left) in [
            (true, plan.open(first, last, true)),
            (false, plan.open(first, last, false)),
        ] {
            for day in left {
                assert!(
                    named(day) || (!monthly && billed_apart),
                    "{day} is on no bill and nobody is told: {answer:#}\n{:#?}\n{plan:#?}",
                    customer.story
                );
                seen.left_out_by_name += 1;
            }
        }
    }
}

/// What the customer's page says of a plan, against the paper: its days, the
/// last one on a bill, and how many of them are on none.
fn how_far_it_is_billed(customer: &Customer, plan: &Plan, standing: &Value, today: NaiveDate) {
    let found = list(&standing["plans"])
        .into_iter()
        .find(|row| plan.is(row["subscription_id"].as_str().expect("an id")));
    let (Some(first), Some(last)) = (plan.terms.first(), plan.terms.last()) else {
        assert!(found.is_none(), "{standing:#}\n{:#?}", customer.story);
        return;
    };
    let told = format!("{found:#?}\n{:#?}\n{plan:#?}", customer.story);
    let found = found.unwrap_or_else(|| panic!("a plan is not mentioned: {told}"));
    assert_eq!(found["first_day"], json!(first.first), "{told}");
    assert_eq!(found["last_day"], json!(last.last), "{told}");
    let billed = || plan.charged.keys();
    assert_eq!(found["billed_to"], json!(billed().next_back()), "{told}");
    if first.period != "monthly" {
        // Proposed from a quarter or a year of its own, which this book
        // does not count.
        return;
    }
    // Entered today and begun long ago: from this month on, or from the
    // first bill when one was made for the time before.
    let this_month = today.with_day(1).expect("the 1st");
    let from = billed()
        .next()
        .map_or(this_month, |day| this_month.min(*day));
    let open: Vec<NaiveDate> = until(from, last.last.unwrap_or(today))
        .filter(|day| plan.on(*day).is_some() && !plan.charged.contains_key(day))
        .collect();
    let expected = open
        .first()
        .zip(open.last())
        .map(|(first, last)| json!({"first_day": first, "last_day": last, "days": open.len()}));
    assert_eq!(found["unbilled"], json!(expected), "{told}");
}

struct Business {
    isp: Isp,
    tariffs: Vec<String>,
    customers: Vec<Customer>,
    dice: Dice,
    seen: Seen,
    /// Every plan day lies on or after the first and before the second.
    from: NaiveDate,
    days: u64,
    today: NaiveDate,
}

impl Business {
    /// Which terms of a plan something happens to: the latest mostly, and
    /// sometimes ones that others follow.
    fn any_terms(&mut self, who: usize, which: usize) -> Option<usize> {
        let count = self.customers[who].plans[which].terms.len();
        let last = count.checked_sub(1)?;
        Some(match self.dice.roll(3) {
            0 => usize::try_from(self.dice.roll(count as u64)).expect("small"),
            _ => last,
        })
    }

    fn day(&mut self) -> NaiveDate {
        // A third of the time on an edge of a month, where the faults live.
        let day = plus(self.from, self.dice.roll(self.days));
        match self.dice.roll(6) {
            0 => month_end(day),
            1 => plus(month_end(day), 1),
            _ => day,
        }
    }

    async fn sell(&mut self, who: usize) {
        let first = self.day();
        let currency = self.customers[who].currency;
        let of_theirs: Vec<usize> = (0..TARIFFS.len())
            .filter(|&at| TARIFFS[at].1 == currency)
            .collect();
        let tariff = *self.dice.pick(&of_theirs);
        let customer = &mut self.customers[who];
        let params = json!({"customer_id": customer.id, "tariff_id": self.tariffs[tariff],
                            "first_day": first});
        let sold = self.isp.rpc("isp.subscription.create", params).await;
        customer
            .story
            .push(format!("sold {} from {first}", TARIFFS[tariff].0));
        if customer.state == "cancelled" {
            assert_eq!(sold.expect_err("a closed account").code, "conflict");
            return;
        }
        let sold = sold.expect("a plan can be sold");
        customer.plans.push(Plan {
            terms: vec![Terms {
                id: sold["subscription"]["id"].as_str().expect("an id").into(),
                first,
                last: None,
                over: false,
                mbit: TARIFFS[tariff].2,
                price: period_price(&TARIFFS[tariff]),
                period: TARIFFS[tariff].5,
            }],
            ..Plan::default()
        });
    }

    async fn amend(&mut self, who: usize, which: usize) {
        let day = self.day();
        let today = self.today;
        let currency = self.customers[who].currency;
        let of_theirs: Vec<usize> = (0..TARIFFS.len())
            .filter(|&at| TARIFFS[at].1 == currency)
            .collect();
        let tariff = *self.dice.pick(&of_theirs);
        let Some(at) = self.any_terms(who, which) else {
            return;
        };
        let customer = &mut self.customers[who];
        let plan = &mut customer.plans[which];
        let before = plan.terms[at].clone();
        let params = json!({"id": before.id, "tariff_id": self.tariffs[tariff], "first_day": day});
        let amended = self.isp.rpc("isp.subscription.amend", params).await;
        customer.story.push(format!(
            "plan {which}, terms {at}, to {} from {day}",
            TARIFFS[tariff].0
        ));
        let can = before.goes_on(today) && before.on(day);
        let amended = match amended {
            Ok(amended) => amended,
            Err(refused) => {
                // Ended, outside its days, or on those terms already.
                assert!(
                    !can || refused.message.contains("already"),
                    "{refused:?} {:#?}",
                    customer.story
                );
                return;
            }
        };
        assert!(can, "{amended:#} {:#?}", customer.story);
        let terms = Terms {
            id: amended["subscription"]["id"]
                .as_str()
                .expect("an id")
                .into(),
            first: day,
            // What was to follow the old terms follows these.
            last: before.last,
            over: false,
            mbit: TARIFFS[tariff].2,
            price: period_price(&TARIFFS[tariff]),
            period: TARIFFS[tariff].5,
        };
        if day == before.first {
            plan.never.push(before.id);
            plan.terms[at] = terms;
        } else {
            plan.terms[at].last = day.pred_opt();
            plan.terms.insert(at + 1, terms);
        }
    }

    async fn end(&mut self, who: usize, which: usize) {
        let day = self.day();
        let today = self.today;
        let Some(at) = self.any_terms(who, which) else {
            return;
        };
        let customer = &mut self.customers[who];
        let plan = &mut customer.plans[which];
        let terms = plan.terms[at].clone();
        let ended = self
            .isp
            .rpc(
                "isp.subscription.end",
                json!({"id": terms.id, "last_day": day, "reason": "left"}),
            )
            .await;
        customer
            .story
            .push(format!("plan {which}, terms {at}, ends {day}"));
        let can = terms.goes_on(today)
            && day >= terms.first
            && plan.terms.get(at + 1).is_none_or(|next| day < next.first);
        match ended {
            Ok(ended) => {
                assert!(can, "{ended:#} {:#?}", customer.story);
                plan.terms[at].last = Some(day);
                plan.terms[at].over = day == today;
                let gone = plan.terms.split_off(at + 1);
                plan.never.extend(gone.into_iter().map(|terms| terms.id));
                // What a bill charged for after it is said, to the day.
                let beyond: i64 = list(&ended["closing"]["beyond"])
                    .iter()
                    .map(|stretch| stretch["days"].as_i64().expect("days"))
                    .sum();
                let paper = plan.charged.range(plus(day, 1)..).count();
                assert_eq!(beyond, i64::try_from(paper).expect("few"), "{ended:#}");
            }
            Err(refused) => assert!(!can, "{refused:?} {:#?}", customer.story),
        }
    }

    async fn undo(&mut self, who: usize, which: usize) {
        let today = self.today;
        let Some(at) = self.any_terms(who, which) else {
            return;
        };
        let customer = &mut self.customers[who];
        let plan = &mut customer.plans[which];
        let terms = &plan.terms[at];
        let undone = self
            .isp
            .rpc(
                "isp.subscription.end",
                json!({"id": terms.id, "undo": true}),
            )
            .await;
        customer
            .story
            .push(format!("plan {which}, terms {at}, go on"));
        let can = terms.last.is_some()
            && customer.state != "cancelled"
            && plan.terms[at + 1..].iter().all(|next| next.first > today);
        match undone {
            Ok(undone) => {
                assert!(can, "{undone:#} {:#?}", customer.story);
                plan.terms[at].last = None;
                plan.terms[at].over = false;
                let gone = plan.terms.split_off(at + 1);
                plan.never.extend(gone.into_iter().map(|terms| terms.id));
            }
            Err(refused) => assert!(!can, "{refused:?} {:#?}", customer.story),
        }
    }

    async fn close(&mut self, who: usize) {
        let today = self.today;
        let day = self.day().min(today);
        let customer = &mut self.customers[who];
        self.isp
            .ok(
                "isp.customer.state",
                json!({"id": customer.id, "state": "cancelled", "last_day": day}),
            )
            .await;
        customer.story.push(format!("cancelled, gone on {day}"));
        customer.state = "cancelled";
        for plan in &mut customer.plans {
            // One that somebody ended has the day it was given.
            let runs_after =
                |terms: &Terms| terms.goes_on(today) && terms.last.is_none_or(|last| last > day);
            if !plan.terms.iter().any(runs_after) {
                continue;
            }
            let (had, never): (Vec<Terms>, Vec<Terms>) =
                plan.terms.drain(..).partition(|terms| terms.first <= day);
            plan.never.extend(never.into_iter().map(|terms| terms.id));
            plan.terms = had;
            for terms in &mut plan.terms {
                if terms.last.is_none_or(|last| last > day) {
                    terms.last = Some(day);
                    terms.over = day == today;
                }
            }
        }
    }

    async fn state(&mut self, who: usize, state: &'static str) {
        let customer = &mut self.customers[who];
        let params = json!({"id": customer.id, "state": state});
        self.isp.ok("isp.customer.state", params).await;
        customer.story.push(state.to_string());
        customer.state = state;
    }

    /// A bill for a month or for some days, of everything or of one plan.
    async fn draft(&mut self, who: usize, only: Option<usize>) {
        let first = self.day();
        let (first, last, mut params) = if self.dice.roll(2) == 0 {
            let last = plus(first, self.dice.roll(50));
            (first, last, json!({"first_day": first, "last_day": last}))
        } else {
            let first = first.with_day(1).expect("the 1st");
            let month = first.format("%Y-%m").to_string();
            (first, month_end(first), json!({"month": month}))
        };
        let customer = &mut self.customers[who];
        params["customer_id"] = json!(customer.id);
        if let Some(terms) = only.and_then(|at| customer.plans[at].terms.last()) {
            params["subscription_id"] = json!(terms.id);
        } else if only.is_some() {
            return;
        }
        customer
            .story
            .push(format!("billed {first} to {last}, plan {only:?}"));
        match self.isp.rpc("isp.invoice.draft", params).await {
            Ok(drafted) => {
                take_in(customer, &drafted["invoice"], &mut self.seen);
                let id = drafted["invoice"]["id"].as_str().expect("an id");
                customer.drafts.push(id.to_string());
                nothing_is_passed_over(customer, first, last, only, &drafted, &mut self.seen);
            }
            Err(refused) => {
                let named = json!({"message": refused.message, "details": refused.details});
                *self
                    .seen
                    .refused
                    .entry(named["details"]["reason"].to_string())
                    .or_default() += 1;
                nothing_is_passed_over(customer, first, last, only, &named, &mut self.seen);
            }
        }
    }

    /// The next bill the engine itself proposes for a plan.
    async fn next_own(&mut self, who: usize, which: usize) {
        let customer = &mut self.customers[who];
        let Some(terms) = customer.plans[which].terms.last() else {
            return;
        };
        customer.story.push(format!("the next of plan {which}"));
        let params = json!({"customer_id": customer.id, "subscription_id": terms.id});
        if let Ok(drafted) = self.isp.rpc("isp.invoice.draft", params).await {
            take_in(customer, &drafted["invoice"], &mut self.seen);
            let id = drafted["invoice"]["id"].as_str().expect("an id");
            customer.drafts.push(id.to_string());
        }
    }

    async fn run(&mut self, first: NaiveDate) {
        let last = month_end(first);
        let month = first.format("%Y-%m").to_string();
        let ticked: Vec<String> = self
            .customers
            .iter()
            .filter(|customer| customer.state == "suspended" && self.dice.roll(3) > 0)
            .map(|customer| customer.id.clone())
            .collect();
        let issue = self.dice.roll(2) == 0;
        let preview = self
            .isp
            .ok(
                "isp.invoice.run",
                json!({"month": month, "suspended_ids": ticked}),
            )
            .await;
        let run = self
            .isp
            .ok(
                "isp.invoice.run",
                json!({"month": month, "suspended_ids": ticked, "dry_run": false, "issue": issue}),
            )
            .await;
        assert_eq!(preview["totals"], run["totals"], "what was shown was done");
        for customer in &mut self.customers {
            customer
                .story
                .push(format!("the run of {month}, issue: {issue}"));
            let of = |rows: &Value| -> Vec<Value> {
                list(rows)
                    .into_iter()
                    .filter(|row| row["customer_id"] == json!(customer.id))
                    .collect()
            };
            let (billed, skipped) = (of(&run["invoices"]), of(&run["skipped"]));
            let had = customer
                .plans
                .iter()
                .any(|plan| until(first, last).any(|day| plan.on(day).is_some()));
            assert_eq!(
                billed.len() + skipped.len(),
                usize::from(had || customer.state == "active"),
                "{month}: named once, or had nothing to do with it: {:#?}",
                customer.story
            );
            if let Some(row) = billed.first() {
                let id = row["invoice_id"].as_str().expect("an id");
                let invoice = self.isp.ok("isp.invoice.get", json!({"id": id})).await;
                take_in(customer, &invoice, &mut self.seen);
                if issue && row["not_issued"].is_null() {
                    customer.sent.insert(id.to_string(), invoice);
                } else {
                    customer.drafts.push(id.to_string());
                }
                nothing_is_passed_over(customer, first, last, None, row, &mut self.seen);
            }
            if let Some(row) = skipped.first() {
                if row["code"] == "suspended" {
                    assert!(customer.state == "suspended" && !ticked.contains(&customer.id));
                    continue;
                }
                nothing_is_passed_over(customer, first, last, None, row, &mut self.seen);
            }
        }
    }

    async fn issue_or_void(&mut self, who: usize) {
        let customer = &mut self.customers[who];
        let Some(id) = customer.drafts.pop() else {
            return;
        };
        if self.dice.roll(3) == 0 {
            customer.story.push("the last draft voided".to_string());
            self.isp
                .ok("isp.invoice.void", json!({"id": id, "reason": "wrong"}))
                .await;
            for plan in &mut customer.plans {
                plan.charged.retain(|_, (bill, _)| *bill != id);
            }
        } else if self
            .isp
            .rpc("isp.invoice.issue", json!({"id": id}))
            .await
            .is_ok()
        {
            let sent = self.isp.ok("isp.invoice.get", json!({"id": id})).await;
            customer.sent.insert(id, sent);
        }
    }

    async fn round(&mut self, number: usize) {
        for who in 0..self.customers.len() {
            let plans = self.customers[who].plans.len() as u64;
            let roll = self.dice.roll(24);
            if plans == 0 || roll < 3 {
                *self.seen.steps.entry("sell").or_default() += 1;
                self.sell(who).await;
                continue;
            }
            let which = usize::try_from(self.dice.roll(plans)).expect("small");
            let step = match roll {
                3..=6 => "amend",
                7..=8 => "end",
                9 => "undo",
                10 => "close",
                11 => "suspend",
                12..=13 => "open",
                14..=16 => "bill",
                17..=18 => "bill one",
                19 => "next",
                _ => "issue",
            };
            *self.seen.steps.entry(step).or_default() += 1;
            match step {
                "amend" => self.amend(who, which).await,
                "end" => self.end(who, which).await,
                "undo" => self.undo(who, which).await,
                "close" if number > ROUNDS / 2 => self.close(who).await,
                "suspend" if self.customers[who].state == "active" => {
                    self.state(who, "suspended").await;
                }
                "open" => self.state(who, "active").await,
                "bill" => self.draft(who, None).await,
                "bill one" => self.draft(who, Some(which)).await,
                "next" => self.next_own(who, which).await,
                _ => self.issue_or_void(who).await,
            }
        }
        if self.dice.roll(2) == 0 {
            let first = self.day().with_day(1).expect("the 1st");
            self.run(first).await;
        }
        if self.dice.roll(5) == 0 {
            // Around today the calendar stays: another offset is another
            // today, and this book has one.
            let offsets = if plus(self.from, DAYS) < self.today {
                &[0_i64, 180, 210, -480, 840, -720][..]
            } else {
                &[0_i64][..]
            };
            let offset = *self.dice.pick(offsets);
            let dinars = *self.dice.pick(&[0_i64, 250, 1000]);
            self.isp
                .ok(
                    "settings.set",
                    json!({"section": "isp", "value": {"utc_offset_minutes": offset,
                                                       "bill_rounding": {"IQD": dinars}}}),
                )
                .await;
        }
    }

    /// Terms that never had a day are let go on, as a script might ask: then
    /// they are refused, or the plan is still on one set of terms at a time.
    async fn bring_back_what_never_ran(&mut self) {
        for customer in &self.customers {
            for plan in &customer.plans {
                for id in &plan.never {
                    let asked = json!({"id": id, "undo": true});
                    if self.isp.rpc("isp.subscription.end", asked).await.is_err() {
                        continue;
                    }
                    let of_theirs = json!({"customer_id": customer.id});
                    let mut days: Vec<(NaiveDate, Option<NaiveDate>)> =
                        list(&self.isp.ok("isp.subscriptions", of_theirs).await)
                            .iter()
                            .filter(|row| plan.is(row["id"].as_str().expect("an id")))
                            .filter(|row| row["state"] == "active" || !row["last_day"].is_null())
                            .map(|row| {
                                (
                                    date(row["first_day"].as_str().expect("a day")),
                                    row["last_day"].as_str().map(date),
                                )
                            })
                            .collect();
                    days.sort();
                    for pair in days.windows(2) {
                        assert!(
                            pair[0].1.is_some_and(|last| last < pair[1].0),
                            "two sets of terms on one day: {days:?}\n{:#?}\n{plan:#?}",
                            customer.story
                        );
                    }
                }
            }
        }
    }

    /// A run for every month there was, and then the books are compared.
    async fn settle(&mut self) {
        let mut first = self.from.with_day(1).expect("the 1st");
        let last = plus(self.from, self.days + 40);
        while first <= last {
            self.run(first).await;
            first = plus(month_end(first), 1);
        }
        for customer in &self.customers {
            for (id, sent) in &customer.sent {
                let now = self.isp.ok("isp.invoice.get", json!({"id": id})).await;
                for key in ["number", "total", "lines", "period_start", "period_end"] {
                    assert_eq!(now[key], sent[key], "an issued invoice changed: {sent:#}");
                }
            }
            let read = self
                .isp
                .ok("isp.customer.get", json!({"id": customer.id}))
                .await;
            let standing = &read["billing"];
            let today = date(standing["today"].as_str().expect("a day"));
            // One plan is sold once, whatever was agreed for later.
            let sold: Vec<&Terms> = customer
                .plans
                .iter()
                .filter_map(|plan| plan.terms.iter().find(|terms| terms.goes_on(self.today)))
                .collect();
            assert_eq!(
                (&read["usage"]["subscriptions"], &read["usage"]["sold_mbit"]),
                (
                    &json!(sold.len()),
                    &if sold.is_empty() {
                        Value::Null
                    } else {
                        json!(sold.iter().map(|terms| terms.mbit).sum::<i64>())
                    }
                ),
                "{:#?}\n{:#?}",
                customer.story,
                customer.plans
            );
            for plan in &customer.plans {
                how_far_it_is_billed(customer, plan, standing, today);
                let mut months: BTreeMap<NaiveDate, Vec<(&String, i64)>> = BTreeMap::new();
                for (day, (bill, price)) in &plan.charged {
                    months
                        .entry(month_end(*day))
                        .or_default()
                        .push((bill, *price));
                }
                for (end, days) in months {
                    let whole = days.len() == usize::try_from(end.day()).expect("small");
                    let same = days.iter().all(|(_, price)| *price == days[0].1);
                    if whole && same {
                        if days.iter().all(|(bill, _)| *bill == days[0].0) {
                            self.seen.months_on_one_bill += 1;
                        } else {
                            self.seen.months_on_several += 1;
                        }
                    }
                }
            }
        }
    }
}

async fn live(seed: u64, from: NaiveDate) -> Seen {
    let isp = Isp::start(false, &[]).await;
    let mut tariffs = Vec::new();
    for (name, currency, mbit, unit, price, period) in TARIFFS {
        tariffs.push(isp.tariff(name, mbit, unit, price, currency, period).await);
    }
    let mut customers = Vec::new();
    for index in 0..CUSTOMERS {
        let currency = if index % 2 == 0 { "IQD" } else { "USD" };
        let name = format!("Customer {index}");
        customers.push(Customer {
            id: isp.customer(&name, currency, json!({})).await,
            currency,
            state: "active",
            plans: Vec::new(),
            sent: BTreeMap::new(),
            drafts: Vec::new(),
            story: vec![format!("seed {seed}, customer {index}")],
        });
    }
    let mut business = Business {
        isp,
        tariffs,
        customers,
        dice: Dice(seed),
        seen: Seen::default(),
        from,
        days: DAYS,
        today: chrono::Utc::now().date_naive(),
    };
    for number in 0..ROUNDS {
        business.round(number).await;
    }
    business.settle().await;
    business.bring_back_what_never_ran().await;
    business.seen
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn whatever_happens_to_a_plan_each_of_its_days_is_billed_once_or_named() {
    // A year and a half with the February of a leap year in it.
    live_them_all(date("2023-11-20")).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "its days are counted from today, so it is another test every day"]
async fn the_same_holds_for_what_is_agreed_for_days_still_to_come() {
    let today = chrono::Utc::now().date_naive();
    live_them_all(today - Days::new(DAYS / 2)).await;
}

async fn live_them_all(from: NaiveDate) {
    let histories: usize = std::env::var("NOCTURNE_ISP_HISTORIES")
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(150);
    let mut all = Seen::default();
    for seed in 0..histories.div_ceil(CUSTOMERS) as u64 {
        let seen = live(seed, from).await;
        all.bills += seen.bills;
        all.own_periods += seen.own_periods;
        all.left_out_by_name += seen.left_out_by_name;
        all.months_on_one_bill += seen.months_on_one_bill;
        all.months_on_several += seen.months_on_several;
        for (reason, count) in seen.refused {
            *all.refused.entry(reason).or_default() += count;
        }
        for (step, count) in seen.steps {
            *all.steps.entry(step).or_default() += count;
        }
    }
    println!("{all:#?}");
    assert!(
        all.bills >= histories && all.own_periods > 0 && all.left_out_by_name > 0,
        "these histories hardly billed anybody: {all:#?}"
    );
    assert!(all.months_on_one_bill > 0 && all.months_on_several > 0);
}
