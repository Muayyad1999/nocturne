//! Invoices and payments: the part that has to be right.
//!
//! Three rules from `docs/dev/features/isp.md` are implemented here rather
//! than hoped for:
//!
//! 1. **An issued invoice is never recalculated.** [`issue`] writes the
//!    lines, the total, the currency and the due date once. After that the
//!    only writes to an invoice are [`void`] (with a reason) and the link to
//!    the invoice that replaced it. Nothing in this module recomputes the
//!    total of an issued invoice, and nothing reads a tariff to do it.
//! 2. **Nothing marks an invoice paid except a recorded payment.** There is
//!    no "paid" flag. [`InvoiceStatus`] is worked out when somebody reads the
//!    invoice, from the payments recorded against it, so there is no second
//!    copy of the truth to drift.
//! 3. **A payment keeps the rate it was taken at.** When the money came in a
//!    different currency from the invoice, the rate is stored on the payment
//!    and what it settles is worked out once, then. A receipt from March
//!    still reconciles in November, however the rate has moved since.
//!
//! Three more are about time, and all are answered by the business's calendar
//! ([`Calendar`]) rather than by UTC or by anybody's browser:
//!
//! 4. **A plan is charged by the whole day.** Twenty-four of December's
//!    thirty-one days of 35,000 is 27,097, whatever the hour the plan was
//!    sold at, and whoever is handed the bill can do that sum on paper. Which
//!    days are whose is [`crate::plans`]'s to say.
//! 5. **A day is billed once.** A period that was billed is refused, and so
//!    is one that overlaps it and is as long. Any other window charges the
//!    days in it that are on no bill yet and says which ones were: a bill for
//!    1 to 25 December leaves 26 to 31 for the month's run.
//! 6. **A due date is a day.** An invoice is overdue once that day is over
//!    and not before, and there is one function that says so
//!    ([`Calendar::days_overdue`]): the invoice, the arrears report and the
//!    summary all ask it.
//!
//! And one about how they are implemented. **Every function here that writes
//! does its checks and its writes in one transaction** ([`db::atomically`]).
//! Two requests can arrive at the same instant — two operators, or one
//! request and its retry — and a check that is not still true when the write
//! lands is how a period gets billed twice or an invoice credited beyond its
//! total. The functions that take a `&Connection` are the bodies of those
//! transactions; they are private so that nothing can call one outside.

use std::collections::BTreeMap;

use nocturne_app::{App, AppError, AppResult, clock, util};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::calendar::{Calendar, DAY_MS, Days, add_months, dated, month_of, parse_day};
use crate::db;
use crate::model::{
    CreditNote, CreditState, Customer, CustomerState, Invoice, InvoiceLine, InvoiceRef,
    InvoiceState, InvoiceStatus, InvoiceView, LARGEST_ROUNDING, LineKind, Payment, PaymentState,
    Period, Proration, Settings, Span, Subscription,
};
use crate::money::{Conversion, ConversionInput, Currency, Money, Totals};
use crate::plans::{self, Plan, Stretch, invoice_ref, own_periods};

/// `1 plan`, `2 plans`: a sentence that counts something.
pub fn counted(count: usize, what: &str) -> String {
    if count == 1 {
        format!("1 {what}")
    } else {
        format!("{count} {what}s")
    }
}

// ------------------------------------------------------------------ periods

/// The most days one bill may be for. Longer than any plan is sold for in one
/// go, and short enough that a slip in a year is caught here and not by a
/// bill of a thousand lines.
const LONGEST_PERIOD_DAYS: i64 = 3_660;

/// The period a caller wants billed, said once: a month by its name, a first
/// and a last day, or two moments.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct PeriodAsk {
    /// A month of the business's calendar, `2025-10`.
    pub month: Option<String>,
    /// The first and the last day of it, `2025-10-01`, both included.
    pub first_day: Option<String>,
    pub last_day: Option<String>,
    /// Two instants, in milliseconds since the epoch. The day the second
    /// falls on is where the next period begins and is not part of this one.
    pub period_start: Option<i64>,
    pub period_end: Option<i64>,
}

impl PeriodAsk {
    /// Nothing was said about a period at all.
    pub fn is_silent(&self) -> bool {
        self.month.is_none()
            && self.first_day.is_none()
            && self.last_day.is_none()
            && self.period_start.is_none()
            && self.period_end.is_none()
    }
}

/// The days a bill is for, and what stretch of time they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub days: Days,
    pub span: Span,
}

impl Window {
    /// The days from one to another, which are a whole month, quarter or year
    /// when the calendar says so: 15 December to 14 January is a month of
    /// somebody's plan, and 1 to 28 December is not.
    pub fn of_days(days: Days) -> Window {
        let whole = [Period::Monthly, Period::Quarterly, Period::Yearly]
            .into_iter()
            .find(|period| add_months(days.first, period.months()) == Some(days.end));
        Window {
            days,
            span: whole.map_or(Span::Days, Span::from),
        }
    }

    /// The days between two moments, whose kind only their number can say: a
    /// month is 28 to 31 days, and nothing here invents an average one.
    fn of_moments(calendar: &Calendar, from: i64, to: i64) -> Window {
        let days = calendar.days(from, to);
        Window {
            days,
            span: kind_of_length(days.count()).map_or(Span::Days, Span::from),
        }
    }

    /// What an invoice that exists is for. One from before its span was
    /// written down was asked for as two moments, and is read as they are.
    fn of_invoice(invoice: &Invoice) -> Window {
        let asked = Window::of_moments(
            &Calendar::stored(invoice.utc_offset_minutes),
            invoice.period_start,
            invoice.period_end,
        );
        Window {
            span: invoice.span.unwrap_or(asked.span),
            ..asked
        }
    }
}

/// Which kind of whole period this many days can be. The three ranges do not
/// meet, so a window is one kind at most.
fn kind_of_length(days: i64) -> Option<Period> {
    match days {
        28..=31 => Some(Period::Monthly),
        89..=92 => Some(Period::Quarterly),
        365..=366 => Some(Period::Yearly),
        _ => None,
    }
}

/// The period a caller asked for, as days of the business's calendar.
///
/// Naming the month or the days is the way that cannot go wrong: the engine
/// knows the business's calendar, and a browser in another zone or a script
/// that counted thirty-one days back from now does not.
pub fn period(calendar: &Calendar, ask: &PeriodAsk) -> AppResult<Window> {
    let by_days = ask.first_day.is_some() || ask.last_day.is_some();
    let by_moments = ask.period_start.is_some() || ask.period_end.is_some();
    if [ask.month.is_some(), by_days, by_moments]
        .into_iter()
        .filter(|said| *said)
        .count()
        > 1
    {
        return Err(AppError::invalid(
            "name the period once: a month, or its first and last day, or two moments",
        ));
    }
    let window = match (
        &ask.month,
        (&ask.first_day, &ask.last_day),
        (ask.period_start, ask.period_end),
    ) {
        (Some(month), ..) => {
            let (start, end) = calendar.month(month)?;
            Window {
                days: calendar.days(start, end),
                span: Span::Monthly,
            }
        }
        (None, (Some(first), Some(last)), _) => {
            let (first, last) = (parse_day(first)?, parse_day(last)?);
            Window::of_days(Days::new(first, last + 1))
        }
        (None, _, (Some(start), Some(end))) => Window::of_moments(calendar, start, end),
        _ => {
            return Err(AppError::invalid(format!(
                "say which period to bill: a month of the business's calendar ({}), like \
                 2025-10, or its first and its last day",
                calendar.name()
            )));
        }
    };
    // Checked once, here, rather than once per customer: a run over a period
    // that is not one would otherwise list every customer as left out, each
    // for the same reason that has nothing to do with them.
    if window.days.is_empty() {
        return Err(AppError::invalid(
            "a billing period ends after it starts, and is at least one whole day",
        ));
    }
    if window.days.count() > LONGEST_PERIOD_DAYS {
        return Err(AppError::invalid(format!(
            "a bill for {} days, {}, is a slip in one of its dates: one bill is for ten years at \
             the most",
            window.days.count(),
            window.days.text()
        )));
    }
    Ok(window)
}

// ----------------------------------------------------------------- drafting

/// One thing to charge for on a bill that is for no period: an installation,
/// a router, a visit.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChargeInput {
    pub description: String,
    pub amount: Money,
}

/// What a draft is asked to be.
#[derive(Clone, Debug)]
pub struct Order {
    pub window: Window,
    /// Only this plan, through all its amendments, and not whatever else the
    /// customer has.
    pub subscription_id: Option<String>,
    /// The one line of a [`Span::Charge`].
    pub charge: Option<ChargeInput>,
    /// Make the draft even when nothing in the period can be charged, for
    /// lines somebody adds by hand.
    pub allow_empty: bool,
}

impl Order {
    /// Everything the customer has in a period, which is what a run bills.
    pub fn of(window: Window) -> Order {
        Order {
            window,
            subscription_id: None,
            charge: None,
            allow_empty: false,
        }
    }

    /// A bill for no period, dated today.
    pub fn charge(today: i64, charge: Option<ChargeInput>) -> Order {
        Order {
            window: Window {
                days: Days::new(today, today + 1),
                span: Span::Charge,
            },
            subscription_id: None,
            charge,
            allow_empty: true,
        }
    }
}

/// Why a plan that was in force in a period is not on the bill for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipCode {
    /// Its days in this period are on a bill already.
    Billed,
    /// Sold by the quarter or the year, and this period is no such one of it.
    OwnPeriod,
    /// Agreed in a currency the customer is not billed in.
    Currency,
}

/// A plan that was deliberately not charged, and why.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Skipped {
    pub subscription_id: String,
    pub tariff_name: String,
    pub code: SkipCode,
    pub reason: String,
    /// The quarter or year of its own that is on no bill yet and would charge
    /// it, when that is what is missing.
    pub own_period: Option<Stretch>,
    /// The bill its days are on, when they are on one.
    pub on: Option<InvoiceRef>,
}

#[derive(Debug, Serialize)]
pub struct DraftedInvoice {
    pub invoice: Invoice,
    /// Plans this invoice does not charge for, each with its reason. They are
    /// not zeroes: nothing was billed and the draft says so.
    pub skipped: Vec<Skipped>,
    pub warnings: Vec<String>,
    /// Days before this period that are on no bill either, of the plans that
    /// are billed by the month: what this bill would leave behind it.
    pub earlier: Option<Stretch>,
    /// Nothing was written: this is what the draft would say.
    pub dry_run: bool,
}

/// The invoice that already bills this customer for this period, if one does,
/// and whether its period is exactly this one.
///
/// Billing a period twice is the mistake this stops, and "the same period" is
/// more than the same dates: a month a day away from one already billed is
/// that month typed wrong, and is refused rather than billed for the one day
/// that is left. So it is any window of the same kind that overlaps. A
/// quarter overlaps its three months without being one of them, and is
/// decided plan by plan and day by day ([`share_of`]).
///
/// Days are compared and not instants, each invoice's in the calendar it was
/// written in: October billed while the offset was one thing is still October
/// after it is changed — and the November that follows, whose first hours
/// were inside the old October's instants, is not.
///
/// A bill for one plan alone, and one for no period at all, bill no period.
fn billed_already(invoices: &[Invoice], window: Window) -> Option<(&Invoice, bool)> {
    invoices
        .iter()
        .filter(|existing| existing.for_subscription.is_none())
        .find_map(|existing| {
            let theirs = Window::of_invoice(existing);
            if theirs.span == Span::Charge {
                return None;
            }
            let identical = theirs.days == window.days;
            let same_kind =
                window.span.period().is_some() && theirs.span.period() == window.span.period();
            let overlaps = !theirs.days.meet(window.days).is_empty();
            (identical || (same_kind && overlaps)).then_some((existing, identical))
        })
}

