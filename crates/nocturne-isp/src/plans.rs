//! A plan through every amendment of its terms: which days it was in force
//! on, and which of those days are on a bill.
//!
//! Three questions are asked all over this feature — what does this period
//! charge, what is still to be billed, what was billed for days that never
//! came — and each of them is about whole days. They are answered here, once.
//!
//! * **A day belongs to one agreement.** The first day of a plan counts whole
//!   and so does its last. Where terms were amended, the day of the amendment
//!   belongs to the new ones ([`plans`]).
//! * **A day is billed once.** What is on a bill that still counts is read
//!   back from that bill's own lines, in the calendar the bill was written
//!   in, for the plan and not for one set of its terms: a year that was paid
//!   for in advance stays paid for when the plan is amended half way.
//! * **Nothing here writes.** Whoever charges a day reads this and writes the
//!   bill in one transaction ([`crate::db::atomically`]).

use std::collections::{BTreeMap, BTreeSet};

use nocturne_app::AppResult;
use serde::Serialize;

use crate::calendar::{Calendar, Days, add_months, day_text, month_of};
use crate::db;
use crate::model::{Invoice, InvoiceLine, InvoiceRef, Period, Subscription};
use crate::money::Money;

/// A stretch of days as a caller is told it: dates, the last one included.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Stretch {
    pub first_day: String,
    pub last_day: String,
    pub days: i64,
}

impl From<Days> for Stretch {
    fn from(days: Days) -> Stretch {
        Stretch {
            first_day: day_text(days.first),
            last_day: day_text(days.last()),
            days: days.count(),
        }
    }
}

/// The days one line of a bill charges a plan for.
#[derive(Clone, Copy, Debug)]
pub struct Billed<'a> {
    pub days: Days,
    pub invoice: &'a Invoice,
    pub line: &'a InvoiceLine,
}

/// One plan of a customer: the terms it was agreed on and every amendment.
#[derive(Clone, Debug)]
pub struct Plan<'a> {
    /// The terms it began with.
    pub first: &'a Subscription,
    /// Each set of terms with the days it was in force on, oldest first.
    /// Terms that never had a day of their own are not among them: a plan
    /// taken back before it began, or terms amended again the same day.
    pub terms: Vec<(&'a Subscription, Days)>,
    /// The days of it that are on a bill that is not void.
    pub billed: Vec<Billed<'a>>,
    /// The id of every set of its terms, those that never had a day too.
    members: Vec<&'a str>,
}

/// The invoice as much as a link needs.
pub fn invoice_ref(invoice: &Invoice) -> InvoiceRef {
    InvoiceRef {
        id: invoice.id.clone(),
        number: invoice.number.clone(),
        state: invoice.state,
    }
}

/// The first subscription of the chain of amendments this one belongs to.
fn first_terms<'a>(
    by_id: &BTreeMap<&'a str, &'a Subscription>,
    subscription: &'a Subscription,
) -> &'a Subscription {
    let mut current = subscription;
    // A chain cannot be longer than the customer has subscriptions. Counting
    // them out, rather than looping until there is no `amends`, means a
    // circle in damaged data cannot hang a billing run.
    for _ in 0..by_id.len() {
        match current
            .amends
            .as_deref()
            .and_then(|previous| by_id.get(previous))
        {
            Some(previous) => current = previous,
            None => break,
        }
    }
    current
}

/// The first day of the terms that took these ones' place, when they did.
///
/// Terms that never ran took nobody's place: an amendment agreed for today
/// and taken back today leaves the old terms their last day. Whatever amended
/// *those* terms is asked instead.
fn replaced_from(
    subscriptions: &[Subscription],
    amended_by: &BTreeMap<&str, Vec<usize>>,
    days: &[Days],
    index: usize,
) -> Option<i64> {
    let mut asked = BTreeSet::new();
    let mut waiting = vec![index];
    let mut from: Option<i64> = None;
    while let Some(current) = waiting.pop() {
        if !asked.insert(current) {
            continue;
        }
        let amendments = amended_by
            .get(subscriptions[current].id.as_str())
            .map_or(&[][..], Vec::as_slice);
        for &next in amendments {
            if next == index {
                continue;
            }
            if days[next].is_empty() {
                waiting.push(next);
            } else if days[next].first >= days[index].first {
                // Terms that begin before the ones they amend are damaged
                // data, and take nothing away.
                from = Some(from.map_or(days[next].first, |known| known.min(days[next].first)));
            }
        }
    }
    from
}

