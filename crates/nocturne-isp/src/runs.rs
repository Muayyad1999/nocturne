//! Doing to many what [`crate::billing`] does to one: billing everybody for a
//! period, and issuing the drafts that came of it.
//!
//! Three rules hold for both.
//!
//! * **Nobody is passed over in silence.** Whoever had a plan in the period
//!   is in the answer: billed, or left out by name with the reason. A total
//!   that is lower than last month's has to be explained by the list it
//!   stands under, and an account somebody closed on the 20th is otherwise
//!   simply missing from both.
//! * **A preview is made by the code that would write**, and writes nothing.
//!   Both ask for one unless they are told otherwise.
//! * **Each is a transaction of its own**, and the trail holds two entries
//!   with the same `run`: what was set out to be done, and what was. Cut off
//!   part way — the process killed, the power gone — a run leaves numbered
//!   invoices behind it, and they must not be invoices nobody recorded.

use nocturne_app::{App, AppError, AppResult, util};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::api::invoices_changed;
use crate::billing::{self, Order, PeriodAsk, Skipped, Window, counted};
use crate::calendar::{Calendar, WIDEST_SHIFT_MS, day_text};
use crate::clock;
use crate::db;
use crate::model::{Customer, CustomerState, Invoice, InvoiceState, LineKind, Settings, Span};
use crate::money::{Money, Totals};
use crate::plans::{self, Stretch};

fn yes() -> bool {
    true
}