/// Some days of a plan on one set of terms, and the whole period their price
/// is for.
#[derive(Clone, Copy, Debug)]
struct Part<'a> {
    /// The plan, by the id of the terms it began with.
    plan: &'a str,
    terms: &'a Subscription,
    days: Days,
    /// A month, a quarter or a year: what `terms.price` buys.
    of: Days,
}

/// What one part costs on its own: the whole price for the whole period, or
/// so many days of it.
fn charge_alone(part: &Part<'_>) -> AppResult<(Money, Option<Proration>)> {
    let terms = part.terms;
    let (days, of) = (part.days.count(), part.of.count());
    if days >= of {
        return Ok((terms.price, None));
    }
    let scaled = terms.price.scale_by(days, of)?;
    Ok((
        scaled.amount,
        Some(Proration {
            covered_ms: days * DAY_MS,
            period_ms: of * DAY_MS,
            covered_days: days,
            period_days: of,
            exact: scaled.exact,
            basis: format!(
                "{days} of the period's {of} days, at the agreed {} {}",
                terms.price.said(),
                terms.period.each()
            ),
            whole_days: true,
        }),
    ))
}

/// What each part costs.
///
/// Usually each on its own. The exception is one plan whose megabits were
/// amended part of the way through a period at the same price: it is two
/// subscriptions and two lines, and rounding each alone can make them add up
/// to more than the price the customer agreed — 12.51 and 12.51 for a plan of
/// 25.01. Those parts are rounded together instead: each is what the plan has
/// cost up to the end of that part, less what the earlier parts were charged,
/// so the lines come to exactly what the plan would have cost had nobody
/// amended it, and no part is ever less than nothing.
///
/// What is rounded together is a **run**: parts of one plan that follow one
/// another with no day between them, at one price and in the same period. A
/// part at a different price is a different agreement with no single figure to
/// add up to, a day between them is one nobody was on the plan or one that is
/// billed elsewhere, and another month has its own price; each ends the run
/// and the next begins after it. So a plan repriced on the 11th and given
/// more megabits on the 16th is one part at the old price and one run at the
/// new.
fn charges(parts: &[Part<'_>]) -> AppResult<Vec<(Money, Option<Proration>)>> {
    let mut charges = parts
        .iter()
        .map(charge_alone)
        .collect::<AppResult<Vec<_>>>()?;
    let mut plans: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (index, part) in parts.iter().enumerate() {
        plans.entry(part.plan).or_default().push(index);
    }
    for members in plans.values_mut() {
        members.sort_by_key(|&index| parts[index].days.first);
        let runs = members.chunk_by(|&earlier, &later| {
            let (earlier, later) = (&parts[earlier], &parts[later]);
            earlier.terms.price == later.terms.price
                && earlier.of == later.of
                && earlier.days.end == later.days.first
        });
        for run in runs.filter(|run| run.len() >= 2) {
            let price = parts[run[0]].terms.price;
            let of = parts[run[0]].of.count();
            let cost_of = |days: i64| -> AppResult<Money> {
                if days >= of {
                    Ok(price)
                } else {
                    Ok(price.scale_by(days, of)?.amount)
                }
            };
            let together = cost_of(run.iter().map(|&index| parts[index].days.count()).sum())?;
            let mut days = 0;
            let mut charged = Money::zero(price.currency);
            for &index in run {
                days += parts[index].days.count();
                let so_far = cost_of(days)?;
                charges[index].0 = so_far.minus(charged)?;
                charged = so_far;
                if let Some(proration) = &mut charges[index].1 {
                    proration.basis.push_str(&format!(
                        "; one of {} parts of the same plan, rounded together so that they come \
                         to {} between them",
                        run.len(),
                        together.said()
                    ));
                }
            }
        }
    }
    Ok(charges)
}

/// What one plan has to do with a period.
#[derive(Debug, Default)]
struct Share<'a> {
    parts: Vec<Part<'a>>,
    /// Said when the plan was in force and something of it is not charged.
    skipped: Vec<Skipped>,
    warnings: Vec<String>,
}