/// Every plan in these subscriptions, oldest first, with its days and with
/// what is billed of them. `invoices` are the customer's that are not void.
pub fn plans<'a>(
    subscriptions: &'a [Subscription],
    invoices: &'a [Invoice],
    business: &Calendar,
) -> Vec<Plan<'a>> {
    let by_id: BTreeMap<&str, &Subscription> = subscriptions
        .iter()
        .map(|subscription| (subscription.id.as_str(), subscription))
        .collect();
    let agreed: Vec<Days> = subscriptions
        .iter()
        .map(|subscription| subscription.days(business))
        .collect();
    let mut amended_by: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (index, subscription) in subscriptions.iter().enumerate() {
        if let Some(amended) = &subscription.amends {
            amended_by.entry(amended).or_default().push(index);
        }
    }
    let mut chains: BTreeMap<&str, Plan<'a>> = BTreeMap::new();
    let mut chain_of: BTreeMap<&str, &str> = BTreeMap::new();
    for (index, subscription) in subscriptions.iter().enumerate() {
        let first = first_terms(&by_id, subscription);
        chain_of.insert(&subscription.id, &first.id);
        let mut days = agreed[index];
        if let Some(from) = replaced_from(subscriptions, &amended_by, &agreed, index) {
            days.end = days.end.min(from);
        }
        let plan = chains.entry(&first.id).or_insert_with(|| Plan {
            first,
            terms: Vec::new(),
            billed: Vec::new(),
            members: Vec::new(),
        });
        plan.members.push(&subscription.id);
        if !days.is_empty() {
            plan.terms.push((subscription, days));
        }
    }
    for invoice in invoices {
        let written = Calendar::stored(invoice.utc_offset_minutes);
        for line in &invoice.lines {
            let Some(plan) = line
                .subscription_id
                .as_deref()
                .and_then(|id| chain_of.get(id))
                .and_then(|first| chains.get_mut(first))
            else {
                continue;
            };
            let (Some(start), Some(end)) = (line.period_start, line.period_end) else {
                continue;
            };
            // Every day the line touched: a line from before whole days
            // were charged may end at any hour, and part of a day of it is
            // not left for another bill to charge whole.
            plan.billed.push(Billed {
                days: written.touched(start, end),
                invoice,
                line,
            });
        }
    }
    let mut plans: Vec<Plan<'a>> = chains.into_values().collect();
    for plan in &mut plans {
        plan.terms
            .sort_by(|(a, one), (b, other)| (one.first, &a.id).cmp(&(other.first, &b.id)));
        plan.billed.sort_by_key(|billed| billed.days.first);
    }
    plans.sort_by(|one, other| {
        (one.first.started_at, &one.first.id).cmp(&(other.first.started_at, &other.first.id))
    });
    plans
}

/// The periods of a kind that follow one another from a day on, without an
/// end: whoever asks stops where its window does. Each is counted from the
/// day they started and not from the one before, so that a quarter from 30
/// November is followed by one that begins on a 28th and then on a 30th again.
pub fn own_periods(from: i64, period: Period) -> impl Iterator<Item = Days> {
    (0_i64..).map_while(move |count| {
        Some(Days::new(
            add_months(from, count * period.months())?,
            add_months(from, (count + 1) * period.months())?,
        ))
    })
}