fn count(of: usize) -> u32 {
    u32::try_from(of).unwrap_or(u32::MAX)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunParams {
    /// A month of the business's calendar, `2025-10`…
    #[serde(default)]
    pub month: Option<String>,
    /// …or its first and its last day, `2025-10-01`…
    #[serde(default)]
    pub first_day: Option<String>,
    #[serde(default)]
    pub last_day: Option<String>,
    /// …or two instants, in milliseconds since the epoch.
    #[serde(default)]
    pub period_start: Option<i64>,
    #[serde(default)]
    pub period_end: Option<i64>,
    /// Only these customers, whatever the state of their account; everybody
    /// who had a plan in the period by default, and every active account.
    #[serde(default)]
    pub customer_ids: Vec<String>,
    /// The suspended accounts somebody ticked. The others are left out by
    /// name.
    #[serde(default)]
    pub suspended_ids: Vec<String>,
    /// Nothing is written unless this is explicitly `false`.
    #[serde(default = "yes")]
    pub dry_run: bool,
    /// Issue each draft as it is made, instead of leaving it to be checked.
    #[serde(default)]
    pub issue: bool,
    /// Somebody looked at the date those invoices will carry, and it is right
    /// ([`crate::clock`]).
    #[serde(default)]
    pub date_confirmed: bool,
}

impl RunParams {
    fn asked(&self) -> PeriodAsk {
        PeriodAsk {
            month: self.month.clone(),
            first_day: self.first_day.clone(),
            last_day: self.last_day.clone(),
            period_start: self.period_start,
            period_end: self.period_end,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct RunResult {
    period_start: i64,
    period_end: i64,
    first_day: String,
    last_day: String,
    /// The calendar the period was read in.
    utc_offset_minutes: i32,
    dry_run: bool,
    /// How many customers the run looked at: every active account, and
    /// whoever else had a plan in the period. Every one of them is in
    /// `invoices` or in `skipped`: the two always add up to this.
    considered: u32,
    /// Customers the run would have looked at and did not, because Nocturne
    /// began shutting down; nothing was written for them. Zero otherwise.
    not_reached: u32,
    drafted: u32,
    issued: u32,
    /// What each customer's invoice would say, or does.
    invoices: Vec<RunRow>,
    /// Customers deliberately not billed, each with a reason.
    skipped: Vec<RunSkip>,
    /// What this run comes to, per currency. Never one number.
    totals: Totals,
    /// Anything about the run as a whole that did not go as asked.
    warnings: Vec<String>,
    note: String,
}

#[derive(Debug, Serialize)]
pub struct RunRow {
    customer_id: String,
    customer_name: String,
    /// Not always active: somebody who left in the period is billed to their
    /// last day.
    state: CustomerState,
    /// `None` in a dry run.
    invoice_id: Option<String>,
    /// `None` in a dry run and until it is issued.
    number: Option<String>,
    total: Money,
    lines: u32,
    /// What each plan is charged, and for which days.
    charges: Vec<RunCharge>,
    /// What waited for this bill and is charged once.
    once: Vec<RunOnce>,
    skipped_subscriptions: Vec<Skipped>,
    /// Days before this period that are on no bill either.
    earlier: Option<Stretch>,
    /// What the draft says about itself.
    warnings: Vec<String>,
    /// Why a draft the run was asked to issue is still a draft, when it is.
    not_issued: Option<String>,
}

/// One plan's days on an invoice, and what they come to.
#[derive(Debug, Serialize)]
struct RunCharge {
    tariff_name: String,
    #[serde(flatten)]
    stretch: Stretch,
    /// How many days the price is for, when it was charged by the days.
    period_days: Option<i64>,
    amount: Money,
}

/// A single charge that was agreed to go on the next bill.
#[derive(Debug, Serialize)]
struct RunOnce {
    description: String,
    amount: Money,
}

fn once_of(invoice: &Invoice) -> Vec<RunOnce> {
    invoice
        .lines
        .iter()
        .filter(|line| line.charge_id.is_some())
        .map(|line| RunOnce {
            description: line.description.clone(),
            amount: line.amount,
        })
        .collect()
}

fn charges_of(invoice: &Invoice) -> Vec<RunCharge> {
    let calendar = Calendar::stored(invoice.utc_offset_minutes);
    invoice
        .lines
        .iter()
        .filter(|line| line.kind == LineKind::Subscription)
        .filter_map(|line| {
            Some(RunCharge {
                tariff_name: line.tariff_name.clone().unwrap_or_default(),
                stretch: calendar
                    .touched(line.period_start?, line.period_end?)
                    .into(),
                period_days: line.prorated.as_ref().map(|part| part.period_days),
                amount: line.amount,
            })
        })
        .collect()
}

#[derive(Debug, Serialize)]
pub struct RunSkip {
    customer_id: String,
    customer_name: String,
    state: CustomerState,
    /// Why, in a word a caller can act on: `suspended`, `open_plan`,
    /// `billed`, `own_period`, `currency`, `nothing` — or `refused` for
    /// anything else, which the reason says.
    code: String,
    reason: String,
    /// When the account came into the state it is left out for.
    since: Option<i64>,
    /// What a suspended customer's invoice would be, were they ticked.
    would_be: Option<Money>,
    /// The bill the period is on already.
    invoice_id: Option<String>,
    number: Option<String>,
    /// The subscriptions that were in force and could not be charged, each
    /// with its own reason.
    skipped_subscriptions: Vec<serde_json::Value>,
    /// When the period is on a bill: the days of their plans in it that are
    /// on none, because a plan was sold after that bill was made.
    unbilled: Vec<serde_json::Value>,
}

impl RunSkip {
    fn new(customer: &Customer, code: &str, reason: String) -> RunSkip {
        RunSkip {
            customer_id: customer.id.clone(),
            customer_name: customer.name.clone(),
            state: customer.state,
            code: code.to_string(),
            reason,
            since: None,
            would_be: None,
            invoice_id: None,
            number: None,
            skipped_subscriptions: Vec::new(),
            unbilled: Vec::new(),
        }
    }

    /// Whatever refused to make this customer's invoice, as it said so.
    fn refused(customer: &Customer, err: AppError) -> RunSkip {
        let details = err.details.unwrap_or_default();
        let text = |key: &str| {
            details
                .get(key)
                .and_then(serde_json::Value::as_str)
                .map(str::to_string)
        };
        let rows = |key: &str| {
            details
                .get(key)
                .and_then(serde_json::Value::as_array)
                .cloned()
                .unwrap_or_default()
        };
        RunSkip {
            invoice_id: text("invoice_id"),
            number: text("number"),
            skipped_subscriptions: rows("skipped"),
            unbilled: rows("unbilled"),
            ..RunSkip::new(
                customer,
                text("reason").as_deref().unwrap_or("refused"),
                err.message,
            )
        }
    }
}

/// Whom a run looks at.
struct Considered {
    customer: Customer,
    /// The plan of a cancelled account that nobody gave a last day.
    open_plan: Option<String>,
}

/// How many names a sentence holds before it counts the rest.
const NAMED: usize = 10;

/// Whose single charges no bill of this run takes, in a sentence, or nothing.
///
/// A charge waits for a bill, and somebody who pays by the year, whose plan has
/// ended or who is cut off may not get one for months. Their own page shows
/// that it waits, and nobody opens the page of a customer there is nothing to
/// do for: so the person who bills the month is told.
fn charges_left_waiting(
    app: &App,
    by_name: bool,
    considered: &[Considered],
    billed: &[RunRow],
) -> AppResult<Option<String>> {
    let mut names: Vec<String> = Vec::new();
    for customer in db::customers_with_charges(app.store())? {
        let asked_about = !by_name || considered.iter().any(|one| one.customer.id == customer.id);
        if asked_about
            && billed.iter().all(|row| row.customer_id != customer.id)
            && !customer
                .to_charge(&db::bills_of(app.store(), &customer.id)?)
                .is_empty()
        {
            names.push(customer.name);
        }
    }
    if names.is_empty() {
        return Ok(None);
    }
    let more = names.len().saturating_sub(NAMED);
    let whose = names[..names.len() - more].join(", ");
    Ok(Some(format!(
        "{} with a single charge that waits for a next bill, and this run makes none for them: \
         {whose}{}. Draft an invoice from their page, for what waits for their next bill",
        counted(names.len(), "customer"),
        if more > 0 {
            format!(" and {more} more")
        } else {
            String::new()
        }
    )))
}

/// Everybody a run may not pass over: every active account, and whoever else
/// had a plan on a day of the period.
fn everybody(app: &App, calendar: &Calendar, window: Window) -> AppResult<Vec<Considered>> {
    // The database compares moments, and a plan may have been agreed under
    // another offset than today's, so it is asked for as much more as two
    // calendars can disagree by. Which days a plan really had is decided
    // below, by the function the bill itself is made with.
    let from = calendar.first_moment_of(window.days.first);
    let to = calendar.first_moment_of(window.days.end);
    let mut everybody = Vec::new();
    for customer in db::customers_to_bill(
        app.store(),
        from.saturating_sub(WIDEST_SHIFT_MS),
        to.saturating_add(WIDEST_SHIFT_MS),
    )? {
        if customer.state == CustomerState::Active {
            everybody.push(Considered {
                customer,
                open_plan: None,
            });
            continue;
        }
        let (subscriptions, bills) = plans::books(app.store(), &customer.id)?;
        let found = plans::plans(&subscriptions, &bills, calendar);
        let had: Vec<_> = found
            .iter()
            .filter(|plan| {
                plan.terms
                    .iter()
                    .any(|(_, days)| !days.meet(window.days).is_empty())
            })
            .collect();
        if had.is_empty() {
            continue;
        }
        let open_plan = had
            .iter()
            .find(|plan| customer.state == CustomerState::Cancelled && plan.end().is_none())
            .map(|plan| plan.last().tariff_name.clone());
        everybody.push(Considered {
            customer,
            open_plan,
        });
    }
    Ok(everybody)
}

fn state_since(calendar: &Calendar, customer: &Customer) -> String {
    match customer.state_since {
        Some(at) => format!(
            "{} since {}",
            customer.state.as_str(),
            calendar.date_text(at)
        ),
        None => customer.state.as_str().to_string(),
    }
}

/// Bill everybody for a period, or say what that would come to.
pub fn run(app: &App, settings: &Settings, params: &RunParams) -> AppResult<RunResult> {
    let calendar = Calendar::of(settings)?;
    let window = billing::period(&calendar, &params.asked())?;
    let order = Order::of(window);
    let store = app.store();
    let by_name = !params.customer_ids.is_empty();
    // Everybody, not a page of them: a customer this list leaves out is not
    // billed, not skipped and not mentioned, this month and every month
    // after it.
    let customers: Vec<Considered> = if by_name {
        let mut named: Vec<Considered> = Vec::new();
        for id in &params.customer_ids {
            // Named twice is still one customer and one invoice.
            if named.iter().all(|known| known.customer.id != id.trim()) {
                named.push(Considered {
                    customer: db::require_customer(store, id.trim())?,
                    open_plan: None,
                });
            }
        }
        named
    } else {
        everybody(app, &calendar, window)?
    };
    let mut warnings: Vec<String> = Vec::new();
    for id in &params.suspended_ids {
        // An id nobody has is a mistake in the request, and is said before
        // anything is written. One of somebody who has nothing to do with
        // the period is a tick that outlived the preview it was made on.
        let ticked = db::require_customer(store, id.trim())?;
        if customers.iter().all(|known| known.customer.id != ticked.id) {
            warnings.push(format!(
                "{} was ticked to be billed and had no plan in this period",
                ticked.name
            ));
        }
    }
    let first_day = day_text(window.days.first);
    let last_day = day_text(window.days.last());
    let period_start = calendar.first_moment_of(window.days.first);
    let period_end = calendar.first_moment_of(window.days.end);
    let mut rows: Vec<RunRow> = Vec::new();
    let mut skipped: Vec<RunSkip> = Vec::new();
    let mut totals = Totals::new();
    let mut totals_complete = true;
    let mut drafted: Vec<Invoice> = Vec::new();
    let mut issued: Vec<Invoice> = Vec::new();
    let run = util::new_id();
    if !params.dry_run && params.issue {
        // Asked once and before the first is written, or every customer would
        // be left a draft with the same question on it.
        db::atomically(store, |conn| {
            clock::believed(conn, &calendar, None, util::now_ms(), params.date_confirmed)
        })?;
    }
    if !params.dry_run {
        app.audit(
            "isp.invoice.run.start",
            None,
            format!(
                "Started billing {} for {first_day} to {last_day}, {}",
                counted(customers.len(), "customer"),
                if params.issue {
                    "issuing each invoice as it is drafted"
                } else {
                    "leaving each invoice a draft"
                }
            ),
            json!({
                "run": run,
                "period_start": period_start,
                "period_end": period_end,
                "utc_offset_minutes": calendar.offset_minutes(),
                "considered": customers.len(),
                "issue": params.issue,
                "named": params.customer_ids,
                "suspended_ticked": params.suspended_ids,
                "date_confirmed": params.date_confirmed,
            }),
        );
    }
    // From the first draft written to the closing entry, nothing below may
    // return early: a run that stopped half way would have billed some
    // customers and told nobody which. Whatever goes wrong for one customer
    // is recorded against that customer and the run goes on.
    //
    // The one way it stops is between two customers when Nocturne is
    // shutting down, which is the only place it can stop and still say
    // exactly whom it reached. The loop never awaits — a request that is
    // dropped part way cannot end it — so the token is checked rather than
    // waited on.
    let shutdown = app.shutdown_token();
    let mut reached = 0_usize;
    for Considered {
        customer,
        open_plan,
    } in &customers
    {
        if shutdown.is_cancelled() {
            break;
        }
        reached += 1;
        if let Some(tariff) = open_plan {
            skipped.push(RunSkip {
                since: customer.state_since,
                ..RunSkip::new(
                    customer,
                    "open_plan",
                    format!(
                        "{}, and {tariff} has no last day, so nobody can say how far to bill it: \
                         end the plan with the day they left",
                        state_since(&calendar, customer)
                    ),
                )
            });
            continue;
        }
        let left_out = customer.state == CustomerState::Suspended
            && !by_name
            && !params
                .suspended_ids
                .iter()
                .any(|ticked| ticked.trim() == customer.id);
        // A preview only reads. A real run asks "is this period already
        // billed?" and writes the draft as one transaction, so two runs
        // started at the same moment cannot both bill a customer: the second
        // finds the first one's draft and lists them as skipped.
        let built = if params.dry_run || left_out {
            billing::build(app, settings, customer, &order)
        } else {
            billing::draft(app, settings, customer, &order)
        };
        let built = match built {
            Ok(built) => built,
            Err(err) => {
                skipped.push(RunSkip {
                    since: left_out.then_some(customer.state_since).flatten(),
                    ..RunSkip::refused(customer, err)
                });
                continue;
            }
        };
        if left_out {
            // Somebody has to decide whether the time a customer was cut off
            // is charged, and it is decided customer by customer.
            skipped.push(RunSkip {
                since: customer.state_since,
                would_be: Some(built.invoice.total),
                ..RunSkip::new(
                    customer,
                    "suspended",
                    format!(
                        "{}, and not ticked to be billed",
                        state_since(&calendar, customer)
                    ),
                )
            });
            continue;
        }
        if totals_complete && let Err(err) = totals.add(built.invoice.total) {
            totals_complete = false;
            warnings.push(format!(
                "the totals of this run are incomplete — they stop before {}: {}. Every invoice \
                 listed is right; add them up from the list.",
                customer.name, err.message
            ));
        }
        let mut invoice = built.invoice;
        let mut not_issued = None;
        if !params.dry_run && params.issue {
            match billing::issue(app, settings, &invoice.id, None, None, true) {
                Ok(frozen) => invoice = frozen,
                Err(err) => not_issued = Some(err.message),
            }
        }
        rows.push(RunRow {
            customer_id: customer.id.clone(),
            customer_name: customer.name.clone(),
            state: customer.state,
            invoice_id: (!params.dry_run).then(|| invoice.id.clone()),
            number: invoice.number.clone(),
            total: invoice.total,
            lines: count(invoice.lines.len()),
            charges: charges_of(&invoice),
            once: once_of(&invoice),
            skipped_subscriptions: built.skipped,
            earlier: built.earlier,
            warnings: built.warnings,
            not_issued,
        });
        if !params.dry_run {
            if invoice.number.is_some() {
                issued.push(invoice);
            } else {
                drafted.push(invoice);
            }
        }
    }
    warnings.extend(charges_left_waiting(app, by_name, &customers, &rows)?);
    let left_as_drafts = rows.iter().filter(|row| row.not_issued.is_some()).count();
    if left_as_drafts > 0 {
        warnings.push(format!(
            "{} drafted and could not be issued. Each says why, and is still a draft.",
            if left_as_drafts == 1 {
                "1 invoice was".to_string()
            } else {
                format!("{left_as_drafts} invoices were")
            }
        ));
    }
    let not_reached = customers.len() - reached;
    if not_reached > 0 {
        warnings.push(format!(
            "Nocturne began shutting down, so the run stopped after {reached} of {}: the other \
             {not_reached} were not considered and nothing was written for them. Run it again to \
             bill them; whoever this run billed is listed then as billed already.",
            counted(customers.len(), "customer")
        ));
    }
    if !params.dry_run {
        app.audit(
            "isp.invoice.run",
            None,
            if not_reached > 0 {
                format!(
                    "Billing for {first_day} to {last_day} stopped after {reached} of {}, because \
                     Nocturne was shutting down: {} billed, {} issued, {} skipped, {not_reached} \
                     not reached; {}",
                    counted(customers.len(), "customer"),
                    rows.len(),
                    issued.len(),
                    skipped.len(),
                    totals.said()
                )
            } else {
                format!(
                    "Billed {} of {} for {first_day} to {last_day}: {} issued, {} skipped; {}",
                    rows.len(),
                    counted(customers.len(), "customer"),
                    issued.len(),
                    skipped.len(),
                    totals.said()
                )
            },
            json!({
                "run": run,
                "period_start": period_start,
                "period_end": period_end,
                "utc_offset_minutes": calendar.offset_minutes(),
                "considered": reached,
                "not_reached": not_reached,
                "drafted": rows.len(),
                "issued": issued.len(),
                "totals": totals,
                "skipped": skipped,
                "warnings": warnings,
            }),
        );
        if !drafted.is_empty() {
            invoices_changed(app, "drafted", &drafted.iter().collect::<Vec<_>>());
        }
        if !issued.is_empty() {
            invoices_changed(app, "issued", &issued.iter().collect::<Vec<_>>());
        }
    }
    Ok(RunResult {
        period_start,
        period_end,
        first_day,
        last_day,
        utc_offset_minutes: calendar.offset_minutes(),
        dry_run: params.dry_run,
        considered: count(reached),
        not_reached: count(not_reached),
        drafted: count(rows.len()),
        issued: count(issued.len()),
        invoices: rows,
        skipped,
        totals,
        warnings,
        note: if params.dry_run {
            "nothing was written: this is what would be billed, and everybody who had a plan in \
             the period and is left out, with the reason"
                .to_string()
        } else {
            "one figure per currency; customers billed in different currencies are not added \
             together"
                .to_string()
        },
    })
}

// ----------------------------------------------------------- issuing drafts

/// Several drafts, issued in one go.
#[derive(Debug, Default)]
pub struct IssueOrder {
    pub ids: Vec<String>,
    pub dry_run: bool,
    pub due_at: Option<i64>,
    pub issued_at: Option<i64>,
    pub date_confirmed: bool,
}

#[derive(Debug, Serialize)]
pub struct IssueResult {
    dry_run: bool,
    /// How many were looked at. Every one is in `invoices` or in
    /// `not_issued`.
    considered: u32,
    /// Drafts that were not looked at, because Nocturne began shutting down.
    /// They are drafts still.
    not_reached: u32,
    issued: u32,
    /// The invoices that were issued, or in a preview would be.
    invoices: Vec<IssueRow>,
    /// The ones that were not, or would not be, each with its reason.
    not_issued: Vec<IssueRefusal>,
    /// What the issued ones come to, per currency.
    totals: Totals,
    warnings: Vec<String>,
    note: String,
}

#[derive(Debug, Serialize)]
struct IssueRow {
    invoice_id: String,
    /// `None` in a preview: a number is given when the invoice is issued.
    number: Option<String>,
    customer_id: String,
    customer_name: String,
    period_start: i64,
    period_end: i64,
    /// What stretch that is; a single charge is for none.
    span: Option<Span>,
    utc_offset_minutes: i32,
    total: Money,
    issued_at: Option<i64>,
    due_at: Option<i64>,
}

#[derive(Debug, Serialize)]
struct IssueRefusal {
    invoice_id: String,
    number: Option<String>,
    customer_id: String,
    customer_name: String,
    total: Money,
    reason: String,
}

/// Issue several drafts, or say what that would come to.
///
/// The same checks as issuing one, made for each on its own: what stops one
/// draft — no lines, a total below nothing, somebody having issued it since
/// the list was read — is said beside it, and the others go out.
pub fn issue_drafts(app: &App, settings: &Settings, order: &IssueOrder) -> AppResult<IssueResult> {
    let store = app.store();
    // Every one is read before any is written: an id that is no invoice is a
    // mistake in the request, and half a list is not issued on the way to
    // finding it.
    let mut asked: Vec<Invoice> = Vec::new();
    for id in &order.ids {
        if asked.iter().all(|known| known.id != id.trim()) {
            asked.push(db::require_invoice(store, id.trim())?);
        }
    }
    let run = util::new_id();
    if !order.dry_run {
        let calendar = Calendar::of(settings)?;
        db::atomically(store, |conn| {
            clock::believed(
                conn,
                &calendar,
                order.issued_at,
                util::now_ms(),
                order.date_confirmed,
            )
        })?;
    }
    if !order.dry_run {
        app.audit(
            "isp.invoice.issue.start",
            None,
            format!("Started issuing {}", counted(asked.len(), "draft")),
            json!({
                "run": run,
                "invoices": asked.iter().map(|invoice| &invoice.id).collect::<Vec<_>>(),
                "date_confirmed": order.date_confirmed,
            }),
        );
    }
    let mut rows: Vec<IssueRow> = Vec::new();
    let mut not_issued: Vec<IssueRefusal> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut totals = Totals::new();
    let mut totals_complete = true;
    let mut frozen: Vec<Invoice> = Vec::new();
    // Between the first number that is given and the closing entry nothing
    // returns early, for the reason a run does not.
    let shutdown = app.shutdown_token();
    let mut reached = 0_usize;
    for draft in &asked {
        if shutdown.is_cancelled() {
            break;
        }
        reached += 1;
        let done = if order.dry_run {
            billing::would_issue(app, settings, &draft.id, order.due_at, order.issued_at)
        } else {
            billing::issue(
                app,
                settings,
                &draft.id,
                order.due_at,
                order.issued_at,
                true,
            )
        };
        let invoice = match done {
            Ok(invoice) => invoice,
            Err(err) => {
                // As it is now: it may have been issued or voided since the
                // list was read.
                let now = db::invoice(store, &draft.id)
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| draft.clone());
                not_issued.push(IssueRefusal {
                    reason: match (now.state, &now.number) {
                        (InvoiceState::Issued, Some(number)) => {
                            format!("it is issued already, as {number}")
                        }
                        _ => err.message,
                    },
                    invoice_id: now.id,
                    number: now.number,
                    customer_id: now.customer_id,
                    customer_name: now.customer_name,
                    total: now.total,
                });
                continue;
            }
        };
        if totals_complete && let Err(err) = totals.add(invoice.total) {
            totals_complete = false;
            warnings.push(format!(
                "the totals are incomplete — they stop before the invoice of {}: {}. Every \
                 invoice listed is right; add them up from the list.",
                invoice.customer_name, err.message
            ));
        }
        rows.push(IssueRow {
            invoice_id: invoice.id.clone(),
            number: invoice.number.clone(),
            customer_id: invoice.customer_id.clone(),
            customer_name: invoice.customer_name.clone(),
            period_start: invoice.period_start,
            period_end: invoice.period_end,
            span: invoice.span,
            utc_offset_minutes: invoice.utc_offset_minutes,
            total: invoice.total,
            issued_at: invoice.issued_at,
            due_at: invoice.due_at,
        });
        if !order.dry_run {
            frozen.push(invoice);
        }
    }
    let not_reached = asked.len() - reached;
    if not_reached > 0 {
        warnings.push(format!(
            "Nocturne began shutting down, so this stopped after {reached} of {}. The other \
             {not_reached} are drafts still.",
            counted(asked.len(), "draft")
        ));
    }
    if !order.dry_run {
        app.audit(
            "isp.invoice.issue",
            None,
            format!(
                "Issued {} of {}{}{}; {}",
                frozen.len(),
                counted(asked.len(), "draft"),
                match (frozen.first(), frozen.last()) {
                    (Some(first), Some(last)) if frozen.len() > 1 => format!(
                        ", {} to {}",
                        first.number.as_deref().unwrap_or_default(),
                        last.number.as_deref().unwrap_or_default()
                    ),
                    (Some(only), _) => format!(", {}", only.number.as_deref().unwrap_or_default()),
                    _ => String::new(),
                },
                if not_reached > 0 {
                    ", and stopped because Nocturne was shutting down"
                } else {
                    ""
                },
                totals.said()
            ),
            json!({
                "run": run,
                "considered": reached,
                "not_reached": not_reached,
                "issued": rows,
                "not_issued": not_issued,
                "totals": totals,
                "warnings": warnings,
            }),
        );
        if !frozen.is_empty() {
            invoices_changed(app, "issued", &frozen.iter().collect::<Vec<_>>());
        }
    }
    Ok(IssueResult {
        dry_run: order.dry_run,
        considered: count(reached),
        not_reached: count(not_reached),
        issued: if order.dry_run { 0 } else { count(rows.len()) },
        invoices: rows,
        not_issued,
        totals,
        warnings,
        note: if order.dry_run {
            "nothing was written: these are the drafts that would be issued. An issued invoice \
             has a number and is never changed again."
                .to_string()
        } else {
            "each has its number and is never changed again: one that is wrong is voided, with a \
             reason, and issued anew"
                .to_string()
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_billing_run_previews_unless_it_is_told_otherwise() {
        let params: RunParams =
            serde_json::from_value(json!({"period_start": 0, "period_end": 1})).unwrap();
        assert!(params.dry_run, "a run that writes has to be asked for");
        assert!(!params.issue);
        let asked: RunParams = serde_json::from_value(
            json!({"period_start": 0, "period_end": 1, "dry_run": false, "issue": true}),
        )
        .unwrap();
        assert!(!asked.dry_run && asked.issue);
        // Naming the month is still only a preview.
        let named: RunParams = serde_json::from_value(json!({"month": "2025-10"})).unwrap();
        assert!(named.dry_run && named.period_start.is_none());
        // And a word that is not one of these is a mistake, not a run over
        // everybody.
        let wrong: Result<RunParams, _> =
            serde_json::from_value(json!({"month": "2025-10", "customers": ["a"]}));
        assert!(wrong.is_err(), "a run takes no parameter it does not know");
    }
}