/// Work out which days of a plan a window charges, and what price they are
/// days of.
///
/// * A window that is one whole period of the plan's kind charges its price,
///   or the days of it the plan was in force for.
/// * A **monthly** plan in any other window is charged month by month: seven
///   days of December are seven thirty-firsts of its price.
/// * A **quarterly or yearly** plan is charged only by a quarter or a year of
///   its own, counted from its first day that is on no bill, and only when
///   the window holds all the days it was in force in it. What a month of a
///   yearly price costs is something nobody agreed, and it is not worked out
///   here: the plan is left out, with the year that would charge it.
/// * Whatever the window, a day that is on a bill already is left out, and
///   the bill it is on is named.
fn share_of<'a>(
    plan: &Plan<'a>,
    window: Window,
    currency: Currency,
    business: &Calendar,
) -> Share<'a> {
    let mut share = Share::default();
    let in_force: Vec<(&'a Subscription, Days)> = plan
        .terms
        .iter()
        .map(|(terms, days)| (*terms, days.meet(window.days)))
        .filter(|(_, days)| !days.is_empty())
        .collect();
    // Asked before anything is said about it: naming a plan that never ran as
    // one this invoice could not charge would tell the operator a plan was in
    // force that never was.
    let Some((latest, _)) = in_force.last() else {
        return share;
    };
    let skip = |code: SkipCode, reason: String| Skipped {
        subscription_id: latest.id.clone(),
        tariff_name: latest.tariff_name.clone(),
        code,
        reason,
        own_period: None,
        on: None,
    };
    if let Some((terms, _)) = in_force
        .iter()
        .find(|(terms, _)| terms.price.currency != currency)
    {
        // Cannot happen through this crate's own writes; if it ever does,
        // the invoice is not quietly made wrong.
        share.skipped.push(skip(
            SkipCode::Currency,
            format!(
                "agreed in {} and the customer is billed in {currency}; nothing here converts \
                 between them",
                terms.price.currency
            ),
        ));
        return share;
    }

    let taken = plan.taken();
    let part = |terms: &'a Subscription, days: Days, of: Days| -> Vec<Part<'a>> {
        days.without(&taken)
            .into_iter()
            .map(|days| Part {
                plan: &plan.first.id,
                terms,
                days,
                of,
            })
            .collect()
    };
    for (terms, days) in &in_force {
        if window.span.period() == Some(terms.period) {
            share.parts.extend(part(terms, *days, window.days));
        } else if terms.period == Period::Monthly {
            let mut from = days.first;
            while from < days.end
                && let Some(month) = month_of(from)
            {
                share.parts.extend(part(terms, days.meet(month), month));
                from = month.end;
            }
        }
    }
    for period in [Period::Quarterly, Period::Yearly] {
        if window.span.period() == Some(period) {
            continue;
        }
        let unbilled = in_force
            .iter()
            .any(|(terms, days)| terms.period == period && !days.without(&taken).is_empty());
        if !unbilled {
            continue;
        }
        let mut charged = false;
        let mut missing: Option<Days> = None;
        let mut asked_about: Vec<Days> = taken.clone();
        let start = plan.own_start(period, business);
        for own in start
            .into_iter()
            .flat_map(|start| own_periods(start, period))
            .take_while(|own| own.first < window.days.end)
        {
            let its: Vec<(&'a Subscription, Days)> = plan
                .terms
                .iter()
                .filter(|(terms, _)| terms.period == period)
                .map(|(terms, days)| (*terms, days.meet(own)))
                .filter(|(_, days)| !days.is_empty())
                .collect();
            let (Some((_, first)), Some((_, last))) = (its.first(), its.last()) else {
                continue;
            };
            let whole = Days::new(first.first, last.end);
            asked_about.push(whole);
            if window.days.holds(whole) {
                for (terms, days) in its {
                    share.parts.extend(part(terms, days, own));
                }
                charged = true;
            } else if missing.is_none() && !whole.meet(window.days).is_empty() {
                missing = Some(whole);
            }
        }
        if missing.is_none() {
            // What was on paper before the plan was entered is in no quarter
            // that is proposed. A bill that reaches back to those days and
            // charges the quarter after them still says that it leaves them.
            let earlier = in_force
                .iter()
                .filter(|(terms, _)| terms.period == period)
                .find_map(|(_, days)| days.without(&asked_about).first().copied());
            let on_them = plan
                .terms
                .iter()
                .filter(|(terms, _)| terms.period == period)
                .map(|(_, days)| *days)
                .reduce(|one, other| Days::new(one.first.min(other.first), one.end.max(other.end)));
            if let Some((earlier, on_them)) = earlier.zip(on_them) {
                missing = own_periods(on_them.first, period)
                    .find(|own| own.end > earlier.first)
                    .map(|own| {
                        // No further than the quarters that are proposed.
                        let until = start.filter(|start| *start > earlier.first);
                        own.meet(on_them)
                            .meet(Days::new(own.first, until.unwrap_or(own.end)))
                    });
            }
        }
        if charged && missing.is_none() {
            continue;
        }
        share.skipped.push(Skipped {
            own_period: missing.map(Stretch::from),
            ..skip(
                SkipCode::OwnPeriod,
                match missing {
                    Some(own) => format!(
                        "agreed {}, and this bill is for {}, which is no {} of it. Its {} from \
                         {} is on no bill yet: draft an invoice for that {}.",
                        period.as_str(),
                        window.days.text(),
                        period.noun(),
                        period.noun(),
                        own.text(),
                        period.noun()
                    ),
                    None => format!(
                        "agreed {}, and this bill is for {}, which is no {} of it: draft an \
                         invoice for a whole {}.",
                        period.as_str(),
                        window.days.text(),
                        period.noun(),
                        period.noun()
                    ),
                },
            )
        });
    }

    let elsewhere: Vec<(Days, &Invoice)> = plan
        .billed
        .iter()
        .map(|billed| (billed.days.meet(window.days), billed.invoice))
        .filter(|(days, _)| !days.is_empty())
        .collect();
    if let Some((_, invoice)) = elsewhere.first() {
        let named = elsewhere
            .iter()
            .map(|(days, invoice)| format!("{} is on {}", days.text(), invoice.called()))
            .collect::<Vec<_>>()
            .join(", ");
        if share.parts.is_empty() && share.skipped.is_empty() {
            share.skipped.push(Skipped {
                on: Some(invoice_ref(invoice)),
                ..skip(SkipCode::Billed, format!("billed already: {named}"))
            });
        } else if !share.parts.is_empty() {
            share.warnings.push(format!(
                "{}: {named} already, so only the days left are charged here",
                latest.tariff_name
            ));
        }
    }
    share
}

/// What a bill for this window would charge, as days of each set of terms,
/// for a refusal that has to say what is left to do. Asked of the function the
/// bill itself is made with, so that whatever is named here can be drafted.
fn left_over(parts: &[Part<'_>]) -> Vec<(String, String, Days)> {
    let mut left: Vec<(String, String, Days)> = Vec::new();
    for part in parts {
        match left.last_mut() {
            // A month, and the next month of the same terms.
            Some((id, _, days)) if *id == part.terms.id && days.end == part.days.first => {
                days.end = part.days.end;
            }
            _ => left.push((
                part.terms.id.clone(),
                part.terms.tariff_name.clone(),
                part.days,
            )),
        }
    }
    left
}

/// The refusal of a period that is on a bill, and what it may not keep to
/// itself: the days that are on none. They are a plan sold after the month
/// was billed, and one sold by the quarter or the year, which no bill for a
/// month ever charges.
fn period_billed_already(
    customer: &Customer,
    plans: &[Plan<'_>],
    window: Window,
    calendar: &Calendar,
    existing: &Invoice,
    identical: bool,
) -> AppError {
    let mut left = Vec::new();
    let mut own: Vec<Skipped> = Vec::new();
    for plan in plans {
        let share = share_of(plan, window, customer.currency, calendar);
        left.extend(left_over(&share.parts));
        own.extend(
            share
                .skipped
                .into_iter()
                .filter(|skip| skip.code == SkipCode::OwnPeriod),
        );
    }
    let apart: String = own
        .iter()
        .map(|skip| format!(" {} is billed for a period of its own.", skip.tariff_name))
        .collect();
    let on_no_bill = if left.is_empty() {
        "void that invoice first if it is wrong".to_string()
    } else {
        format!(
            "void that invoice first if it is wrong. On no bill yet: {}. Draft an invoice for {} \
             alone",
            left.iter()
                .map(|(_, tariff, days)| format!("{tariff}, {}", days.text()))
                .collect::<Vec<_>>()
                .join("; "),
            if left.len() == 1 {
                "that plan"
            } else {
                "each of those plans"
            }
        )
    };
    AppError::conflict(format!(
        "{} already has {} for {} ({}, {}). Billing a period twice is the mistake this refuses; \
         {on_no_bill}.{apart}",
        customer.name,
        existing.called(),
        if identical {
            "that period"
        } else {
            "a period that overlaps this one"
        },
        Window::of_invoice(existing).days.text(),
        existing.state.as_str()
    ))
    .with_details(json!({
        "reason": SkipCode::Billed,
        "invoice_id": existing.id,
        "number": existing.number,
        "skipped": own,
        "unbilled": left
            .iter()
            .map(|(id, tariff, days)| {
                json!({"subscription_id": id, "tariff_name": tariff,
                       "first_day": Stretch::from(*days).first_day,
                       "last_day": Stretch::from(*days).last_day})
            })
            .collect::<Vec<_>>(),
    }))
}

/// Build a draft invoice for one customer and one period, out of what their
/// subscriptions say they agreed to — not out of the tariffs — and store it.
///
/// "Has this period been billed already?" and the write are one transaction:
/// two drafts asked for at the same moment would otherwise both find nothing
/// and both bill the period.
pub fn draft(
    app: &App,
    settings: &Settings,
    customer: &Customer,
    order: &Order,
) -> AppResult<DraftedInvoice> {
    let calendar = Calendar::of(settings)?;
    db::atomically(app.store(), |conn| {
        // The caller read its copy before this transaction began. The account
        // may have been deleted since, and a draft built from the stale copy
        // would be an invoice for nobody.
        let customer = db::require_customer(conn, &customer.id)?;
        let drafted = build_on(conn, settings, &calendar, &customer, order)?;
        db::put_invoice(conn, &drafted.invoice)?;
        Ok(drafted)
    })
}

/// Work out what a draft invoice would say, without writing anything. This is
/// what a preview is made of: one that guessed, or that had to write to find
/// out, would be worth nothing.
pub fn build(
    app: &App,
    settings: &Settings,
    customer: &Customer,
    order: &Order,
) -> AppResult<DraftedInvoice> {
    let mut drafted = build_on(
        app.store(),
        settings,
        &Calendar::of(settings)?,
        customer,
        order,
    )?;
    // An invoice nobody wrote has no id anybody could open.
    drafted.invoice.id = String::new();
    drafted.dry_run = true;
    Ok(drafted)
}

fn build_on(
    sql: &impl db::Sql,
    settings: &Settings,
    calendar: &Calendar,
    customer: &Customer,
    order: &Order,
) -> AppResult<DraftedInvoice> {
    let now = util::now_ms();
    let window = order.window;
    let (subscriptions, invoices) = plans::books(sql, &customer.id)?;
    let all = plans::plans(&subscriptions, &invoices, calendar);
    let mut parts: Vec<Part<'_>> = Vec::new();
    let mut skipped: Vec<Skipped> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut lines: Vec<InvoiceLine> = Vec::new();
    let mut earlier = None;
    if window.span != Span::Charge {
        let wanted: Vec<&Plan<'_>> = match &order.subscription_id {
            Some(id) => {
                let plan = all.iter().find(|plan| plan.is_made_of(id)).ok_or_else(|| {
                    AppError::invalid(format!("{} has no such plan", customer.name))
                })?;
                vec![plan]
            }
            None => {
                if let Some((existing, identical)) = billed_already(&invoices, window) {
                    return Err(period_billed_already(
                        customer, &all, window, calendar, existing, identical,
                    ));
                }
                all.iter().collect()
            }
        };
        earlier = plans::left_before(&wanted, calendar, window.days.first);
        for plan in wanted {
            let share = share_of(plan, window, customer.currency, calendar);
            if customer.state == CustomerState::Cancelled
                && plan.end().is_none()
                && !share.parts.is_empty()
            {
                warnings.push(format!(
                    "{} is cancelled and {} has no last day, so it is charged to the end of this \
                     period: end the plan with its last day first if they left before that",
                    customer.name,
                    plan.last().tariff_name
                ));
            }
            parts.extend(share.parts);
            skipped.extend(share.skipped);
            warnings.extend(share.warnings);
        }
        // In the order the days came, which is how a bill is read.
        parts.sort_by_key(|part| part.days.first);
        lines = parts
            .iter()
            .zip(charges(&parts)?)
            .map(|(part, (amount, proration))| line_of(calendar, part, amount, proration))
            .collect();
    }
    if let Some(charge) = &order.charge {
        let line = adjustment(&charge.description, charge.amount, customer.currency)?;
        if charge.amount.minor <= 0 {
            return Err(AppError::invalid(
                "a charge is for something, so it is more than nothing. What a customer is owed \
                 is a credit note, which carries its reason.",
            ));
        }
        lines.push(line);
    }
    if lines.is_empty() && !order.allow_empty {
        return Err(nothing_to_bill(customer, all.len(), &skipped));
    }
    if !skipped.is_empty() {
        warnings.push(if skipped.len() == 1 {
            "1 plan is not charged on this invoice, and says why".to_string()
        } else {
            format!(
                "{} plans are not charged on this invoice; each says why",
                skipped.len()
            )
        });
    }
    let mut invoice = Invoice {
        id: util::new_id(),
        number: None,
        customer_id: customer.id.clone(),
        customer_name: customer.name.clone(),
        currency: customer.currency,
        state: InvoiceState::Draft,
        period_start: calendar.first_moment_of(window.days.first),
        period_end: calendar.first_moment_of(window.days.end),
        span: Some(window.span),
        for_subscription: order.subscription_id.clone(),
        rounding: settings.rounding_step(customer.currency),
        utc_offset_minutes: calendar.offset_minutes(),
        lines,
        total: Money::zero(customer.currency),
        created_at: now,
        updated_at: now,
        ..Invoice::default()
    };
    round_and_add_up(&mut invoice)?;
    Ok(DraftedInvoice {
        invoice,
        skipped,
        warnings,
        earlier,
        dry_run: false,
    })
}

/// The line that charges a part. Its days are written as moments of the
/// calendar the invoice is written in, whichever one the plan was agreed in:
/// an invoice is read in one calendar.
fn line_of(
    calendar: &Calendar,
    part: &Part<'_>,
    amount: Money,
    proration: Option<Proration>,
) -> InvoiceLine {
    let terms = part.terms;
    InvoiceLine {
        id: util::new_id(),
        kind: LineKind::Subscription,
        description: format!(
            "{} — {} Mbit/s{}",
            terms.tariff_name,
            terms.mbit,
            if proration.is_some() {
                " (part period)"
            } else {
                ""
            }
        ),
        subscription_id: Some(terms.id.clone()),
        tariff_name: Some(terms.tariff_name.clone()),
        mbit: Some(terms.mbit),
        unit: Some(terms.unit),
        unit_price: Some(terms.unit_price),
        full_period_price: Some(terms.price),
        period_start: Some(calendar.first_moment_of(part.days.first)),
        period_end: Some(calendar.first_moment_of(part.days.end)),
        prorated: proration,
        amount,
    }
}

/// Why a customer has no invoice for a period, said so that somebody can act
/// on it.
///
/// Three different things end here and they are not to be confused. A customer
/// with no plan in force in the period has nothing to bill. One whose every
/// day in it is on a bill has been billed. And one whose plan *is* in force
/// and could not be charged — a yearly plan in a month of it, a price in
/// another currency — has something to bill that this period cannot, and the
/// reasons are the whole of what the operator needs: they are in the message,
/// because a refusal may be all that is shown, and in `details.skipped` for a
/// caller that wants them apart.
fn nothing_to_bill(customer: &Customer, plans: usize, skipped: &[Skipped]) -> AppError {
    if skipped.is_empty() {
        return AppError::invalid(format!(
            "{} has nothing to bill for that period: {} on the account, none of them in force in \
             it",
            customer.name,
            counted(plans, "plan")
        ))
        .with_details(json!({"reason": "nothing"}));
    }
    let reasons = skipped
        .iter()
        .map(|skip| format!("{} — {}", skip.tariff_name, skip.reason))
        .collect::<Vec<_>>()
        .join("; ");
    if skipped.iter().all(|skip| skip.code == SkipCode::Billed) {
        let on = skipped.iter().find_map(|skip| skip.on.as_ref());
        return AppError::conflict(format!(
            "{} already has a bill for every day of that period: {reasons}. Billing a day twice \
             is the mistake this refuses; void that invoice first if it is wrong.",
            customer.name
        ))
        .with_details(json!({
            "reason": SkipCode::Billed,
            "invoice_id": on.map(|on| &on.id),
            "number": on.and_then(|on| on.number.as_ref()),
            "skipped": skipped,
        }));
    }
    let reason = skipped
        .iter()
        .map(|skip| skip.code)
        .find(|code| *code != SkipCode::Billed);
    AppError::invalid(format!(
        "{} has nothing this invoice can charge for that period, though {} in force in it: \
         {reasons}",
        customer.name,
        if skipped.len() == 1 {
            "1 plan was".to_string()
        } else {
            format!("{} plans were", skipped.len())
        }
    ))
    .with_details(json!({"reason": reason, "skipped": skipped}))
}

// ----------------------------------------------------------------- rounding

/// To the nearest whole number of steps, a half up. A bill for something is
/// never rounded to nothing: it is one step.
fn nearest(minor: i64, step: i64) -> i64 {
    let rest = minor.rem_euclid(step);
    let down = minor - rest;
    let rounded = if i128::from(rest) * 2 >= i128::from(step) {
        down.saturating_add(step)
    } else {
        down
    };
    if rounded == 0 { step } else { rounded }
}

/// Add a draft's lines up, with the line that rounds the sum when bills in
/// this currency are rounded. The only place a rounding line is written, and
/// it is written afresh each time: it says what the other lines need and
/// nothing else.
fn round_and_add_up(invoice: &mut Invoice) -> AppResult<()> {
    invoice.lines.retain(|line| line.kind != LineKind::Rounding);
    let sum = invoice.sum_lines()?;
    if let Some(step) = invoice.rounding.filter(|step| *step > 0)
        && sum.minor > 0
    {
        let difference = nearest(sum.minor, step) - sum.minor;
        if difference != 0 {
            invoice.lines.push(InvoiceLine {
                id: util::new_id(),
                kind: LineKind::Rounding,
                description: format!(
                    "Rounded to the nearest {}",
                    Money::new(step, invoice.currency).said()
                ),
                amount: Money::new(difference, invoice.currency),
                ..InvoiceLine::default()
            });
        }
    }
    invoice.total = invoice.sum_lines()?;
    Ok(())
}

/// A line somebody adds by hand to a draft: an installation, a discount, a
/// correction. Or the line that rounds it, which is `round_to` and nothing
/// beside it: a draft from before bills in its currency were rounded gets one
/// that way, and one that was taken off is put back.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LineInput {
    pub invoice_id: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub amount: Option<Money>,
    /// What this draft's total is rounded to, in minor units, here and as
    /// often as its lines change ([`Invoice::rounding`]).
    #[serde(default)]
    pub round_to: Option<i64>,
}

pub fn add_line(app: &App, input: LineInput) -> AppResult<Invoice> {
    db::atomically(app.store(), |conn| {
        let mut invoice = db::require_invoice(conn, &input.invoice_id)?;
        require_draft(&invoice, "add a line to")?;
        match (input.amount, input.round_to) {
            (Some(amount), None) => {
                invoice
                    .lines
                    .push(adjustment(&input.description, amount, invoice.currency)?);
            }
            (None, Some(step)) if input.description.is_empty() => {
                if !(1..=LARGEST_ROUNDING).contains(&step) {
                    return Err(AppError::invalid(format!(
                        "a bill is rounded to a whole number of its currency's smallest unit, \
                         from 1 to {LARGEST_ROUNDING}; to leave it exact, take its rounding \
                         line off"
                    )));
                }
                invoice.rounding = Some(step);
            }
            (None, None) => return Err(AppError::invalid("a line needs an amount")),
            _ => {
                return Err(AppError::invalid(
                    "a line is either something somebody writes, with its amount, or the \
                     rounding of the bill, which has no words of its own: ask for one of the two",
                ));
            }
        }
        // Each line is within the limit; enough of them together need not be.
        round_and_add_up(&mut invoice)?;
        invoice.total.enterable("an invoice's total")?;
        invoice.updated_at = util::now_ms();
        db::put_invoice(conn, &invoice)?;
        Ok(invoice)
    })
}

/// A line somebody wrote, for an invoice in this currency.
fn adjustment(description: &str, amount: Money, currency: Currency) -> AppResult<InvoiceLine> {
    if description.trim().is_empty() {
        return Err(AppError::invalid("a line needs a description"));
    }
    if amount.currency != currency {
        return Err(AppError::invalid(format!(
            "this invoice is in {currency} and the line is in {}: an invoice is in one currency",
            amount.currency
        )));
    }
    Ok(InvoiceLine {
        id: util::new_id(),
        kind: LineKind::Adjustment,
        description: description.trim().to_string(),
        amount: amount.enterable("a line")?,
        ..InvoiceLine::default()
    })
}

/// Take a line off a draft. Taking the rounding off leaves this draft
/// unrounded, whatever the setting: somebody looked at this bill and decided.
pub fn remove_line(app: &App, invoice_id: &str, line_id: &str) -> AppResult<Invoice> {
    db::atomically(app.store(), |conn| {
        let mut invoice = db::require_invoice(conn, invoice_id)?;
        require_draft(&invoice, "remove a line from")?;
        let Some(at) = invoice.lines.iter().position(|line| line.id == line_id) else {
            return Err(AppError::not_found("that line").with_details(json!({"id": line_id})));
        };
        if invoice.lines.remove(at).kind == LineKind::Rounding {
            invoice.rounding = None;
        }
        round_and_add_up(&mut invoice)?;
        invoice.updated_at = util::now_ms();
        db::put_invoice(conn, &invoice)?;
        Ok(invoice)
    })
}

/// How a refusal names an invoice: by its number, and never by an id nobody
/// has seen.
fn named(invoice: &Invoice) -> String {
    match &invoice.number {
        Some(number) => format!("invoice {number}"),
        None => "that draft".to_string(),
    }
}

fn require_draft(invoice: &Invoice, what: &str) -> AppResult<()> {
    match invoice.state {
        InvoiceState::Draft => Ok(()),
        InvoiceState::Issued => Err(AppError::conflict(format!(
            "{} has been issued, so nothing may {what} it. An issued invoice is never \
             recalculated: if it is wrong, void it and issue a new one, so the trail shows what \
             happened.",
            named(invoice)
        ))),
        InvoiceState::Void => Err(AppError::conflict(format!(
            "{} is void{}",
            named(invoice),
            if invoice.void_reason.is_empty() {
                String::new()
            } else {
                format!(" ({})", invoice.void_reason)
            }
        ))),
    }
}

/// Freeze a draft and give it its number. After this the figures are history.
///
/// `issued_at` is for entering an invoice that already exists on paper — an
/// ISP migrating its books into Nocturne has a year of them, and refusing
/// anything with a date in the past would mean typing them in as if they
/// were new. It may not be in the future: an invoice nobody has sent yet is
/// a draft.
///
/// **A due date is a day**, in the calendar the invoice was drafted in — the
/// same one its period is days of. It may be the day of issue and may not be
/// a day before it, whatever the hour of either; and the year in the number
/// is that calendar's year, so an invoice issued in the first hours of 1
/// January is numbered in the new year wherever UTC still is.
///
/// The number is taken in the same transaction that freezes the invoice, so
/// a draft issued twice at once is issued once, and the call that lost takes
/// no number with it.
pub fn issue(
    app: &App,
    settings: &Settings,
    id: &str,
    due_at: Option<i64>,
    issued_at: Option<i64>,
) -> AppResult<Invoice> {
    db::atomically(app.store(), |conn| {
        let mut invoice = db::require_invoice(conn, id)?;
        let year = settle_terms(&mut invoice, settings, due_at, issued_at, util::now_ms())?;
        invoice.number = Some(db::next_invoice_number(
            conn,
            year,
            &settings.invoice_number_prefix,
        )?);
        invoice.state = InvoiceState::Issued;
        db::put_invoice(conn, &invoice)?;
        Ok(invoice)
    })
}

/// What a draft would be issued as: every check [`issue`] makes, the dates it
/// would carry, and nothing written. It is still a draft and has no number.
pub fn would_issue(
    app: &App,
    settings: &Settings,
    id: &str,
    due_at: Option<i64>,
    issued_at: Option<i64>,
) -> AppResult<Invoice> {
    let mut invoice = db::require_invoice(app.store(), id)?;
    settle_terms(&mut invoice, settings, due_at, issued_at, util::now_ms())?;
    Ok(invoice)
}

/// Put the total and the dates on a draft that is about to be issued, or
/// refuse it. Answers with the year its number is counted in.
fn settle_terms(
    invoice: &mut Invoice,
    settings: &Settings,
    due_at: Option<i64>,
    issued_at: Option<i64>,
    now: i64,
) -> AppResult<i32> {
    require_draft(invoice, "issue")?;
    if invoice.lines.is_empty() {
        return Err(AppError::invalid(
            "an invoice with no lines charges nothing: add what it is for, or void the draft",
        ));
    }
    // The last arithmetic this invoice will ever have done to it.
    invoice.total = invoice.sum_lines()?.enterable("an invoice's total")?;
    if invoice.total.is_negative() {
        return Err(AppError::invalid(format!(
            "this invoice comes to {}, which is less than nothing: an invoice asks a customer \
             for money and cannot owe them any. What they are owed is a credit note, which \
             carries its reason; take the line that is too large off this draft, or void it.",
            invoice.total.said()
        )));
    }
    let issued = dated(issued_at, now)?;
    if issued > now {
        // By Nocturne's count a day somebody typed may not have come, when
        // it is that count that is behind.
        clock::believed()?;
        return Err(AppError::invalid(
            "an invoice cannot be issued in the future: until it goes out it is a draft",
        ));
    }
    let calendar = Calendar::stored(invoice.utc_offset_minutes);
    let due = due_at.unwrap_or_else(|| {
        // Whole days on from the moment of issue: the same time of day,
        // so many days later, which in a calendar with a fixed offset is
        // that many days on.
        issued.saturating_add(i64::from(settings.payment_terms_days) * DAY_MS)
    });
    if calendar.day(due) < calendar.day(issued) {
        return Err(AppError::invalid(format!(
            "an invoice cannot fall due before the day it is issued: it would be issued on {} \
             and due on {}",
            calendar.date_text(issued),
            calendar.date_text(due)
        )));
    }
    invoice.issued_at = Some(issued);
    invoice.due_at = Some(due);
    invoice.updated_at = now;
    calendar.year(issued)
}

/// Withdraw an invoice, with a reason. The document stays.
///
/// Refused while anything still stands against it. A recorded payment would
/// be money that came in for an invoice that no longer exists; an issued
/// credit note would be a numbered document the customer was given, left
/// writing off nothing, with no reason recorded for why it stopped counting.
/// Each is withdrawn first, with its own reason, and then the invoice can be.
pub fn void(app: &App, id: &str, reason: &str) -> AppResult<Invoice> {
    db::atomically(app.store(), |conn| void_on(conn, id, reason))
}

fn void_on(conn: &Connection, id: &str, reason: &str) -> AppResult<Invoice> {
    let mut invoice = db::require_invoice(conn, id)?;
    if reason.trim().is_empty() {
        return Err(AppError::invalid(
            "voiding an invoice needs a reason: it is what the trail will say happened",
        ));
    }
    if invoice.state == InvoiceState::Void {
        return Err(AppError::conflict("that invoice is already void"));
    }
    let settled = db::payments(
        conn,
        &db::PaymentQuery {
            invoice_id: Some(invoice.id.clone()),
            state: Some("recorded".to_string()),
            ..db::PaymentQuery::default()
        },
    )?;
    if !settled.is_empty() {
        return Err(AppError::conflict(format!(
            "{} recorded against {}, and voiding it would hide money that was actually received. \
             Void the payment first if it was recorded in error.",
            if settled.len() == 1 {
                "1 payment is".to_string()
            } else {
                format!("{} payments are", settled.len())
            },
            named(&invoice)
        )));
    }
    let credited = db::credits(
        conn,
        &db::CreditQuery {
            invoice_id: Some(invoice.id.clone()),
            state: Some("issued".to_string()),
            ..db::CreditQuery::default()
        },
    )?;
    if !credited.is_empty() {
        return Err(AppError::conflict(format!(
            "{} against {} ({}), and voiding it would leave what was written off standing \
             against nothing: it would stop counting anywhere, with no reason recorded. Void \
             each credit note first, with its own reason. If this invoice is being reissued, \
             credit the replacement once it has been issued.",
            if credited.len() == 1 {
                "1 credit note stands".to_string()
            } else {
                format!("{} credit notes stand", credited.len())
            },
            named(&invoice),
            credited
                .iter()
                .map(|note| note.number.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )));
    }
    let now = util::now_ms();
    invoice.state = InvoiceState::Void;
    invoice.voided_at = Some(now);
    invoice.void_reason = reason.trim().to_string();
    invoice.updated_at = now;
    db::put_invoice(conn, &invoice)?;
    Ok(invoice)
}

#[derive(Debug, Serialize)]
pub struct Reissued {
    pub voided: Invoice,
    pub draft: Invoice,
    pub note: String,
}

/// Void an invoice and start a draft that replaces it, carrying its lines
/// over so the correction can be made before it is issued.
///
/// One transaction: the void, the replacement and the link between them all
/// happen or none does, so there is never a void invoice whose replacement
/// was not written. Whatever [`void`] refuses, this refuses.
pub fn reissue(app: &App, id: &str, reason: &str) -> AppResult<Reissued> {
    db::atomically(app.store(), |conn| {
        let now = util::now_ms();
        let original = db::require_invoice(conn, id)?;
        let mut voided = void_on(conn, id, reason)?;
        let mut draft = Invoice {
            id: util::new_id(),
            number: None,
            customer_id: original.customer_id.clone(),
            customer_name: original.customer_name.clone(),
            currency: original.currency,
            state: InvoiceState::Draft,
            period_start: original.period_start,
            period_end: original.period_end,
            span: original.span,
            for_subscription: original.for_subscription.clone(),
            // Rounded as the original was, so that a corrected line is
            // rounded again the same way.
            rounding: original.rounding,
            // The same days, so the same calendar: the lines' periods came
            // across with it.
            utc_offset_minutes: original.utc_offset_minutes,
            // The lines are copied, with new ids: the original's are untouched.
            lines: original
                .lines
                .iter()
                .map(|line| InvoiceLine {
                    id: util::new_id(),
                    ..line.clone()
                })
                .collect(),
            total: original.total,
            replaces: Some(original.id.clone()),
            // The original as it was before this voided it, and the reason
            // that `void_on` has already insisted on.
            note: format!("replaces {}: {}", original.called(), reason.trim()),
            created_at: now,
            updated_at: now,
            ..Invoice::default()
        };
        draft.total = draft.sum_lines()?;
        db::put_invoice(conn, &draft)?;
        voided.replaced_by = Some(draft.id.clone());
        voided.updated_at = now;
        db::put_invoice(conn, &voided)?;
        Ok(Reissued {
            voided,
            draft,
            note: "the original is void and still readable; the replacement is a draft, so the \
                   correction can be made before anybody is asked to pay it"
                .to_string(),
        })
    })
}

// ------------------------------------------------------------------ payments

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PaymentInput {
    pub customer_id: String,
    /// The invoice it settles. Leave it out for a payment on account.
    #[serde(default)]
    pub invoice_id: Option<String>,
    pub amount: Money,
    /// Cash, bank transfer, a mobile wallet — the ISP's own words.
    #[serde(default)]
    pub method: String,
    #[serde(default)]
    pub reference: String,
    #[serde(default)]
    pub note: String,
    /// When the money changed hands; now by default.
    #[serde(default)]
    pub at: Option<i64>,
    /// Required when the money is in a currency other than the invoice's.
    #[serde(default)]
    pub conversion: Option<ConversionInput>,
}

#[derive(Debug, Serialize)]
pub struct RecordedPayment {
    pub payment: Payment,
    /// The invoice as it now reads, when the payment settles one.
    pub invoice: Option<InvoiceView>,
    pub warnings: Vec<String>,
}

pub fn record_payment(
    app: &App,
    calendar: &Calendar,
    input: PaymentInput,
) -> AppResult<RecordedPayment> {
    db::atomically(app.store(), |conn| {
        let now = util::now_ms();
        let at = dated(input.at, now)?;
        let customer = db::require_customer(conn, input.customer_id.trim())?;
        if input.amount.minor <= 0 {
            return Err(AppError::invalid(
                "a payment is what was received, so it is more than nothing. A correction is a \
                 void of the payment that was wrong, not a negative one.",
            ));
        }
        input.amount.enterable("a payment")?;
        if input.method.trim().is_empty() {
            return Err(AppError::invalid(
                "say how the money came in (cash, bank transfer, a wallet): a payment with no \
                 method cannot be reconciled against anything",
            ));
        }
        let mut warnings: Vec<String> = Vec::new();
        let invoice = match input
            .invoice_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
        {
            Some(id) => Some(db::require_invoice(conn, id)?),
            None => None,
        };

        let (conversion, settled, settled_exact) = match &invoice {
            None => {
                if input.conversion.is_some() {
                    return Err(AppError::invalid(
                        "a rate belongs to a payment that settles an invoice in another currency; \
                         this one is on account, so it is simply the amount that was received",
                    ));
                }
                (None, None, true)
            }
            Some(invoice) => {
                if invoice.customer_id != customer.id {
                    return Err(AppError::invalid(format!(
                        "{} belongs to another customer",
                        named(invoice)
                    )));
                }
                match invoice.state {
                    InvoiceState::Issued => {}
                    InvoiceState::Draft => {
                        return Err(AppError::conflict(
                            "that invoice is still a draft: issue it before taking money against \
                             it, or record the payment on account",
                        ));
                    }
                    InvoiceState::Void => {
                        return Err(AppError::conflict(format!(
                            "{} is void; record the payment against the invoice that replaced \
                             it, or on account",
                            named(invoice)
                        )));
                    }
                }
                if input.amount.currency == invoice.currency {
                    if input.conversion.is_some() {
                        return Err(AppError::invalid(format!(
                            "this payment and {} are both in {}: there is nothing to convert, so \
                             no rate is recorded",
                            named(invoice),
                            invoice.currency
                        )));
                    }
                    (None, Some(input.amount), true)
                } else {
                    let conversion = input
                        .conversion
                        .as_ref()
                        .ok_or_else(|| {
                            AppError::invalid(format!(
                                "this payment is in {} and the invoice is in {}. Enter the rate \
                                 you actually got: there is no rate feed, and nothing here will \
                                 guess one.",
                                input.amount.currency, invoice.currency
                            ))
                        })?
                        .resolve(at)?;
                    if !conversion.relates(input.amount.currency, invoice.currency) {
                        return Err(AppError::invalid(format!(
                            "that rate is between {} and {}, and this payment settles {} against \
                             an invoice in {}",
                            conversion.from, conversion.to, input.amount.currency, invoice.currency
                        )));
                    }
                    let applied = conversion.apply(input.amount)?;
                    // What it settles is added up as well, in the invoice's
                    // currency, and a rate can make a sensible amount absurd.
                    applied.amount.enterable("what this payment settles")?;
                    if !applied.exact {
                        warnings.push(format!(
                            "at that rate {} is {}, which was rounded, and that is what the \
                             invoice is settled by; the rate and the amount received are both \
                             recorded",
                            input.amount.said(),
                            applied.amount.said()
                        ));
                    }
                    (Some(conversion), Some(applied.amount), applied.exact)
                }
            }
        };

        let payment = Payment {
            id: util::new_id(),
            customer_id: customer.id.clone(),
            invoice_id: invoice.as_ref().map(|invoice| invoice.id.clone()),
            amount: input.amount,
            conversion,
            settled,
            settled_exact,
            method: input.method.trim().to_string(),
            reference: input.reference.trim().to_string(),
            note: input.note,
            at,
            state: PaymentState::Recorded,
            void_reason: String::new(),
            voided_at: None,
            recorded_at: now,
        };
        db::put_payment(conn, &payment)?;

        let view = match invoice {
            Some(invoice) => {
                let view = invoice_view(conn, calendar, invoice, now)?;
                if view.outstanding.is_negative() {
                    warnings.push(format!(
                        "{} is now overpaid by {}; the extra stays recorded against it rather \
                         than being moved anywhere on its own",
                        named(&view.invoice),
                        Money::new(-view.outstanding.minor, view.outstanding.currency).said()
                    ));
                }
                Some(view)
            }
            None => None,
        };
        Ok(RecordedPayment {
            payment,
            invoice: view,
            warnings,
        })
    })
}

pub fn void_payment(app: &App, id: &str, reason: &str) -> AppResult<Payment> {
    db::atomically(app.store(), |conn| {
        let mut payment = db::require_payment(conn, id)?;
        if reason.trim().is_empty() {
            return Err(AppError::invalid(
                "voiding a payment needs a reason: money that was recorded and then withdrawn has \
                 to say why",
            ));
        }
        if payment.state == PaymentState::Void {
            return Err(AppError::conflict("that payment is already void"));
        }
        payment.state = PaymentState::Void;
        payment.void_reason = reason.trim().to_string();
        payment.voided_at = Some(util::now_ms());
        db::put_payment(conn, &payment)?;
        Ok(payment)
    })
}

// ----------------------------------------------------------- credit notes

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreditInput {
    pub customer_id: String,
    /// The invoice to credit. Leave it out to credit the account, which is
    /// what to do when what is being made good is not one invoice.
    #[serde(default)]
    pub invoice_id: Option<String>,
    pub amount: Money,
    pub reason: String,
    #[serde(default)]
    pub note: String,
    /// When it was agreed; now by default.
    #[serde(default)]
    pub at: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct IssuedCredit {
    pub credit: CreditNote,
    /// The invoice as it now reads, when the note credits one.
    pub invoice: Option<InvoiceView>,
    pub warnings: Vec<String>,
}

/// Write off money a customer owes, as a document.
///
/// Deliberately not a negative payment and not an edit to the invoice: the
/// invoice's figures are what was charged, and this stands beside them. It
/// also records nothing about money leaving the business, because this
/// feature does not know whether any did.
pub fn issue_credit(
    app: &App,
    settings: &Settings,
    calendar: &Calendar,
    input: CreditInput,
) -> AppResult<IssuedCredit> {
    db::atomically(app.store(), |conn| {
        let now = util::now_ms();
        let at = dated(input.at, now)?;
        let customer = db::require_customer(conn, input.customer_id.trim())?;
        if input.amount.minor <= 0 {
            return Err(AppError::invalid(
                "a credit note is an amount a customer no longer owes, so it is more than \
                 nothing. To charge them for something, raise an invoice; to undo a credit note, \
                 void it.",
            ));
        }
        input.amount.enterable("a credit note")?;
        if input.reason.trim().is_empty() {
            return Err(AppError::invalid(
                "say why this is being credited: an amount a customer stopped owing with no \
                 reason recorded cannot be told apart from a mistake six months later",
            ));
        }
        // No conversion, ever: a credit note moves no money, so there is no
        // rate anybody actually got, and inventing one here would put a
        // made-up figure into the ledger.
        if input.amount.currency != customer.currency {
            return Err(AppError::invalid(format!(
                "{} is billed in {}, and this note is in {}. A credit note is written in the \
                 currency the customer is billed in — no money moves, so there is no rate to \
                 convert it at.",
                customer.name, customer.currency, input.amount.currency
            )));
        }

        let mut warnings: Vec<String> = Vec::new();
        let invoice = match input
            .invoice_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
        {
            Some(id) => Some(creditable_invoice(conn, &customer.id, id, input.amount)?),
            None => None,
        };

        // The business's year, as an invoice's number is: a note agreed in
        // the first hours of 1 January is this year's.
        let year = calendar.year(at)?;
        let credit = CreditNote {
            id: util::new_id(),
            number: db::next_credit_number(conn, year, &settings.invoice_number_prefix)?,
            customer_id: customer.id.clone(),
            invoice_id: invoice.as_ref().map(|invoice| invoice.id.clone()),
            amount: input.amount,
            reason: input.reason.trim().to_string(),
            note: input.note,
            at,
            allocated_at: None,
            state: CreditState::Issued,
            void_reason: String::new(),
            voided_at: None,
            recorded_at: now,
        };
        db::put_credit(conn, &credit)?;

        let view = match invoice {
            Some(invoice) => {
                let view = invoice_view(conn, calendar, invoice, now)?;
                warnings.extend(in_credit_warning(&view));
                Some(view)
            }
            None => {
                warnings.push(
                    "this note credits the account rather than an invoice, so it reduces nothing \
                     until somebody sets it against one"
                        .to_string(),
                );
                None
            }
        };
        Ok(IssuedCredit {
            credit,
            invoice: view,
            warnings,
        })
    })
}

/// The invoice a credit note of `amount` may stand against: this customer's,
/// issued, and with that much of its total not yet credited. One rule for a
/// note issued against an invoice and for one set against it afterwards.
fn creditable_invoice(
    conn: &Connection,
    customer_id: &str,
    invoice_id: &str,
    amount: Money,
) -> AppResult<Invoice> {
    let invoice = db::require_invoice(conn, invoice_id)?;
    let name = named(&invoice);
    if invoice.customer_id != customer_id {
        return Err(AppError::invalid(format!(
            "{name} belongs to another customer"
        )));
    }
    match invoice.state {
        InvoiceState::Issued => {}
        InvoiceState::Draft => {
            return Err(AppError::conflict(
                "that invoice is still a draft, so nobody owes it yet: change the draft, or \
                 issue it first and then credit it",
            ));
        }
        InvoiceState::Void => {
            return Err(AppError::conflict(format!(
                "{name} is void, so nothing is owed on it to credit"
            )));
        }
    }
    if amount.currency != invoice.currency {
        return Err(AppError::invalid(format!(
            "{name} is in {} and this note is in {}: a credit note moves no money, so there is no \
             rate to convert it at",
            invoice.currency, amount.currency
        )));
    }
    // You cannot credit more than you charged. The cap is the invoice's total
    // rather than what is left outstanding, so that crediting an invoice a
    // customer has already paid is allowed — that is a real case, and it
    // leaves them in credit rather than silently refusing.
    let already = db::credited_of_invoice(conn, &invoice)?;
    let after = already.plus(amount)?;
    if after.minor > invoice.total.minor {
        return Err(AppError::invalid(format!(
            "{name} is for {} and {} of it has already been credited, so this note of {} would \
             write off more than was ever charged",
            invoice.total.said(),
            already.said(),
            amount.said()
        )));
    }
    Ok(invoice)
}

/// Said when a credit note leaves an invoice settled beyond its total.
fn in_credit_warning(view: &InvoiceView) -> Option<String> {
    view.outstanding.is_negative().then(|| {
        format!(
            "with this credit, {} is settled {} beyond its total. That stands in the customer's \
             favour rather than reducing a debt: their balance and the arrears report show it as \
             overpaid, and it is not taken off anything else they owe.",
            named(&view.invoice),
            Money::new(-view.outstanding.minor, view.outstanding.currency).said()
        )
    })
}

/// Set a credit note that was issued on the account against one invoice.
///
/// It is the same document — same number, same amount, same reason — now
/// reducing a particular debt, under the same rule as a note issued against
/// that invoice in the first place. It happens once: moving a note from one
/// invoice to another is a void, with its reason, and a new note, so that
/// the trail shows both.
pub fn allocate_credit(
    app: &App,
    calendar: &Calendar,
    id: &str,
    invoice_id: &str,
) -> AppResult<IssuedCredit> {
    db::atomically(app.store(), |conn| {
        let now = util::now_ms();
        let mut credit = db::require_credit(conn, id.trim())?;
        if credit.state == CreditState::Void {
            return Err(AppError::conflict(format!(
                "credit note {} is void{}, so it credits nothing. Issue a new one against the \
                 invoice instead.",
                credit.number,
                if credit.void_reason.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", credit.void_reason)
                }
            )));
        }
        if let Some(current) = &credit.invoice_id {
            let against = db::invoice(conn, current)?
                .map_or_else(|| "an invoice".to_string(), |invoice| named(&invoice));
            return Err(AppError::conflict(format!(
                "credit note {} is already set against {against}. To credit a different invoice, \
                 void this note with a reason and issue another, so the trail shows both.",
                credit.number
            )));
        }
        let invoice_id = invoice_id.trim();
        if invoice_id.is_empty() {
            return Err(AppError::invalid(
                "say which invoice to set this credit note against",
            ));
        }
        let invoice = creditable_invoice(conn, &credit.customer_id, invoice_id, credit.amount)?;
        credit.invoice_id = Some(invoice.id.clone());
        credit.allocated_at = Some(now);
        db::put_credit(conn, &credit)?;
        let view = invoice_view(conn, calendar, invoice, now)?;
        let warnings: Vec<String> = in_credit_warning(&view).into_iter().collect();
        Ok(IssuedCredit {
            credit,
            invoice: Some(view),
            warnings,
        })
    })
}

/// Withdraw a credit note, with a reason. The debt it cancelled comes back.
pub fn void_credit(app: &App, id: &str, reason: &str) -> AppResult<CreditNote> {
    db::atomically(app.store(), |conn| {
        let mut credit = db::require_credit(conn, id)?;
        if reason.trim().is_empty() {
            return Err(AppError::invalid(
                "voiding a credit note needs a reason: it puts back money a customer had been \
                 told they no longer owed",
            ));
        }
        if credit.state == CreditState::Void {
            return Err(AppError::conflict("that credit note is already void"));
        }
        credit.state = CreditState::Void;
        credit.void_reason = reason.trim().to_string();
        credit.voided_at = Some(util::now_ms());
        db::put_credit(conn, &credit)?;
        Ok(credit)
    })
}

// -------------------------------------------------------------------- views

/// What to call an invoice, from its state, its payments and the clock. Not
/// stored: there is one copy of this truth and it is the payments.
///
/// `today` is the business's calendar, which is what says whether the due
/// day is over ([`Calendar::days_overdue`]).
pub fn status_of(
    invoice: &Invoice,
    paid: Money,
    credited: Money,
    today: &Calendar,
    now: i64,
) -> InvoiceStatus {
    match invoice.state {
        InvoiceState::Draft => InvoiceStatus::Draft,
        InvoiceState::Void => InvoiceStatus::Void,
        InvoiceState::Issued => {
            // Wider than the ledger's own figures, so that a row from before
            // amounts were bounded cannot make this arithmetic wrap.
            let total = i128::from(invoice.total.minor);
            let paid = i128::from(paid.minor);
            let credited = i128::from(credited.minor);
            let settled = paid + credited >= total;
            // Nothing more is owed. Which word applies turns on what made it
            // so. `Paid` is a claim that the customer's money arrived for all
            // of it, so there has to have been some: an invoice that comes
            // to nothing is not paid by nobody paying it. `Credited` is for
            // an invoice that a write-off was needed to clear — asked second,
            // because asking it first would take `Paid` away from an invoice
            // settled in full the day somebody adds a goodwill credit to it.
            if paid >= total && paid > 0 {
                InvoiceStatus::Paid
            } else if settled && credited > 0 {
                InvoiceStatus::Credited
            } else if settled {
                // Nothing was ever owed on it, and nothing settled it. It is
                // an issued invoice, and it can never be late.
                InvoiceStatus::Issued
            } else if overdue_by(invoice, today, now).is_some() {
                InvoiceStatus::Overdue
            } else if paid > 0 {
                InvoiceStatus::PartPaid
            } else {
                // A part-credited invoice with no payment is still simply
                // issued or overdue: money is owed, and nobody has paid any
                // of it. The credit shows in the figures, not in the word.
                InvoiceStatus::Issued
            }
        }
    }
}

/// How many days past its due day an invoice is, or `None` while that day is
/// not over. The due day is read in the calendar the invoice was written in.
fn overdue_by(invoice: &Invoice, today: &Calendar, now: i64) -> Option<i64> {
    today.days_overdue(
        invoice.due_at?,
        Calendar::stored(invoice.utc_offset_minutes),
        now,
    )
}

pub fn invoice_view(
    sql: &impl db::Sql,
    today: &Calendar,
    invoice: Invoice,
    now: i64,
) -> AppResult<InvoiceView> {
    let paid = db::settled_of_invoice(sql, &invoice)?;
    let payments = db::payments(
        sql,
        &db::PaymentQuery {
            invoice_id: Some(invoice.id.clone()),
            limit: Some(500),
            ..db::PaymentQuery::default()
        },
    )?;
    let credited = db::credited_of_invoice(sql, &invoice)?;
    let credits = db::credits(
        sql,
        &db::CreditQuery {
            invoice_id: Some(invoice.id.clone()),
            limit: Some(500),
            ..db::CreditQuery::default()
        },
    )?;
    let outstanding = invoice.total.minus(paid)?.minus(credited)?;
    let status = status_of(&invoice, paid, credited, today, now);
    let days_overdue = match status {
        InvoiceStatus::Overdue => overdue_by(&invoice, today, now),
        _ => None,
    };
    let linked = |id: &Option<String>| -> AppResult<Option<InvoiceRef>> {
        Ok(match id {
            Some(id) => db::invoice(sql, id)?.as_ref().map(invoice_ref),
            None => None,
        })
    };
    let (replaces_invoice, replaced_by_invoice) =
        (linked(&invoice.replaces)?, linked(&invoice.replaced_by)?);
    Ok(InvoiceView {
        invoice,
        status,
        paid,
        credited,
        outstanding,
        days_overdue,
        payments,
        credits,
        replaces_invoice,
        replaced_by_invoice,
    })
}

/// What one customer owes and what they have paid in advance — per currency,
/// because a customer is billed in one currency but may have paid in another.
#[derive(Debug, Serialize)]
pub struct Balance {
    pub customer_id: String,
    /// What is still owed on issued invoices, in the invoices' currency.
    pub outstanding: Totals,
    /// Money received and not yet against an invoice, as it was received.
    pub on_account: Totals,
    /// Credit notes standing against the account rather than one invoice.
    /// Not money: nobody can be paid out of this.
    pub credit_on_account: Totals,
    /// What has been settled beyond the total of an issued invoice — a
    /// payment larger than the invoice, or a credit note on one already paid
    /// — in the invoices' currency. It stands in the customer's favour, and
    /// it is **not** taken off `outstanding`: nothing here moves it to
    /// another invoice on its own, so the two are shown side by side.
    pub overpaid: Totals,
    pub invoices_outstanding: u32,
    pub invoices_overpaid: u32,
    pub oldest_due_at: Option<i64>,
    pub note: String,
}

pub fn balance(app: &App, customer_id: &str) -> AppResult<Balance> {
    let store = app.store();
    let shortfalls = db::shortfalls(store, Some(customer_id))?;
    let mut outstanding = Totals::new();
    for shortfall in &shortfalls {
        outstanding.add(shortfall.outstanding()?)?;
    }
    let mut on_account = Totals::new();
    for (code, minor) in db::on_account(store, Some(customer_id))? {
        on_account.add(Money::new(minor, crate::money::Currency::of(&code)?))?;
    }
    let mut credit_on_account = Totals::new();
    for (code, minor) in db::credit_on_account(store, Some(customer_id))? {
        credit_on_account.add(Money::new(minor, crate::money::Currency::of(&code)?))?;
    }
    let overpayments = db::overpayments(store, Some(customer_id))?;
    let mut overpaid = Totals::new();
    for overpayment in &overpayments {
        overpaid.add(overpayment.overpaid()?)?;
    }
    Ok(Balance {
        customer_id: customer_id.to_string(),
        outstanding,
        on_account,
        credit_on_account,
        overpaid,
        invoices_outstanding: u32::try_from(shortfalls.len()).unwrap_or(u32::MAX),
        invoices_overpaid: u32::try_from(overpayments.len()).unwrap_or(u32::MAX),
        oldest_due_at: shortfalls.iter().filter_map(|row| row.due_at).min(),
        note: "one figure per currency: an amount owed in one currency is not converted into \
               another to make a single number. Nothing is netted: what is owed, what was paid \
               or credited on account and what was overpaid are each reported as they stand."
            .to_string(),
    })
}

/// The rate a conversion was taken at, for a receipt.
pub fn conversion_note(conversion: &Conversion, amount: Money, settled: Money) -> String {
    format!(
        "{} at {} per 1 {} = {}",
        amount.said(),
        Money::new(conversion.rate, conversion.to).said(),
        conversion.from,
        settled.said()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc() -> Calendar {
        Calendar::stored(0)
    }

    fn day(text: &str) -> i64 {
        parse_day(text).expect("a date")
    }

    fn asked(first: &str, last: &str) -> Window {
        period(
            &utc(),
            &PeriodAsk {
                first_day: Some(first.to_string()),
                last_day: Some(last.to_string()),
                ..PeriodAsk::default()
            },
        )
        .expect("a period")
    }

    #[test]
    fn a_window_is_a_whole_period_when_the_calendar_says_so_and_not_by_its_length() {
        for (first, last, span) in [
            ("2025-12-01", "2025-12-31", Span::Monthly),
            ("2025-12-15", "2026-01-14", Span::Monthly),
            ("2026-02-01", "2026-02-28", Span::Monthly),
            ("2025-10-01", "2025-12-31", Span::Quarterly),
            ("2026-09-01", "2027-08-31", Span::Yearly),
            // As long as a February, and no month.
            ("2025-12-01", "2025-12-28", Span::Days),
            ("2025-12-25", "2025-12-31", Span::Days),
            ("2025-12-25", "2025-12-25", Span::Days),
        ] {
            assert_eq!(asked(first, last).span, span, "{first} to {last}");
        }
        // Two moments cannot say, so their number does: and no number of days
        // is two kinds of period.
        assert_eq!(kind_of_length(31), Some(Period::Monthly));
        assert_eq!(kind_of_length(28), Some(Period::Monthly));
        assert_eq!(kind_of_length(92), Some(Period::Quarterly));
        assert_eq!(kind_of_length(366), Some(Period::Yearly));
        for days in [1, 7, 27, 32, 60, 93, 364, 367] {
            assert_eq!(kind_of_length(days), None, "{days} days");
        }
    }

    #[test]
    fn a_period_is_named_once_and_is_neither_nothing_nor_a_thousand_years() {
        let refused = |ask: PeriodAsk| period(&utc(), &ask).expect_err("not a period").message;
        assert!(refused(PeriodAsk::default()).contains("month"));
        let twice = PeriodAsk {
            month: Some("2025-10".to_string()),
            first_day: Some("2025-10-01".to_string()),
            ..PeriodAsk::default()
        };
        assert!(refused(twice).contains("once"));
        let days = |first: &str, last: &str| PeriodAsk {
            first_day: Some(first.to_string()),
            last_day: Some(last.to_string()),
            ..PeriodAsk::default()
        };
        assert!(refused(days("2025-10-02", "2025-10-01")).contains("ends after it starts"));
        // A slip in one digit of the year.
        let slip = refused(days("2025-10-01", "3025-10-31"));
        assert!(slip.contains("ten years"), "{slip}");
        let half = PeriodAsk {
            first_day: Some("2025-10-01".to_string()),
            ..PeriodAsk::default()
        };
        assert!(refused(half).contains("first and its last day"));
        let moments = |from: i64, to: i64| PeriodAsk {
            period_start: Some(from),
            period_end: Some(to),
            ..PeriodAsk::default()
        };
        // From the first hour of a day to its last is no whole day.
        assert!(refused(moments(0, DAY_MS - 1)).contains("one whole day"));
        assert!(refused(moments(i64::MIN, i64::MAX)).contains("ten years"));
    }

    #[test]
    fn a_bill_is_rounded_to_the_nearest_note_and_never_to_nothing() {
        for (sum, rounded) in [
            (27_097, 27_000),
            (27_125, 27_250),
            (27_124, 27_000),
            (35_000, 35_000),
            (125, 250),
            // Rounding a small bill down would give it away.
            (100, 250),
            (1, 250),
        ] {
            assert_eq!(nearest(sum, 250), rounded, "{sum}");
        }
        assert_eq!(nearest(i64::MAX, i64::MAX), i64::MAX);
    }

    #[test]
    fn rounding_is_a_line_of_its_own_that_follows_the_others() {
        let iqd = Currency::of("IQD").expect("a currency");
        let line = |minor: i64| InvoiceLine {
            id: util::new_id(),
            amount: Money::new(minor, iqd),
            ..InvoiceLine::default()
        };
        let mut invoice = Invoice {
            currency: iqd,
            rounding: Some(250),
            lines: vec![line(27_097)],
            ..Invoice::default()
        };
        round_and_add_up(&mut invoice).expect("a total");
        assert_eq!(invoice.total.minor, 27_000);
        assert_eq!(invoice.lines.len(), 2);
        assert_eq!(invoice.lines[1].kind, LineKind::Rounding);
        assert_eq!(invoice.lines[1].amount.minor, -97);
        assert_eq!(
            invoice.lines[1].description,
            "Rounded to the nearest 250 IQD"
        );
        // Another line changes what is needed, and there is still one of it.
        invoice.lines.push(line(10_000));
        round_and_add_up(&mut invoice).expect("a total");
        assert_eq!(invoice.total.minor, 37_000);
        assert_eq!(
            invoice
                .lines
                .iter()
                .filter(|line| line.kind == LineKind::Rounding)
                .count(),
            1
        );
        // A sum that is already whole needs none, and one below nothing is
        // refused when it is issued rather than rounded.
        for minor in [-37_097, -40_000] {
            let mut lines = invoice.lines.clone();
            lines.push(line(minor));
            let mut draft = Invoice {
                lines,
                ..invoice.clone()
            };
            round_and_add_up(&mut draft).expect("a total");
            assert!(
                draft
                    .lines
                    .iter()
                    .all(|line| line.kind != LineKind::Rounding),
                "{minor}: {:?}",
                draft.lines
            );
        }
        // Off is off.
        invoice.rounding = None;
        round_and_add_up(&mut invoice).expect("a total");
        assert_eq!(invoice.total.minor, 37_097);
    }

    #[test]
    fn the_word_for_a_settled_invoice_turns_on_whether_the_money_alone_covers_it() {
        let usd = crate::money::Currency::of("USD").expect("a currency");
        let invoice = Invoice {
            state: InvoiceState::Issued,
            total: Money::new(10_000, usd),
            due_at: Some(1_000),
            ..Invoice::default()
        };
        let status = |paid: i64, credited: i64, now: i64| {
            status_of(
                &invoice,
                Money::new(paid, usd),
                Money::new(credited, usd),
                &utc(),
                now,
            )
        };
        // Their money arrived for all of it; a credit on top changes nothing.
        assert_eq!(status(10_000, 0, 0), InvoiceStatus::Paid);
        assert_eq!(status(10_000, 2_000, 0), InvoiceStatus::Paid);
        assert_eq!(status(12_000, 0, 0), InvoiceStatus::Paid);
        // It took a write-off to clear it.
        assert_eq!(status(0, 10_000, 0), InvoiceStatus::Credited);
        assert_eq!(status(6_000, 4_000, 0), InvoiceStatus::Credited);
        assert_eq!(status(9_999, 2_000, 2 * DAY_MS), InvoiceStatus::Credited);
        // Still short: a credit is not a payment, and does not stop the clock.
        assert_eq!(status(0, 4_000, 0), InvoiceStatus::Issued);
        assert_eq!(status(1_000, 4_000, 0), InvoiceStatus::PartPaid);
        // Later on the day it fell due it is still not late; the next day it is.
        assert_eq!(status(1_000, 4_000, DAY_MS - 1), InvoiceStatus::PartPaid);
        assert_eq!(status(1_000, 4_000, DAY_MS), InvoiceStatus::Overdue);
        assert_eq!(status(0, 0, DAY_MS), InvoiceStatus::Overdue);
    }

    #[test]
    fn an_invoice_for_nothing_is_not_paid_by_nobody_paying_it() {
        let usd = crate::money::Currency::of("USD").expect("a currency");
        let word = |total: i64, paid: i64, credited: i64| {
            let invoice = Invoice {
                state: InvoiceState::Issued,
                total: Money::new(total, usd),
                due_at: Some(0),
                ..Invoice::default()
            };
            // A year after it fell due: it would be overdue if anything were owed.
            status_of(
                &invoice,
                Money::new(paid, usd),
                Money::new(credited, usd),
                &utc(),
                365 * DAY_MS,
            )
        };
        assert_eq!(word(0, 0, 0), InvoiceStatus::Issued);
        // Money that did arrive is still money that arrived.
        assert_eq!(word(0, 500, 0), InvoiceStatus::Paid);
        // An invoice from before a negative total was refused at issue.
        assert_eq!(word(-500, 0, 0), InvoiceStatus::Issued);
        // Figures from before amounts were bounded do not wrap round.
        assert_eq!(word(i64::MAX, i64::MAX, i64::MAX), InvoiceStatus::Paid);
        assert_eq!(word(i64::MAX, 0, i64::MAX), InvoiceStatus::Credited);
        assert_eq!(word(i64::MAX, 1, 1), InvoiceStatus::Overdue);
    }

    #[test]
    fn an_issued_invoice_is_refused_every_kind_of_edit() {
        let issued = Invoice {
            state: InvoiceState::Issued,
            number: Some("2026-0001".to_string()),
            ..Invoice::default()
        };
        let err = require_draft(&issued, "add a line to").unwrap_err();
        assert_eq!(err.code, "conflict");
        assert!(
            err.message.contains("never recalculated"),
            "{}",
            err.message
        );
        assert!(require_draft(&Invoice::default(), "issue").is_ok());
    }

    /// Terms from one day to another, counted from the first of the window.
    fn plan(
        id: &str,
        amends: Option<&str>,
        price: i64,
        from: i64,
        to: Option<i64>,
    ) -> Subscription {
        let usd = Currency::of("USD").expect("a currency");
        Subscription {
            id: id.to_string(),
            amends: amends.map(str::to_string),
            price: Money::new(price, usd),
            unit_price: Money::new(price, usd),
            started_at: from * DAY_MS,
            ended_at: to.map(|day| day * DAY_MS),
            ..Subscription::default()
        }
    }

    /// What each of these terms is charged in a window of so many days, in
    /// the order they were given.
    fn amounts(terms: &[Subscription], days: i64) -> Vec<i64> {
        let window = Window {
            days: Days::new(0, days),
            span: Span::Monthly,
        };
        let usd = Currency::of("USD").expect("a currency");
        let parts: Vec<Part<'_>> = plans::plans(terms, &[], &utc())
            .iter()
            .flat_map(|plan| share_of(plan, window, usd, &utc()).parts)
            .collect();
        let charged = charges(&parts).expect("the charges");
        terms
            .iter()
            .map(|wanted| {
                parts
                    .iter()
                    .zip(&charged)
                    .find(|(part, _)| part.terms.id == wanted.id)
                    .map_or(0, |(_, (amount, _))| amount.minor)
            })
            .collect()
    }

    #[test]
    fn the_parts_of_one_plan_come_to_what_the_plan_costs_however_often_it_was_amended() {
        // 25.01, amended half way: 12.505 twice is not 12.51 twice.
        let twice = [
            plan("a", None, 2_501, -1, Some(15)),
            plan("b", Some("a"), 2_501, 15, None),
        ];
        assert_eq!(amounts(&twice, 30), [1_251, 1_250]);
        // Whatever order the subscriptions come in.
        let reversed = [twice[1].clone(), twice[0].clone()];
        assert_eq!(amounts(&reversed, 30), [1_250, 1_251]);

        // Amended every day of a thirty-day month, at 1.00: thirty parts of
        // 3.33 cents each. Each alone rounds to 3 and they would come to 90.
        let daily: Vec<Subscription> = (0..30)
            .map(|day| {
                let id = format!("d{day}");
                let previous = format!("d{}", day - 1);
                plan(
                    &id,
                    (day > 0).then_some(previous.as_str()),
                    100,
                    day,
                    (day < 29).then_some(day + 1),
                )
            })
            .collect();
        let parts = amounts(&daily, 30);
        assert_eq!(parts.iter().sum::<i64>(), 100);
        assert!(
            parts.iter().all(|amount| (3..=4).contains(amount)),
            "no part is more than one cent from its own share: {parts:?}"
        );

        // A plan that began part of the way through and was then amended
        // comes to what the part it ran for would have cost: 20 days of 30
        // at 25.01 is 16.67, not 8.34 twice.
        let late = [
            plan("a", None, 2_501, 10, Some(20)),
            plan("b", Some("a"), 2_501, 20, None),
        ];
        assert_eq!(amounts(&late, 30), [834, 833]);
    }

    #[test]
    fn a_plan_repriced_and_then_amended_is_rounded_together_from_the_new_price_on() {
        // 25.01 for ten days, then 30.03 — and at 30.03 the megabits are
        // amended twice more. The first part is its own agreement. The other
        // three are one plan at one price for twenty days: 5.005 + 5.005 +
        // 10.01, which is 20.02 and not the 20.03 that 5.01 twice makes it.
        let repriced_then_amended = [
            plan("a", None, 2_501, -1, Some(10)),
            plan("b", Some("a"), 3_003, 10, Some(15)),
            plan("c", Some("b"), 3_003, 15, Some(20)),
            plan("d", Some("c"), 3_003, 20, None),
        ];
        assert_eq!(amounts(&repriced_then_amended, 30), [834, 501, 500, 1_001]);
        // The same after a gap: the plan was off for two days, and what ran
        // after it at one price is still one run of it.
        let off_and_on = [
            plan("a", None, 3_003, -1, Some(8)),
            plan("b", Some("a"), 3_003, 10, Some(15)),
            plan("c", Some("b"), 3_003, 15, Some(20)),
        ];
        // 8 days is 8.008 on its own; then 5.005 and 5.005 come to 10.01.
        assert_eq!(amounts(&off_and_on, 30), [801, 501, 500]);
    }

    #[test]
    fn parts_that_are_not_one_plan_at_one_price_are_each_rounded_alone() {
        // A price change is two agreements.
        let repriced = [
            plan("a", None, 2_501, -1, Some(15)),
            plan("b", Some("a"), 3_001, 15, None),
        ];
        assert_eq!(amounts(&repriced, 30), [1_251, 1_501]);
        // Two plans that merely follow one another are two plans.
        let unrelated = [
            plan("a", None, 2_501, -1, Some(15)),
            plan("b", None, 2_501, 15, None),
        ];
        assert_eq!(amounts(&unrelated, 30), [1_251, 1_251]);
        // A gap between the old terms and the new is time nobody was on the
        // plan, so the parts are not one run of it: 13 days is 10.8377 on its
        // own, where rounded with the first part it would be 10.83.
        let gapped = [
            plan("a", None, 2_501, -1, Some(15)),
            plan("b", Some("a"), 2_501, 17, None),
        ];
        assert_eq!(amounts(&gapped, 30), [1_251, 1_084]);
        // Amendments that point at each other in a circle have no first
        // terms to belong to. Looking for one ends, and each is charged alone.
        let circular = [
            plan("a", Some("b"), 2_501, -1, Some(15)),
            plan("b", Some("a"), 2_501, 15, None),
        ];
        assert_eq!(amounts(&circular, 30), [1_251, 1_251]);
    }

    #[test]
    fn a_quarter_of_its_own_is_charged_whole_and_a_month_of_it_is_not_worked_out() {
        let mut quarterly = plan("q", None, 9_000, day("2025-10-10"), None);
        quarterly.period = Period::Quarterly;
        quarterly.created_at = quarterly.started_at;
        let terms = [quarterly];
        let usd = Currency::of("USD").expect("a currency");
        let share = |first: &str, last: &str| {
            let found = plans::plans(&terms, &[], &utc());
            let share = share_of(&found[0], asked(first, last), usd, &utc());
            (
                charges(&share.parts)
                    .expect("the charges")
                    .iter()
                    .map(|(amount, _)| amount.minor)
                    .collect::<Vec<_>>(),
                share
                    .skipped
                    .first()
                    .map(|skip| (skip.code, skip.own_period.clone())),
            )
        };
        // Its own quarter, asked for by its dates.
        assert_eq!(share("2025-10-10", "2026-01-09"), (vec![9_000], None));
        // A calendar quarter is one of its kind too, and it was in force for
        // eighty-three of the ninety-two days.
        assert_eq!(share("2025-10-01", "2025-12-31").0, [8_120]);
        // A month of it charges nothing and names the quarter that would.
        let (nothing, skipped) = share("2025-11-01", "2025-11-30");
        assert!(nothing.is_empty());
        let (code, own) = skipped.expect("it says why");
        assert_eq!(code, SkipCode::OwnPeriod);
        let own = own.expect("the quarter that would charge it");
        assert_eq!(
            (own.first_day.as_str(), own.last_day.as_str()),
            ("2025-10-10", "2026-01-09")
        );
        // Half a year that holds two of its quarters charges both.
        assert_eq!(
            share("2025-10-01", "2026-04-09"),
            (vec![9_000, 9_000], None)
        );
    }

    /// Entered in January, by the quarter from 9 July and by the month from
    /// November. February is billed. A bill for October charges the quarter
    /// that was cut short on the 31st, and the eight days before it belong to
    /// a quarter that only paper knows of.
    #[test]
    fn a_bill_that_reaches_back_before_the_plan_was_entered_names_the_days_it_leaves() {
        let entered = day("2026-01-01") * DAY_MS;
        let mut quarterly = plan("q", None, 9_200, day("2025-07-09"), Some(day("2025-11-01")));
        quarterly.period = Period::Quarterly;
        quarterly.created_at = entered;
        let mut monthly = plan("m", Some("q"), 3_100, day("2025-11-01"), None);
        monthly.created_at = entered;
        let terms = [quarterly, monthly];
        let usd = Currency::of("USD").expect("a currency");
        let february = Invoice {
            id: "february".to_string(),
            lines: vec![InvoiceLine {
                subscription_id: Some("m".to_string()),
                period_start: Some(day("2026-02-01") * DAY_MS),
                period_end: Some(day("2026-03-01") * DAY_MS),
                ..InvoiceLine::default()
            }],
            ..Invoice::default()
        };
        let bills = [february];
        let found = plans::plans(&terms, &bills, &utc());
        let share = share_of(&found[0], asked("2025-10-01", "2025-10-31"), usd, &utc());
        let charged: Vec<String> = share.parts.iter().map(|part| part.days.text()).collect();
        assert_eq!(charged, ["2025-10-09 to 2025-10-31"]);
        let own = share.skipped[0].own_period.clone().expect("the quarter");
        assert_eq!(
            (own.first_day.as_str(), own.last_day.as_str()),
            ("2025-07-09", "2025-10-08")
        );
        // And what is named can be drafted by its dates.
        let named = asked(&own.first_day, &own.last_day);
        let share = share_of(&found[0], named, usd, &utc());
        assert_eq!(share.parts[0].days, named.days);
        assert!(share.skipped.is_empty());
    }

    #[test]
    fn a_yearly_plan_that_ended_is_charged_by_the_days_of_its_own_year() {
        // 120,000 a year, ended after 181 of 365 days.
        let mut yearly = plan(
            "y",
            None,
            120_000,
            day("2025-09-01"),
            Some(day("2026-03-01")),
        );
        yearly.period = Period::Yearly;
        yearly.created_at = yearly.started_at;
        let terms = [yearly];
        let found = plans::plans(&terms, &[], &utc());
        let usd = Currency::of("USD").expect("a currency");
        let share = share_of(&found[0], asked("2025-09-01", "2026-02-28"), usd, &utc());
        assert!(share.skipped.is_empty());
        let charged = charges(&share.parts).expect("the charges");
        assert_eq!(charged.len(), 1);
        assert_eq!(charged[0].0.minor, 59_507);
        let proration = charged[0].1.as_ref().expect("a part of a year");
        assert_eq!((proration.covered_days, proration.period_days), (181, 365));
        assert!(proration.whole_days && !proration.exact);
        assert_eq!(
            proration.basis,
            "181 of the period's 365 days, at the agreed 1200.00 USD a year"
        );
    }
}