impl<'a> Plan<'a> {
    /// The terms it is on now, or was on last.
    pub fn last(&self) -> &'a Subscription {
        self.terms
            .last()
            .map_or(self.first, |(subscription, _)| subscription)
    }

    /// Is this subscription one of the sets of terms this plan was ever on?
    pub fn is_made_of(&self, subscription_id: &str) -> bool {
        self.members.contains(&subscription_id)
    }

    /// From its first day to its last, `None` when it never had one.
    pub fn days(&self) -> Option<Days> {
        let first = self.terms.iter().map(|(_, days)| days.first).min()?;
        let end = self.terms.iter().map(|(_, days)| days.end).max()?;
        Some(Days::new(first, end))
    }

    /// The day after its last one, when it has a last day.
    pub fn end(&self) -> Option<i64> {
        self.days()
            .map(|days| days.end)
            .filter(|end| *end != i64::MAX)
    }

    /// The days of it that somebody has been billed for.
    pub fn taken(&self) -> Vec<Days> {
        self.billed.iter().map(|billed| billed.days).collect()
    }

    /// The latest day of it that is on a bill, `None` when no bill names it.
    pub fn billed_to(&self) -> Option<String> {
        self.billed
            .iter()
            .map(|billed| billed.days.last())
            .max()
            .map(day_text)
    }

    /// The first day of it this ledger answers for.
    ///
    /// A plan that is entered with a first day two years back was billed on
    /// paper for those two years, and proposing them would be a bill for
    /// twenty-four months somebody has paid for. So a plan counts from its
    /// first day when it began in the month it was entered or later, and
    /// otherwise from the month — or, for a quarterly or a yearly plan, the
    /// quarter or year of its own — that was running then. This decides what
    /// is *proposed*; any period can still be asked for by its dates.
    fn answers_from(&self, business: &Calendar) -> Option<i64> {
        let (terms, days) = self.terms.first()?;
        let entered = business.day(self.first.created_at);
        let month = month_of(entered).map_or(entered, |month| month.first);
        if days.first >= month {
            return Some(days.first);
        }
        Some(match terms.period {
            Period::Monthly => month,
            period => own_periods(days.first, period)
                .take_while(|own| own.first <= entered)
                .last()
                .map_or(days.first, |own| own.first),
        })
    }

    /// The first day of it that is on no bill, however far ahead: a plan paid
    /// for until August is next billed from September.
    ///
    /// A hole counts. When October and December are billed and November is
    /// not, it is November.
    pub fn unbilled_from(&self, business: &Calendar) -> Option<i64> {
        let answers = self.answers_from(business)?;
        let from = self
            .billed
            .iter()
            .map(|billed| billed.days.first)
            .fold(answers, i64::min);
        let taken = self.taken();
        self.terms.iter().find_map(|(_, days)| {
            Days::new(days.first.max(from), days.end)
                .without(&taken)
                .first()
                .map(|left| left.first)
        })
    }

    /// Where the quarters or years of these terms are counted from.
    ///
    /// With nothing billed, from the first day on them. With something
    /// billed, from the first day that is not: a price for a year buys a year
    /// from wherever the last bill stopped.
    pub fn own_start(&self, period: Period, business: &Calendar) -> Option<i64> {
        let first = self
            .terms
            .iter()
            .filter(|(terms, _)| terms.period == period)
            .map(|(_, days)| days.first)
            .min()?;
        if self.billed.is_empty() {
            return Some(first);
        }
        self.unbilled_from(business).map(|from| from.max(first))
    }

    /// The next stretch to bill it for, and whether that is a whole period at
    /// its price: the rest of the calendar month for a monthly plan, and a
    /// quarter or a year of its own for the others.
    pub fn next(&self, business: &Calendar) -> Option<(Days, bool)> {
        let from = self.unbilled_from(business)?;
        let (terms, _) = self
            .terms
            .iter()
            .find(|(_, days)| days.holds(Days::new(from, from + 1)))?;
        let whole = match terms.period {
            Period::Monthly => month_of(from)?,
            period => Days::new(from, add_months(from, period.months())?),
        };
        let mut next = Days::new(from, whole.end.min(self.days()?.end));
        for billed in &self.billed {
            if billed.days.first > from {
                next.end = next.end.min(billed.days.first);
            }
        }
        // A year that is moved to monthly terms in the middle is proposed up
        // to that day: the rest of it would be months charged ahead, on terms
        // that are paid by the month.
        for (other, days) in &self.terms {
            if days.first > from && other.period != terms.period {
                next.end = next.end.min(days.first);
            }
        }
        Some((next, next == whole))
    }

    /// What there is to bill of it by now: every day on no bill from the
    /// first of them to its last day, or to today while it goes on.
    pub fn unbilled(&self, business: &Calendar, today: i64) -> Vec<Days> {
        let Some(from) = self.unbilled_from(business) else {
            return Vec::new();
        };
        let until = self.end().unwrap_or(today + 1);
        let taken = self.taken();
        self.terms
            .iter()
            .flat_map(|(_, days)| days.meet(Days::new(from, until)).without(&taken))
            .collect()
    }

    /// The terms that follow these ones in this plan, oldest first. Terms
    /// that never had a day are followed by whatever began on the day they
    /// would have, or later.
    pub fn terms_after(
        &self,
        terms: &Subscription,
        business: &Calendar,
    ) -> &[(&'a Subscription, Days)] {
        let from = match self
            .terms
            .iter()
            .position(|(known, _)| known.id == terms.id)
        {
            Some(at) => at + 1,
            None => {
                let first = terms.days(business).first;
                self.terms.partition_point(|(_, days)| days.first < first)
            }
        };
        &self.terms[from..]
    }

    /// What there is to settle once it has a last day.
    pub fn closing(&self, business: &Calendar, today: i64) -> AppResult<Closing> {
        let last = self.last();
        let days = self.days();
        Ok(Closing {
            subscription_id: last.id.clone(),
            tariff_name: last.tariff_name.clone(),
            first_day: days.map(|days| day_text(days.first)),
            last_day: self.end().map(|end| day_text(end - 1)),
            billed_to: self.billed_to(),
            unbilled: stretch_over(&self.unbilled(business, today)),
            beyond: self.beyond()?,
        })
    }

    /// Bills that charge this plan for days after its last one.
    pub fn beyond(&self) -> AppResult<Vec<Beyond>> {
        // A plan that never had a day was in force on none of the days it
        // may have been billed for.
        let end = match self.days() {
            Some(days) => days.end,
            None => i64::MIN,
        };
        let mut found: Vec<Beyond> = Vec::new();
        for billed in &self.billed {
            let after = Days::new(billed.days.first.max(end), billed.days.end);
            if after.is_empty() {
                continue;
            }
            found.push(Beyond {
                invoice: invoice_ref(billed.invoice),
                stretch: after.into(),
                amount: billed
                    .line
                    .amount
                    .scale_by(after.count(), billed.days.count())?
                    .amount,
            });
        }
        Ok(found)
    }
}

/// What there is to settle about a plan that ended.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Closing {
    /// The terms it was on last.
    pub subscription_id: String,
    pub tariff_name: String,
    /// `None`, both of them, for a plan that never had a day.
    pub first_day: Option<String>,
    pub last_day: Option<String>,
    /// The latest day of it that is on a bill.
    ///
    /// `None` with nothing in `unbilled` is a plan that is on no bill at all
    /// and that nothing proposes one for: the whole of it lies before the
    /// month it was entered in ([`Plan::answers_from`]). It may have been
    /// billed on paper; it must not be called billed.
    pub billed_to: Option<String>,
    /// The days of it that are on no bill yet: what a final bill is for.
    pub unbilled: Option<Stretch>,
    /// The bills that charge for days after its last one.
    pub beyond: Vec<Beyond>,
}

/// What a bill charges for days a plan no longer has.
///
/// The amount is that bill's own line, by the days of it: what a credit note
/// would have to say to give those days back. It is worked out and never
/// written: whether anything is given back is agreed between people.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Beyond {
    pub invoice: InvoiceRef,
    #[serde(flatten)]
    pub stretch: Stretch,
    pub amount: Money,
}

/// From the first of these days to the last of them, and how many there are:
/// a day in between that is in none of them is not counted.
fn stretch_over(days: &[Days]) -> Option<Stretch> {
    let over = Days::new(
        days.iter().map(|days| days.first).min()?,
        days.iter().map(|days| days.end).max()?,
    );
    let between: i64 = over.without(days).iter().map(|gap| gap.count()).sum();
    Some(Stretch {
        days: over.count() - between,
        ..over.into()
    })
}

/// The days before this one that are on no bill, of the plans that are billed
/// by the month: what a bill for a later period leaves behind it. A plan sold
/// by the quarter or the year is not asked, because a bill that does not
/// charge it says so by itself.
pub fn left_before(plans: &[&Plan<'_>], business: &Calendar, day: i64) -> Option<Stretch> {
    let mut left: Vec<Days> = Vec::new();
    for plan in plans {
        let Some(from) = plan.unbilled_from(business) else {
            continue;
        };
        let taken = plan.taken();
        for (terms, days) in &plan.terms {
            if terms.period == Period::Monthly {
                left.extend(days.meet(Days::new(from, day)).without(&taken));
            }
        }
    }
    stretch_over(&left)
}

/// Where a customer's bills stand, plan by plan: enough for a screen to
/// propose the next one without working out a calendar of its own.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Standing {
    /// What day it is in the business's calendar.
    pub today: String,
    /// The plans that had a day, oldest first.
    pub plans: Vec<PlanStanding>,
    /// From the earliest day of any plan that is on no bill to the last there
    /// is to bill by now, and on how many of those days one was. `None` when
    /// everything is billed.
    pub unbilled: Option<Stretch>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlanStanding {
    /// The terms it is on now, or was on last.
    pub subscription_id: String,
    pub tariff_name: String,
    pub period: Period,
    pub first_day: String,
    /// `None` while no end was named.
    pub last_day: Option<String>,
    /// The latest day of it that is on a bill.
    pub billed_to: Option<String>,
    /// What to bill it for next ([`Plan::next`]).
    pub next: Option<NextPeriod>,
    /// What there is to bill of it by now ([`Plan::unbilled`]).
    pub unbilled: Option<Stretch>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NextPeriod {
    #[serde(flatten)]
    pub stretch: Stretch,
    /// Charged at the whole price, and not by the days.
    pub whole: bool,
}

/// A customer's subscriptions and the bills of theirs that are not void: what
/// every question here is answered from.
pub fn books(
    sql: &impl db::Sql,
    customer_id: &str,
) -> AppResult<(Vec<Subscription>, Vec<Invoice>)> {
    Ok((
        db::subscriptions(
            sql,
            &db::SubscriptionQuery {
                customer_id: Some(customer_id.to_string()),
                ..db::SubscriptionQuery::default()
            },
        )?,
        db::bills_of(sql, customer_id)?,
    ))
}

pub fn standing(plans: &[Plan<'_>], business: &Calendar, now: i64) -> Standing {
    let today = business.day(now);
    let mut rows = Vec::new();
    let mut unbilled: Vec<Days> = Vec::new();
    for plan in plans {
        let Some(days) = plan.days() else {
            continue;
        };
        let left = plan.unbilled(business, today);
        unbilled.extend(&left);
        let last = plan.last();
        rows.push(PlanStanding {
            subscription_id: last.id.clone(),
            tariff_name: last.tariff_name.clone(),
            period: last.period,
            first_day: day_text(days.first),
            last_day: plan.end().map(|end| day_text(end - 1)),
            billed_to: plan.billed_to(),
            next: plan.next(business).map(|(next, whole)| NextPeriod {
                stretch: next.into(),
                whole,
            }),
            unbilled: stretch_over(&left),
        });
    }
    Standing {
        today: day_text(today),
        plans: rows,
        unbilled: stretch_over(&unbilled),
    }
}

/// The days each of these sets of terms was in force on, by the id of the
/// subscription. Terms that never had one are not in it. `subscriptions` hold
/// every plan they name whole: what an amendment took over is only known
/// where the amendment is.
pub fn days_by_terms(
    subscriptions: &[Subscription],
    business: &Calendar,
) -> BTreeMap<String, Days> {
    plans(subscriptions, &[], business)
        .iter()
        .flat_map(|plan| &plan.terms)
        .map(|(terms, days)| (terms.id.clone(), *days))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::parse_day;
    use crate::model::SubscriptionState;

    fn utc() -> Calendar {
        Calendar::stored(0)
    }

    fn day(text: &str) -> i64 {
        parse_day(text).expect("a date")
    }

    fn moment(text: &str) -> i64 {
        utc().first_moment_of(day(text))
    }

    /// Terms from the first moment of one day to the first of another,
    /// entered on the day they begin.
    fn terms(id: &str, amends: Option<&str>, from: &str, to: Option<&str>) -> Subscription {
        Subscription {
            id: id.to_string(),
            tariff_name: id.to_string(),
            amends: amends.map(str::to_string),
            started_at: moment(from),
            ended_at: to.map(moment),
            state: if to.is_some() {
                SubscriptionState::Ended
            } else {
                SubscriptionState::Active
            },
            created_at: moment(from),
            ..Subscription::default()
        }
    }

    /// A bill for one set of terms, from one day to the day before another.
    fn bill(id: &str, subscription: &str, from: &str, to: &str, minor: i64) -> Invoice {
        let line = InvoiceLine {
            subscription_id: Some(subscription.to_string()),
            period_start: Some(moment(from)),
            period_end: Some(moment(to)),
            amount: Money::new(minor, Money::zero(Invoice::default().currency).currency),
            ..InvoiceLine::default()
        };
        Invoice {
            id: id.to_string(),
            period_start: moment(from),
            period_end: moment(to),
            lines: vec![line],
            ..Invoice::default()
        }
    }

    fn said(days: &[Days]) -> String {
        if days.is_empty() {
            return "nothing".to_string();
        }
        days.iter()
            .map(|days| days.text())
            .collect::<Vec<_>>()
            .join(", ")
    }

    #[test]
    fn the_day_of_an_amendment_belongs_to_the_new_terms_and_the_rest_to_the_old() {
        let mut old = terms("a", None, "2025-10-01", None);
        // Amended at half past two in the afternoon of the 11th.
        let when = moment("2025-10-11") + 14 * 3_600_000 + 1_800_000;
        old.ended_at = Some(when);
        old.state = SubscriptionState::Ended;
        let mut new = terms("b", Some("a"), "2025-10-11", None);
        new.started_at = when;
        let both = [new, old];
        let found = plans(&both, &[], &utc());
        assert_eq!(found.len(), 1, "one plan, amended once");
        assert_eq!(
            found[0]
                .terms
                .iter()
                .map(|(subscription, days)| (subscription.id.as_str(), days.first, days.end))
                .collect::<Vec<_>>(),
            [
                ("a", day("2025-10-01"), day("2025-10-11")),
                ("b", day("2025-10-11"), i64::MAX)
            ]
        );
    }

    #[test]
    fn terms_that_were_taken_back_leave_the_old_ones_their_last_day() {
        let when = moment("2025-10-11") + 9 * 3_600_000;
        let mut old = terms("a", None, "2025-10-01", None);
        old.ended_at = Some(when);
        // The amendment was ended the moment it began, and nothing followed.
        let mut never = terms("b", Some("a"), "2025-10-11", None);
        never.started_at = when;
        never.ended_at = Some(when);
        let subscriptions = [old.clone(), never.clone()];
        let found = plans(&subscriptions, &[], &utc());
        assert_eq!(
            said(found[0].days().as_slice()),
            "2025-10-01 to 2025-10-11",
            "the 11th was a day of the plan"
        );
        // Terms agreed the same day in its place begin on the 11th, and then
        // the 11th is theirs though they amend the terms that never ran.
        let mut again = terms("c", Some("b"), "2025-10-11", None);
        again.started_at = when;
        let subscriptions = [old, never, again];
        let found = plans(&subscriptions, &[], &utc());
        assert_eq!(found[0].terms.len(), 2);
        assert_eq!(found[0].terms[0].1.text(), "2025-10-01 to 2025-10-10");
        assert_eq!(found[0].terms[1].1.first, day("2025-10-11"));
    }

    #[test]
    fn amendments_that_point_at_each_other_are_an_answer_and_not_a_hang() {
        let circle = [
            terms("a", Some("b"), "2025-10-01", Some("2025-10-16")),
            terms("b", Some("a"), "2025-10-16", None),
        ];
        let found = plans(&circle, &[], &utc());
        let days: Vec<String> = found
            .iter()
            .flat_map(|plan| plan.terms.iter())
            .map(|(subscription, days)| {
                format!("{} from {}", subscription.id, day_text(days.first))
            })
            .collect();
        assert_eq!(days, ["a from 2025-10-01", "b from 2025-10-16"]);
    }

    #[test]
    fn the_next_bill_begins_after_the_last_one_and_a_forgotten_month_comes_first() {
        let plan = [terms("a", None, "2025-09-17", None)];
        let next = |bills: &[Invoice]| {
            let found = plans(&plan, bills, &utc());
            let (days, whole) = found[0].next(&utc()).expect("a next period");
            (days.text(), whole)
        };
        // Nothing billed: the days of the month it began in.
        assert_eq!(
            next(&[]),
            ("2025-09-17 to 2025-09-30".to_string(), false),
            "fourteen days of September are a part of it"
        );
        let september = bill("s", "a", "2025-09-17", "2025-10-01", 1);
        assert_eq!(
            next(std::slice::from_ref(&september)),
            ("2025-10-01 to 2025-10-31".to_string(), true)
        );
        // October and December are billed. November is not, and is next.
        let october = bill("o", "a", "2025-10-01", "2025-11-01", 1);
        let december = bill("d", "a", "2025-12-01", "2026-01-01", 1);
        assert_eq!(
            next(&[september, october, december]),
            ("2025-11-01 to 2025-11-30".to_string(), true)
        );
    }

    #[test]
    fn years_that_were_billed_before_the_plan_was_entered_are_not_proposed() {
        let entered = |period: Period| {
            let mut plan = terms("a", None, "2023-04-10", None);
            plan.created_at = moment("2025-12-20");
            plan.period = period;
            plan
        };
        let next = |plan: Subscription| {
            let plan = [plan];
            let found = plans(&plan, &[], &utc());
            found[0]
                .next(&utc())
                .map(|(days, whole)| (days.text(), whole))
        };
        assert_eq!(
            next(entered(Period::Monthly)),
            Some(("2025-12-01 to 2025-12-31".to_string(), true))
        );
        // The year of its own that was running, counted from its own first day.
        assert_eq!(
            next(entered(Period::Yearly)),
            Some(("2025-04-10 to 2026-04-09".to_string(), true))
        );
        assert_eq!(
            next(entered(Period::Quarterly)),
            Some(("2025-10-10 to 2026-01-09".to_string(), true))
        );
    }

    #[test]
    fn a_plan_entered_after_it_was_over_is_proposed_nothing_and_not_called_billed() {
        // The technician told the office in December about a line that ran
        // in November only.
        let mut late = terms("a", None, "2025-11-01", Some("2025-12-01"));
        late.created_at = moment("2025-12-20");
        let late = [late];
        let found = plans(&late, &[], &utc());
        let closing = found[0].closing(&utc(), day("2025-12-25")).unwrap();
        assert_eq!(closing.first_day.as_deref(), Some("2025-11-01"));
        assert_eq!(closing.last_day.as_deref(), Some("2025-11-30"));
        assert_eq!(closing.unbilled, None);
        assert_eq!(closing.billed_to, None);
        // Once somebody has made the bill it is billed, and says to when.
        let november = bill("n", "a", "2025-11-01", "2025-12-01", 1);
        let found = plans(&late, std::slice::from_ref(&november), &utc());
        let closing = found[0].closing(&utc(), day("2025-12-25")).unwrap();
        assert_eq!(closing.unbilled, None);
        assert_eq!(closing.billed_to.as_deref(), Some("2025-11-30"));
    }

    #[test]
    fn a_plan_that_ended_is_billed_to_its_last_day_and_not_a_day_further() {
        let left = [terms("a", None, "2025-10-01", Some("2025-12-21"))];
        let october = bill("o", "a", "2025-10-01", "2025-11-01", 1);
        let found = plans(&left, std::slice::from_ref(&october), &utc());
        let today = day("2025-12-25");
        assert_eq!(
            said(&found[0].unbilled(&utc(), today)),
            "2025-11-01 to 2025-12-20"
        );
        let standing = standing(&found, &utc(), moment("2025-12-25"));
        assert_eq!(standing.today, "2025-12-25");
        assert_eq!(standing.plans[0].last_day.as_deref(), Some("2025-12-20"));
        assert_eq!(standing.plans[0].billed_to.as_deref(), Some("2025-10-31"));
        assert_eq!(
            standing.unbilled.as_ref().map(|left| left.days),
            Some(50),
            "thirty days of November and twenty of December"
        );
        // One that goes on has nothing left once it is billed past today.
        let on = [terms("a", None, "2025-10-01", None)];
        let year = bill("y", "a", "2025-10-01", "2026-10-01", 1);
        let found = plans(&on, std::slice::from_ref(&year), &utc());
        assert_eq!(said(&found[0].unbilled(&utc(), today)), "nothing");
        assert_eq!(found[0].unbilled_from(&utc()), Some(day("2026-10-01")));
    }

    #[test]
    fn a_month_that_is_billed_between_two_that_are_not_is_not_counted_with_them() {
        let left = [terms("a", None, "2025-10-01", Some("2026-01-01"))];
        let november = bill("n", "a", "2025-11-01", "2025-12-01", 1);
        let found = plans(&left, std::slice::from_ref(&november), &utc());
        let today = day("2025-12-25");
        assert_eq!(
            said(&found[0].unbilled(&utc(), today)),
            "2025-10-01 to 2025-10-31, 2025-12-01 to 2025-12-31"
        );
        let closing = found[0].closing(&utc(), today).expect("the closing");
        let unbilled = closing.unbilled.expect("two months are on no bill");
        assert_eq!(
            (
                unbilled.first_day.as_str(),
                unbilled.last_day.as_str(),
                unbilled.days
            ),
            ("2025-10-01", "2025-12-31", 62),
            "from the first day to the last, and only the days that are left"
        );
        assert!(closing.beyond.is_empty());
    }

    #[test]
    fn what_was_billed_for_days_that_never_came_is_named_with_its_share() {
        // A year of 365.00 paid in advance, ended after ninety-two days.
        let mut plan = terms("a", None, "2025-10-01", Some("2026-01-01"));
        plan.period = Period::Yearly;
        let plan = [plan];
        let year = bill("y", "a", "2025-10-01", "2026-10-01", 36_500);
        let found = plans(&plan, std::slice::from_ref(&year), &utc());
        let beyond = found[0].beyond().expect("the days beyond");
        assert_eq!(beyond.len(), 1);
        assert_eq!(beyond[0].stretch.first_day, "2026-01-01");
        assert_eq!(beyond[0].stretch.last_day, "2026-09-30");
        assert_eq!(beyond[0].stretch.days, 273);
        assert_eq!(beyond[0].amount.minor, 27_300);
        assert_eq!(beyond[0].invoice.id, "y");
    }
}
