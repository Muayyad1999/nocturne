//! The RPC surface and the events.
//!
//! Specification: `docs/dev/features/isp.md`. Every method is reachable only
//! through `App::rpc`, and every mutation calls `audit(...)`, because this is
//! money.
//!
//! There is no method here that sends anything to a device, and no code path
//! in this crate that opens a session, creates a change or writes a
//! configuration. Suspending a customer for non-payment sets a field on a
//! record and tells whoever is reading that nothing was sent — cutting the
//! service off is a decision a person makes on the router.

use std::collections::BTreeSet;

use nocturne_app::{App, AppBuilder, AppError, AppResult, NoParams, settings, util};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::billing::counted;
use crate::calendar::{Calendar, day_text};
use crate::model::{
    Customer, Deposit, Invoice, InvoiceView, LARGEST_ROUNDING, Payment, Settings, Settlement,
    Subscription, speed,
};
use crate::money::{CURRENCIES, Currency, Money};
use crate::reports::open_end;
use crate::{billing, charges, db, deposits, network, payments, plans, records, reports, runs};

pub const SETTINGS_SECTION: &str = "isp";

fn config(app: &App) -> AppResult<Settings> {
    settings::get::<Settings>(app, SETTINGS_SECTION)
}

/// The business's calendar, as it is set now. Anything that names a period,
/// or says whether an invoice is overdue, starts here — and is refused here
/// when the setting is not a calendar.
fn calendar(app: &App) -> AppResult<Calendar> {
    Calendar::of(&config(app)?)
}

/// What may be stored in this feature's settings. Only the rounding is judged
/// where it is written: it is a map, so a wrong figure in it would not be
/// found until somebody's bill had been rounded by it.
fn check_settings(patch: &Value) -> AppResult<()> {
    let Some(steps) = patch.get("bill_rounding") else {
        return Ok(());
    };
    let bad = || {
        AppError::invalid(format!(
            "bills are rounded per currency, each to a whole number of its smallest unit from 0, \
             which is off, to {LARGEST_ROUNDING}: like {{\"IQD\": 250}}"
        ))
    };
    for (code, step) in steps.as_object().ok_or_else(bad)? {
        Currency::of(code)?;
        if !step
            .as_i64()
            .is_some_and(|step| (0..=LARGEST_ROUNDING).contains(&step))
        {
            return Err(bad());
        }
    }
    Ok(())
}

/// Records changed: a screen showing them refetches.
fn changed(app: &App, kinds: &[&str]) {
    app.publish("isp.changed", &json!({"kinds": kinds}));
}

pub(crate) fn invoices_changed(app: &App, change: &str, invoices: &[&Invoice]) {
    app.publish(
        "isp.invoices.changed",
        &json!({
            "change": change,
            "ids": invoices.iter().map(|invoice| invoice.id.as_str()).collect::<Vec<_>>(),
            "customer_ids": invoices
                .iter()
                .map(|invoice| invoice.customer_id.as_str())
                .collect::<Vec<_>>(),
        }),
    );
}

/// Money came in, was set against bills, taken off them or withdrawn. Every
/// bill that reads differently for it is named.
fn payments_changed(app: &App, change: &str, payments: &[&Payment], invoice_ids: &[String]) {
    app.publish(
        "isp.payments.changed",
        &json!({
            "change": change,
            "ids": payments.iter().map(|payment| &payment.id).collect::<Vec<_>>(),
            "customer_ids": payments
                .iter()
                .map(|payment| &payment.customer_id)
                .collect::<BTreeSet<_>>(),
            "invoice_ids": invoice_ids,
        }),
    );
}

/// The bills a payment stands against, oldest first.
fn bills_of(payment: &Payment) -> Vec<String> {
    payment
        .settles
        .iter()
        .filter(|settlement| settlement.stands())
        .map(|settlement| settlement.invoice_id.clone())
        .collect()
}

fn deposit_changed(app: &App, change: &str, deposit: &Deposit) {
    app.publish(
        "isp.deposits.changed",
        &json!({
            "change": change,
            "ids": [deposit.id],
            "customer_ids": [deposit.customer_id],
        }),
    );
}

/// What some settlements pay, for the trail: the bills by number, each with
/// how much of it, and the rate when there was one.
fn paid_by(settlements: &[&Settlement]) -> String {
    settlements
        .iter()
        .map(|one| {
            format!(
                "{} of {}{}",
                one.settled.said(),
                match &one.invoice_number {
                    Some(number) => format!("invoice {number}"),
                    None => "an invoice".to_string(),
                },
                match &one.conversion {
                    Some(conversion) => format!(
                        " ({})",
                        billing::conversion_note(conversion, one.amount, one.settled)
                    ),
                    None => String::new(),
                }
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// A credit note was issued, set against an invoice or voided.
///
/// It has its own topic, and it also publishes on one of the older ones,
/// because what changed on screen is not the note: it is the settlement of
/// the invoice it stands against, or — for a note on the account — the
/// customer's balance. A screen that shows either follows
/// `isp.invoices.changed` and `isp.changed` and has never heard of this
/// topic; without the second event an open arrears list goes on showing a
/// debt that was written off a minute ago.
fn credit_changed(app: &App, change: &str, credit: &crate::model::CreditNote) {
    app.publish(
        "isp.credits.changed",
        &json!({
            "change": change,
            "ids": [credit.id],
            "customer_ids": [credit.customer_id],
            "invoice_ids": credit.invoice_id.iter().collect::<Vec<_>>(),
        }),
    );
    match &credit.invoice_id {
        Some(invoice_id) => app.publish(
            "isp.invoices.changed",
            &json!({
                "change": "updated",
                "ids": [invoice_id],
                "customer_ids": [credit.customer_id],
            }),
        ),
        None => changed(app, &["credits"]),
    }
}

// ------------------------------------------------------------------ params

#[derive(Debug, Deserialize)]
struct IdParams {
    id: String,
}

#[derive(Debug, Deserialize)]
struct ReasonParams {
    id: String,
    #[serde(default)]
    reason: String,
}

#[derive(Debug, Deserialize)]
struct CustomerGetParams {
    id: String,
    /// How many of their invoices to send back, newest first.
    #[serde(default = "twenty")]
    invoices: u32,
}

fn twenty() -> u32 {
    20
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DraftParams {
    customer_id: String,
    /// The period as a month of the business's calendar, `2025-10`…
    #[serde(default)]
    month: Option<String>,
    /// …or as its first and its last day, `2025-12-25`…
    #[serde(default)]
    first_day: Option<String>,
    #[serde(default)]
    last_day: Option<String>,
    /// …or as two instants, in milliseconds since the epoch. One of the
    /// three.
    #[serde(default)]
    period_start: Option<i64>,
    #[serde(default)]
    period_end: Option<i64>,
    /// Only this plan of theirs, through all its amendments. With no period,
    /// the next one of its own that is on no bill.
    #[serde(default)]
    subscription_id: Option<String>,
    /// Something to charge for beside the plans, or, with no period and no
    /// plan, on its own.
    #[serde(default)]
    charge: Option<billing::ChargeInput>,
    /// Make a draft with no lines, to add them by hand.
    #[serde(default)]
    allow_empty: bool,
    /// Say what the draft would be and write nothing.
    #[serde(default)]
    dry_run: bool,
}

impl DraftParams {
    fn asked(&self) -> billing::PeriodAsk {
        billing::PeriodAsk {
            month: self.month.clone(),
            first_day: self.first_day.clone(),
            last_day: self.last_day.clone(),
            period_start: self.period_start,
            period_end: self.period_end,
        }
    }

    /// What is to be drafted. A caller who names no period means one of two
    /// things that need none: a charge that is for no stretch of time, or a
    /// plan's next bill, which the ledger knows better than they do.
    fn order(
        &self,
        app: &App,
        calendar: &Calendar,
        customer: &Customer,
    ) -> AppResult<billing::Order> {
        let asked = self.asked();
        let subscription_id = self
            .subscription_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty());
        let window = match subscription_id {
            None if asked.is_silent() && (self.allow_empty || self.charge.is_some()) => {
                return Ok(billing::Order::charge(
                    calendar.day(util::now_ms()),
                    self.charge.clone(),
                ));
            }
            Some(id) if asked.is_silent() => next_period_of(app, calendar, customer, id)?,
            _ => billing::period(calendar, &asked)?,
        };
        Ok(billing::Order {
            window,
            subscription_id: subscription_id.map(str::to_string),
            charge: self.charge.clone(),
            allow_empty: self.allow_empty,
        })
    }
}

/// The next period of one plan that is on no bill.
fn next_period_of(
    app: &App,
    calendar: &Calendar,
    customer: &Customer,
    subscription_id: &str,
) -> AppResult<billing::Window> {
    let (subscriptions, bills) = plans::books(app.store(), &customer.id)?;
    let all = plans::plans(&subscriptions, &bills, calendar);
    let plan = all
        .iter()
        .find(|plan| plan.is_made_of(subscription_id))
        .ok_or_else(|| AppError::invalid(format!("{} has no such plan", customer.name)))?;
    let (days, _) = plan.next(calendar).ok_or_else(|| {
        AppError::conflict(format!(
            "every day of {} is on a bill already",
            plan.last().tariff_name
        ))
    })?;
    Ok(billing::Window::of_days(days))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct IssueParams {
    /// One invoice…
    #[serde(default)]
    id: Option<String>,
    /// …or several drafts in one go, which is a preview unless `dry_run` is
    /// explicitly `false`.
    #[serde(default)]
    ids: Vec<String>,
    #[serde(default)]
    dry_run: Option<bool>,
    #[serde(default)]
    due_at: Option<i64>,
    /// For entering an invoice that already exists on paper. It may not be
    /// in the future.
    #[serde(default)]
    issued_at: Option<i64>,
    /// Somebody looked at the date and it is right ([`crate::clock`]).
    #[serde(default)]
    date_confirmed: bool,
}

#[derive(Debug, Deserialize)]
struct LineRemoveParams {
    invoice_id: String,
    line_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AllocateParams {
    /// The credit note, which must be on the account.
    id: String,
    /// The invoice to set it against.
    invoice_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TakeOffParams {
    customer_id: String,
    /// The charge that waits for their next bill.
    id: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct ArrearsParams {
    customer_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RevenueParams {
    since: i64,
    #[serde(default)]
    until: Option<i64>,
    /// Ask for one figure instead of several, at rates you supply.
    #[serde(default)]
    convert: Option<reports::ConvertRequest>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct UsageParams {
    /// One customer, or the page described by the rest of these.
    customer_id: Option<String>,
    query: Option<String>,
    state: Option<String>,
    currency: Option<String>,
    tower: Option<String>,
    device_id: Option<String>,
    limit: Option<u32>,
    cursor: Option<String>,
    /// Average over a window instead of taking the latest reading.
    since: Option<i64>,
    until: Option<i64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct CapacityParams {
    link_id: Option<String>,
    tower: Option<String>,
    since: Option<i64>,
    until: Option<i64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct MarginParams {
    link_id: Option<String>,
    tower: Option<String>,
    customer_id: Option<String>,
}

// ----------------------------------------------------------------- results

#[derive(Debug, Serialize)]
struct CurrencyRow {
    code: &'static str,
    /// Digits after the point in everyday use.
    digits: u32,
    /// Minor units in one major unit.
    scale: i64,
    name: &'static str,
    /// What 1,000 minor units of it is, written out — so a screen cannot
    /// assume hundredths.
    thousand_minor_units: String,
}

#[derive(Debug, Serialize)]
struct CustomerPage {
    customers: Vec<Customer>,
    /// How many match the filter in all.
    matching: u64,
    /// Pass this back as `cursor` for the next page; `None` on the last one.
    next_cursor: Option<String>,
}

#[derive(Debug, Serialize)]
struct SubscriptionRow {
    #[serde(flatten)]
    subscription: Subscription,
    /// Its first day, `2025-12-25`, in the calendar it was agreed in.
    first_day: String,
    /// The last day it is charged for. `None` while no end was named, and
    /// for terms that never had a day: those read `ended` with no last day.
    last_day: Option<String>,
    /// The agreed figure as a monthly one, for comparing plans. Derived, and
    /// rounded when the period does not divide evenly.
    monthly_price: Money,
    monthly_exact: bool,
}

/// Subscriptions with the days they were in force on. `of` holds every plan
/// that any of them is part of, because the day an amendment took over is the
/// new terms' and the old ones cannot know it.
fn subscription_rows(
    subscriptions: Vec<Subscription>,
    of: &[Subscription],
    business: &Calendar,
) -> AppResult<Vec<SubscriptionRow>> {
    let days = plans::days_by_terms(of, business);
    subscriptions
        .into_iter()
        .map(|subscription| {
            let monthly = subscription.monthly_price()?;
            let on = days.get(&subscription.id);
            Ok(SubscriptionRow {
                first_day: day_text(
                    on.map_or_else(|| subscription.days(business).first, |days| days.first),
                ),
                last_day: on
                    .filter(|days| days.end != i64::MAX)
                    .map(|days| day_text(days.last())),
                subscription,
                monthly_price: monthly.amount,
                monthly_exact: monthly.exact,
            })
        })
        .collect()
}

/// A result as JSON, for a method that answers with one of two shapes.
fn value<T: Serialize>(result: T) -> AppResult<Value> {
    serde_json::to_value(result)
        .map_err(|err| AppError::internal(format!("the answer could not be written: {err}")))
}

/// The invoice a credit note stands against, for the trail: by
/// its number, which is what somebody reading it has on paper.
fn against(view: Option<&InvoiceView>, invoice_id: Option<&String>) -> String {
    match (
        view.and_then(|view| view.invoice.number.as_ref()),
        invoice_id,
    ) {
        (Some(number), _) => format!(" against invoice {number}"),
        (None, Some(_)) => " against an invoice".to_string(),
        (None, None) => " on account".to_string(),
    }
}

fn audit_void(app: &App, payment: &Payment) {
    let settles: Vec<&Settlement> = payment
        .settles
        .iter()
        .filter(|settlement| settlement.stands())
        .collect();
    app.audit(
        "isp.payment.void",
        None,
        format!(
            "Voided {} of {} from customer {}{}",
            payment.called(),
            payment.amount.said(),
            payment.customer_id,
            if settles.is_empty() {
                String::new()
            } else {
                format!(", which had paid {}", paid_by(&settles))
            }
        ),
        json!({
            "payment": payment.id,
            "number": payment.number,
            "customer": payment.customer_id,
            "settles": payment.settles,
            "amount": payment.amount,
            "reason": payment.void_reason,
        }),
    );
}

fn invoice_views(app: &App, invoices: Vec<Invoice>) -> AppResult<Vec<InvoiceView>> {
    let now = util::now_ms();
    let today = calendar(app)?;
    invoices
        .into_iter()
        .map(|invoice| billing::invoice_view(app.store(), &today, invoice, now))
        .collect()
}

// -------------------------------------------------------------------- init

pub fn init(builder: &mut AppBuilder) {
    settings::declare(builder, SETTINGS_SECTION, &Settings::default());
    settings::check_writes(builder, SETTINGS_SECTION, check_settings);
    // Without its tables there is nowhere to keep a ledger: failing here
    // means a broken database, not a condition to carry on with.
    db::init(builder.store()).expect("the isp feature's tables can be created");
    let router = &mut builder.router;

    // ------------------------------------------------------------ reference

    router.add("isp.currencies", |_: App, _: NoParams| async move {
        Ok::<Vec<CurrencyRow>, AppError>(
            CURRENCIES
                .iter()
                .map(|known| {
                    let currency =
                        Currency::of(known.code).expect("every code in the table is a currency");
                    CurrencyRow {
                        code: known.code,
                        digits: known.digits,
                        scale: currency.scale(),
                        name: known.name,
                        thousand_minor_units: Money::new(1_000, currency).text(),
                    }
                })
                .collect(),
        )
    });

    router.add("isp.summary", |app: App, _: NoParams| async move {
        reports::summary(&app, &config(&app)?)
    });

    // ------------------------------------------------------------ customers

    router.add(
        "isp.customers",
        |app: App, params: db::CustomerQuery| async move {
            let page = db::customers(app.store(), &params)?;
            Ok(CustomerPage {
                next_cursor: page.next_cursor,
                matching: page.matching,
                customers: page.customers,
            })
        },
    );

    router.add(
        "isp.customer.get",
        |app: App, params: CustomerGetParams| async move {
            let settings = config(&app)?;
            let business = Calendar::of(&settings)?;
            let customer = db::require_customer(app.store(), &params.id)?;
            let (subscriptions, bills) = plans::books(app.store(), &customer.id)?;
            let billing = plans::standing(
                &plans::plans(&subscriptions, &bills, &business),
                &business,
                util::now_ms(),
            );
            let invoices = db::invoices(
                app.store(),
                &db::InvoiceQuery {
                    customer_id: Some(customer.id.clone()),
                    limit: Some(params.invoices.clamp(1, 500)),
                    ..db::InvoiceQuery::default()
                },
            )?;
            let usage = network::usage(
                &app,
                &settings,
                std::slice::from_ref(&customer),
                network::PageOf::one(),
                None,
            )
            .await?
            .rows
            .into_iter()
            .next()
            .ok_or_else(|| AppError::internal("the usage report lost its only row"))?;
            Ok(json!({
                "customer": customer,
                "currency": customer.currency,
                "subscriptions": subscription_rows(
                    subscriptions.clone(),
                    &subscriptions,
                    &business,
                )?,
                // Which days are on no bill and what each plan is billed for
                // next: a screen that worked it out would be a second
                // calendar.
                "billing": billing,
                // What was agreed once and is on no bill yet, and the money
                // of theirs that is held for something.
                "next_bill": customer.to_charge(&bills),
                "deposits": db::deposits(
                    app.store(),
                    &db::DepositQuery {
                        customer_id: Some(customer.id.clone()),
                        limit: Some(500),
                        ..db::DepositQuery::default()
                    },
                )?,
                "invoices": invoice_views(&app, invoices)?,
                "balance": billing::balance(&app, &customer.id)?,
                "usage": usage,
            }))
        },
    );

    router.add(
        "isp.customer.save",
        |app: App, params: records::CustomerInput| async move {
            let saved = records::save_customer(&app, params)?;
            // Filed under no device: a customer's record is not part of the
            // serving device's history, and that history is read by other
            // features (an incident's timeline collects every entry filed
            // under one of its devices).
            app.audit(
                "isp.customer.save",
                None,
                format!(
                    "{} customer {} ({})",
                    if saved.created { "Added" } else { "Updated" },
                    saved.customer.id,
                    saved.customer.currency
                ),
                json!({
                    "customer": saved.customer.id,
                    "name": saved.customer.name,
                    "currency": saved.customer.currency,
                    "created": saved.created,
                    "warnings": saved.warnings,
                }),
            );
            changed(&app, &["customers"]);
            Ok(saved)
        },
    );

    router.add(
        "isp.customer.state",
        |app: App, params: records::StateInput| async move {
            let set = records::set_customer_state(&app, &config(&app)?, &params)?;
            // The reason is whatever the operator typed, which may be
            // anything they know about the customer: it is kept in the
            // detail, and the message says only what changed.
            app.audit(
                "isp.customer.state",
                None,
                format!(
                    "Set customer {} from {} to {}{}",
                    set.customer.id,
                    set.was.as_str(),
                    set.customer.state.as_str(),
                    if set.ended.is_empty() {
                        String::new()
                    } else {
                        format!(", and ended {} of theirs", counted(set.ended.len(), "plan"))
                    }
                ),
                json!({
                    "customer": set.customer.id,
                    "name": set.customer.name,
                    "was": set.was,
                    "now": set.customer.state,
                    "reason": params.reason.trim(),
                    "ended": set.ended,
                    "device_changed": false,
                }),
            );
            if set.ended.is_empty() {
                changed(&app, &["customers"]);
            } else {
                changed(&app, &["customers", "subscriptions"]);
            }
            Ok(set)
        },
    );

    router.add(
        "isp.customer.promise",
        |app: App, params: records::PromiseInput| async move {
            let customer = records::promise(&app, &config(&app)?, &params)?;
            app.audit(
                "isp.customer.promise",
                None,
                match &customer.promise {
                    Some(promise) => {
                        format!(
                            "Customer {} promised to pay on {}",
                            customer.id, promise.day
                        )
                    }
                    None => format!("Took off the promise of customer {} to pay", customer.id),
                },
                json!({
                    "customer": customer.id,
                    "day": customer.promise.as_ref().map(|promise| &promise.day),
                    "note": customer.promise.as_ref().map(|promise| &promise.note),
                }),
            );
            changed(&app, &["customers"]);
            Ok(customer)
        },
    );

    router.add(
        "isp.next_bill.add",
        |app: App, params: charges::NextBillInput| async move {
            let done = charges::add_to_next_bill(&app, params)?;
            app.audit(
                "isp.next_bill.add",
                None,
                format!(
                    "Put a charge of {} on the next bill of customer {}",
                    done.charge.amount.said(),
                    done.customer_id
                ),
                json!({
                    "customer": done.customer_id,
                    "charge": done.charge.id,
                    "description": done.charge.description,
                    "amount": done.charge.amount,
                }),
            );
            changed(&app, &["customers"]);
            Ok(done)
        },
    );

    router.add(
        "isp.next_bill.remove",
        |app: App, params: TakeOffParams| async move {
            let done = charges::take_off_next_bill(&app, &params.customer_id, &params.id)?;
            app.audit(
                "isp.next_bill.remove",
                None,
                format!(
                    "Took a charge of {} off the next bill of customer {}",
                    done.charge.amount.said(),
                    done.customer_id
                ),
                json!({
                    "customer": done.customer_id,
                    "charge": done.charge.id,
                    "description": done.charge.description,
                    "amount": done.charge.amount,
                }),
            );
            changed(&app, &["customers"]);
            Ok(done)
        },
    );

    router.add(
        "isp.customer.delete",
        |app: App, params: IdParams| async move {
            let deleted = records::delete_customer(&app, &params.id)?;
            if deleted.deleted {
                app.audit(
                    "isp.customer.delete",
                    None,
                    format!(
                        "Deleted customer {} (they had no invoices, payments, deposits or credit \
                         notes)",
                        params.id
                    ),
                    json!({"customer": params.id, "name": deleted.name}),
                );
                changed(&app, &["customers", "subscriptions"]);
            }
            Ok(deleted)
        },
    );

    // -------------------------------------------------------------- tariffs

    router.add("isp.tariffs", |app: App, _: NoParams| async move {
        records::tariff_rows(&app)
    });

    router.add(
        "isp.tariff.save",
        |app: App, params: records::TariffInput| async move {
            let saved = records::save_tariff(&app, params)?;
            app.audit(
                "isp.tariff.save",
                None,
                format!(
                    "{} tariff {} ({}, {} {})",
                    if saved.created { "Added" } else { "Updated" },
                    saved.tariff.name,
                    speed(saved.tariff.mbit, saved.tariff.upload_mbit),
                    saved.period_price.said(),
                    saved.tariff.period.each()
                ),
                json!({
                    "tariff": saved.tariff.id,
                    "period_price": saved.period_price,
                    "subscriptions_unaffected": saved.subscriptions_unaffected,
                }),
            );
            changed(&app, &["tariffs"]);
            Ok(saved)
        },
    );

    router.add(
        "isp.tariff.delete",
        |app: App, params: IdParams| async move {
            let (deleted, name) = records::delete_tariff(&app, &params.id)?;
            if deleted {
                app.audit(
                    "isp.tariff.delete",
                    None,
                    format!("Deleted tariff {name}"),
                    json!({"tariff": params.id}),
                );
                changed(&app, &["tariffs"]);
            }
            Ok(json!({"deleted": deleted, "name": name}))
        },
    );

    // ------------------------------------------------------- single charges

    router.add("isp.charges", |app: App, _: NoParams| async move {
        charges::prices(&app)
    });

    router.add(
        "isp.charge.save",
        |app: App, params: charges::PriceInput| async move {
            let (charge, created) = charges::save_price(&app, params)?;
            app.audit(
                "isp.charge.save",
                None,
                format!(
                    "{} {} in the price list at {}",
                    if created { "Put" } else { "Changed" },
                    charge.name,
                    charge.price.said()
                ),
                json!({"charge": charge.id, "price": charge.price}),
            );
            changed(&app, &["charges"]);
            Ok(json!({"charge": charge, "created": created}))
        },
    );

    router.add(
        "isp.charge.delete",
        |app: App, params: IdParams| async move {
            let (deleted, name) = charges::delete_price(&app, &params.id)?;
            if deleted {
                app.audit(
                    "isp.charge.delete",
                    None,
                    format!("Took {name} off the price list"),
                    json!({"charge": params.id}),
                );
                changed(&app, &["charges"]);
            }
            Ok(json!({"deleted": deleted, "name": name}))
        },
    );

    // --------------------------------------------------------- subscriptions

    router.add(
        "isp.subscriptions",
        |app: App, params: db::SubscriptionQuery| async move {
            let business = calendar(&app)?;
            let subscriptions = db::subscriptions(app.store(), &params)?;
            // The filter may have left out the terms that replaced these, or
            // the ones these replaced, so the plans are read whole.
            let whole = db::subscriptions(
                app.store(),
                &db::SubscriptionQuery {
                    customer_id: params.customer_id.clone(),
                    ..db::SubscriptionQuery::default()
                },
            )?;
            subscription_rows(subscriptions, &whole, &business)
        },
    );

    router.add(
        "isp.subscription.create",
        |app: App, params: records::SubscriptionInput| async move {
            let settings = config(&app)?;
            let saved = records::create_subscription(&app, &settings, params)?;
            let sold = &saved.subscription;
            let first_day = day_text(sold.days(&Calendar::of(&settings)?).first);
            app.audit(
                "isp.subscription.create",
                None,
                format!(
                    "Subscribed customer {} to {} at {} {} ({}) from {first_day}{}",
                    sold.customer_id,
                    sold.tariff_name,
                    sold.price.said(),
                    sold.period.each(),
                    speed(sold.mbit, sold.upload_mbit),
                    if saved.charges.is_empty() {
                        String::new()
                    } else {
                        format!(
                            ", and put {} on their next bill",
                            counted(saved.charges.len(), "single charge")
                        )
                    }
                ),
                json!({
                    "subscription": sold.id,
                    "customer": sold.customer_id,
                    "tariff": sold.tariff_id,
                    "agreed_price": sold.price,
                    "agreed_mbit": sold.mbit,
                    "agreed_upload_mbit": sold.upload_mbit,
                    "first_day": first_day,
                    "charges": saved.charges,
                }),
            );
            if saved.charges.is_empty() {
                changed(&app, &["subscriptions"]);
            } else {
                changed(&app, &["subscriptions", "customers"]);
            }
            Ok(saved)
        },
    );

    router.add(
        "isp.subscription.amend",
        |app: App, params: records::AmendInput| async move {
            let settings = config(&app)?;
            let saved = records::amend_subscription(&app, &settings, &params)?;
            let new = &saved.subscription;
            let first_day = day_text(new.days(&Calendar::of(&settings)?).first);
            app.audit(
                "isp.subscription.amend",
                None,
                format!(
                    "Amended customer {}'s terms to {} at {} {} ({}) from {first_day}; the \
                     old subscription ended rather than being rewritten",
                    new.customer_id,
                    new.tariff_name,
                    new.price.said(),
                    new.period.each(),
                    speed(new.mbit, new.upload_mbit)
                ),
                json!({
                    "subscription": new.id,
                    "replaced": new.amends,
                    "customer": new.customer_id,
                    "tariff": new.tariff_id,
                    "agreed_price": new.price,
                    "agreed_mbit": new.mbit,
                    "agreed_upload_mbit": new.upload_mbit,
                    "first_day": first_day,
                }),
            );
            changed(&app, &["subscriptions"]);
            Ok(saved)
        },
    );

    router.add(
        "isp.subscription.end",
        |app: App, params: records::EndInput| async move {
            let done = records::end_subscription(&app, &config(&app)?, &params)?;
            let ended = &done.subscription;
            app.audit(
                "isp.subscription.end",
                None,
                format!(
                    "{} customer {}'s subscription to {}{}",
                    if params.undo {
                        "Took back the end of"
                    } else if ended.ran() {
                        "Ended"
                    } else {
                        "Took back"
                    },
                    ended.customer_id,
                    ended.tariff_name,
                    match &done.closing.last_day {
                        Some(day) if ended.ran() && !params.undo =>
                            format!(", with {day} as its last day"),
                        _ => String::new(),
                    }
                ),
                json!({
                    "subscription": ended.id,
                    "customer": ended.customer_id,
                    "ended_at": ended.ended_at,
                    "last_day": done.closing.last_day,
                    "reason": params.reason.trim(),
                    "undo": params.undo,
                    "taken_back": done
                        .taken_back
                        .iter()
                        .map(|terms| &terms.id)
                        .collect::<Vec<_>>(),
                }),
            );
            changed(&app, &["subscriptions"]);
            Ok(done)
        },
    );

    // ---------------------------------------------------------------- links

    router.add("isp.links", |app: App, _: NoParams| async move {
        records::links(&app)
    });

    router.add(
        "isp.link.save",
        |app: App, params: records::LinkInput| async move {
            let (link, created) = records::save_link(&app, params)?;
            app.audit(
                "isp.link.save",
                link.device_id.as_deref(),
                format!(
                    "{} link {} ({}{})",
                    if created { "Added" } else { "Updated" },
                    link.name,
                    if link.capacity_mbit > 0 {
                        format!("{} Mbit/s", link.capacity_mbit)
                    } else {
                        "no capacity recorded".to_string()
                    },
                    match &link.cost_per_mbit {
                        Some(cost) => format!(
                            ", at {} {} for each Mbit/s",
                            cost.said(),
                            link.cost_period.each()
                        ),
                        None => String::new(),
                    }
                ),
                json!({
                    "link": link.id,
                    "capacity_mbit": link.capacity_mbit,
                    "cost_per_mbit": link.cost_per_mbit,
                }),
            );
            changed(&app, &["links"]);
            Ok(json!({"link": link, "created": created}))
        },
    );

    router.add("isp.link.delete", |app: App, params: IdParams| async move {
        let (deleted, name) = records::delete_link(&app, &params.id)?;
        if deleted {
            app.audit(
                "isp.link.delete",
                None,
                format!("Deleted link {name}"),
                json!({"link": params.id}),
            );
            changed(&app, &["links"]);
        }
        Ok(json!({"deleted": deleted, "name": name}))
    });

    // ------------------------------------------------------------- invoices

    router.add(
        "isp.invoices",
        |app: App, params: db::InvoiceQuery| async move {
            invoice_views(&app, db::invoices(app.store(), &params)?)
        },
    );

    router.add("isp.invoice.get", |app: App, params: IdParams| async move {
        let today = calendar(&app)?;
        let invoice = db::require_invoice(app.store(), &params.id)?;
        billing::invoice_view(app.store(), &today, invoice, util::now_ms())
    });

    router.add(
        "isp.invoice.draft",
        |app: App, params: DraftParams| async move {
            let settings = config(&app)?;
            let calendar = Calendar::of(&settings)?;
            let customer = db::require_customer(app.store(), &params.customer_id)?;
            let order = params.order(&app, &calendar, &customer)?;
            if params.dry_run {
                return billing::build(&app, &settings, &customer, &order);
            }
            let drafted = billing::draft(&app, &settings, &customer, &order)?;
            app.audit(
                "isp.invoice.draft",
                None,
                format!(
                    "Drafted an invoice for customer {} of {} for {} ({})",
                    customer.id,
                    drafted.invoice.total.said(),
                    order.window.days.text(),
                    counted(drafted.invoice.lines.len(), "line")
                ),
                json!({
                    "invoice": drafted.invoice.id,
                    "customer": customer.id,
                    "total": drafted.invoice.total,
                    "period_start": drafted.invoice.period_start,
                    "period_end": drafted.invoice.period_end,
                    "span": drafted.invoice.span,
                    "skipped": drafted.skipped,
                }),
            );
            invoices_changed(&app, "drafted", &[&drafted.invoice]);
            Ok(drafted)
        },
    );

    router.add(
        "isp.invoice.run",
        |app: App, params: runs::RunParams| async move { runs::run(&app, &config(&app)?, &params) },
    );

    router.add(
        "isp.invoice.line.add",
        |app: App, params: billing::LineInput| async move {
            let description = params.description.trim().to_string();
            let (amount, round_to) = (params.amount, params.round_to);
            let invoice = billing::add_line(&app, params)?;
            app.audit(
                "isp.invoice.line.add",
                None,
                match amount {
                    Some(amount) => format!(
                        "Added a line of {} to a draft invoice for customer {}",
                        amount.said(),
                        invoice.customer_id
                    ),
                    None => format!(
                        "Rounded a draft invoice for customer {} to the nearest {}: it comes to {}",
                        invoice.customer_id,
                        Money::new(round_to.unwrap_or_default(), invoice.currency).said(),
                        invoice.total.said()
                    ),
                },
                json!({
                    "invoice": invoice.id,
                    "customer": invoice.customer_id,
                    "description": description,
                    "amount": amount,
                    "round_to": round_to,
                    "total": invoice.total,
                }),
            );
            invoices_changed(&app, "updated", &[&invoice]);
            Ok(invoice)
        },
    );

    router.add(
        "isp.invoice.line.remove",
        |app: App, params: LineRemoveParams| async move {
            let invoice = billing::remove_line(&app, &params.invoice_id, &params.line_id)?;
            app.audit(
                "isp.invoice.line.remove",
                None,
                format!(
                    "Removed a line from a draft invoice for customer {}",
                    invoice.customer_id
                ),
                json!({
                    "invoice": invoice.id,
                    "customer": invoice.customer_id,
                    "line": params.line_id,
                    "total": invoice.total,
                }),
            );
            invoices_changed(&app, "updated", &[&invoice]);
            Ok(invoice)
        },
    );

    router.add(
        "isp.invoice.issue",
        |app: App, params: IssueParams| async move {
            let settings = config(&app)?;
            let id = match (&params.id, params.ids.is_empty()) {
                (Some(id), true) => id,
                (None, false) => {
                    let order = runs::IssueOrder {
                        ids: params.ids,
                        dry_run: params.dry_run.unwrap_or(true),
                        due_at: params.due_at,
                        issued_at: params.issued_at,
                        date_confirmed: params.date_confirmed,
                    };
                    return runs::issue_drafts(&app, &settings, &order).and_then(value);
                }
                _ => {
                    return Err(AppError::invalid(
                        "say which invoice to issue: one by its id, or several by their ids",
                    ));
                }
            };
            if params.dry_run == Some(true) {
                return billing::would_issue(&app, &settings, id, params.due_at, params.issued_at)
                    .and_then(value);
            }
            let invoice = billing::issue(
                &app,
                &settings,
                id,
                params.due_at,
                params.issued_at,
                params.date_confirmed,
            )?;
            app.audit(
                "isp.invoice.issue",
                None,
                format!(
                    "Issued invoice {} to customer {} for {}, due {}",
                    invoice.number.clone().unwrap_or_default(),
                    invoice.customer_id,
                    invoice.total.said(),
                    Calendar::stored(invoice.utc_offset_minutes)
                        .date_text(invoice.due_at.unwrap_or_default())
                ),
                json!({
                    "invoice": invoice.id,
                    "number": invoice.number,
                    "customer": invoice.customer_id,
                    "total": invoice.total,
                    "due_at": invoice.due_at,
                    "date_confirmed": params.date_confirmed,
                }),
            );
            app.publish(
                "isp.invoices.changed",
                &json!({
                    "change": "issued",
                    "ids": [invoice.id],
                    "customer_ids": [invoice.customer_id],
                    "currency": invoice.currency,
                    "total_minor": invoice.total.minor,
                    "due_at": invoice.due_at,
                }),
            );
            value(invoice)
        },
    );

    router.add(
        "isp.invoice.void",
        |app: App, params: ReasonParams| async move {
            let invoice = billing::void(&app, &params.id, &params.reason)?;
            app.audit(
                "isp.invoice.void",
                None,
                format!(
                    "Voided {} for customer {} ({})",
                    match &invoice.number {
                        Some(number) => format!("invoice {number}"),
                        None => "a draft invoice".to_string(),
                    },
                    invoice.customer_id,
                    invoice.total.said()
                ),
                json!({
                    "invoice": invoice.id,
                    "number": invoice.number,
                    "customer": invoice.customer_id,
                    "reason": invoice.void_reason,
                }),
            );
            invoices_changed(&app, "voided", &[&invoice]);
            Ok(invoice)
        },
    );

    router.add(
        "isp.invoice.reissue",
        |app: App, params: ReasonParams| async move {
            let reissued = billing::reissue(&app, &params.id, &params.reason)?;
            app.audit(
                "isp.invoice.reissue",
                None,
                format!(
                    "Voided {} for customer {} and drafted its replacement",
                    match &reissued.voided.number {
                        Some(number) => format!("invoice {number}"),
                        None => "a draft invoice".to_string(),
                    },
                    reissued.voided.customer_id
                ),
                json!({
                    "voided": reissued.voided.id,
                    "draft": reissued.draft.id,
                    "customer": reissued.voided.customer_id,
                    "reason": reissued.voided.void_reason,
                }),
            );
            invoices_changed(&app, "voided", &[&reissued.voided]);
            invoices_changed(&app, "drafted", &[&reissued.draft]);
            Ok(reissued)
        },
    );

    // ------------------------------------------------------------- payments

    router.add(
        "isp.payments",
        |app: App, params: db::PaymentQuery| async move { db::payments(app.store(), &params) },
    );

    router.add(
        "isp.payments.totals",
        |app: App, params: db::PaymentQuery| async move { payments::takings(&app, &params) },
    );

    router.add(
        "isp.payment.record",
        |app: App, params: payments::PaymentInput| async move {
            let settings = config(&app)?;
            let recorded = payments::record(&app, &settings, &Calendar::of(&settings)?, &params)?;
            if recorded.dry_run {
                return Ok(recorded);
            }
            let payment = &recorded.payment;
            let settles: Vec<&Settlement> = payment.settles.iter().collect();
            app.audit(
                "isp.payment.record",
                None,
                // How it came in and who took it are in somebody's own words,
                // so they go with the other things that were typed: in the
                // detail.
                format!(
                    "Recorded {} from customer {} as {}{}",
                    payment.amount.said(),
                    payment.customer_id,
                    payment.called(),
                    match (settles.is_empty(), recorded.left.minor > 0) {
                        (true, _) => ", on account".to_string(),
                        (false, false) => format!(", for {}", paid_by(&settles)),
                        (false, true) => format!(
                            ", for {}, and {} on account",
                            paid_by(&settles),
                            recorded.left.said()
                        ),
                    }
                ),
                json!({
                    "payment": payment.id,
                    "number": payment.number,
                    "customer": payment.customer_id,
                    "amount": payment.amount,
                    "method": payment.method,
                    "taken_by": payment.taken_by,
                    "settles": payment.settles,
                    "on_account": payment.on_account,
                    "date_confirmed": params.date_confirmed,
                }),
            );
            payments_changed(&app, "recorded", &[payment], &bills_of(payment));
            Ok(recorded)
        },
    );

    router.add(
        "isp.payment.settle",
        |app: App, params: payments::SettleInput| async move {
            let settled = payments::settle(&app, &calendar(&app)?, &params)?;
            if settled.dry_run {
                return Ok(settled);
            }
            let bills: Vec<&payments::SplitRow> = settled
                .split
                .iter()
                .filter(|row| row.settles.minor > 0)
                .collect();
            app.audit(
                "isp.payment.settle",
                None,
                format!(
                    "Set {} that customer {} had on account against {}; {} is left there",
                    settled.on_account.minus(settled.left)?.said(),
                    settled.customer_id,
                    bills
                        .iter()
                        .map(|row| format!(
                            "invoice {} ({})",
                            row.number.clone().unwrap_or_default(),
                            row.settles.said()
                        ))
                        .collect::<Vec<_>>()
                        .join(", "),
                    if settled.left.is_zero() {
                        "nothing".to_string()
                    } else {
                        settled.left.said()
                    }
                ),
                json!({
                    "customer": settled.customer_id,
                    "payments": settled
                        .payments
                        .iter()
                        .map(|payment| json!({
                            "payment": payment.id,
                            "number": payment.number,
                            "settles": payment.settles,
                        }))
                        .collect::<Vec<_>>(),
                    "left": settled.left,
                }),
            );
            payments_changed(
                &app,
                "settled",
                &settled.payments.iter().collect::<Vec<_>>(),
                &bills
                    .iter()
                    .map(|row| row.invoice_id.clone())
                    .collect::<Vec<_>>(),
            );
            Ok(settled)
        },
    );

    router.add(
        "isp.payment.take_back",
        |app: App, params: payments::TakeBackInput| async move {
            let taken = payments::take_back(&app, &calendar(&app)?, &params)?;
            let payment = &taken.payment;
            app.audit(
                "isp.payment.take_back",
                None,
                format!(
                    "Took {} back from customer {}: it was {}, and is on account",
                    payment.called(),
                    payment.customer_id,
                    paid_by(&taken.settlements.iter().collect::<Vec<_>>())
                ),
                json!({
                    "payment": payment.id,
                    "number": payment.number,
                    "customer": payment.customer_id,
                    "settlements": taken.settlements,
                    "reason": params.reason.trim(),
                }),
            );
            payments_changed(
                &app,
                "taken_back",
                &[payment],
                &taken
                    .settlements
                    .iter()
                    .map(|settlement| settlement.invoice_id.clone())
                    .collect::<Vec<_>>(),
            );
            Ok(taken)
        },
    );

    router.add(
        "isp.payment.void",
        |app: App, params: ReasonParams| async move {
            let payment = payments::void(&app, &params.id, &params.reason)?;
            audit_void(&app, &payment);
            payments_changed(&app, "voided", &[&payment], &bills_of(&payment));
            if let Some(deposit_id) = &payment.deposit_id {
                deposit_changed(
                    &app,
                    "reopened",
                    &db::require_deposit(app.store(), deposit_id)?,
                );
            }
            Ok(payment)
        },
    );

    // ------------------------------------------------------------- deposits

    router.add(
        "isp.deposits",
        |app: App, params: db::DepositQuery| async move { db::deposits(app.store(), &params) },
    );

    router.add(
        "isp.deposit.take",
        |app: App, params: deposits::DepositInput| async move {
            let settings = config(&app)?;
            let deposit = deposits::take(&app, &settings, &Calendar::of(&settings)?, &params)?;
            app.audit(
                "isp.deposit.take",
                None,
                format!(
                    "Took a deposit of {} from customer {}, as {}",
                    deposit.amount.said(),
                    deposit.customer_id,
                    deposit.number
                ),
                json!({
                    "deposit": deposit.id,
                    "number": deposit.number,
                    "customer": deposit.customer_id,
                    "amount": deposit.amount,
                    "held_for": deposit.held_for,
                    "method": deposit.method,
                    "taken_by": deposit.taken_by,
                    "date_confirmed": params.date_confirmed,
                }),
            );
            deposit_changed(&app, "taken", &deposit);
            Ok(deposit)
        },
    );

    router.add(
        "isp.deposit.give_back",
        |app: App, params: deposits::GiveBackInput| async move {
            let deposit = deposits::give_back(&app, &calendar(&app)?, &params)?;
            app.audit(
                "isp.deposit.give_back",
                None,
                format!(
                    "Gave deposit {} of {} back to customer {}",
                    deposit.number,
                    deposit.amount.said(),
                    deposit.customer_id
                ),
                json!({
                    "deposit": deposit.id,
                    "number": deposit.number,
                    "customer": deposit.customer_id,
                    "amount": deposit.amount,
                    "by": deposit.ended_by,
                    "note": deposit.ended_note,
                    "date_confirmed": params.date_confirmed,
                }),
            );
            deposit_changed(&app, "given_back", &deposit);
            Ok(deposit)
        },
    );

    router.add(
        "isp.deposit.keep",
        |app: App, params: deposits::KeepInput| async move {
            let kept = deposits::keep(&app, &calendar(&app)?, &params)?;
            app.audit(
                "isp.deposit.keep",
                None,
                format!(
                    "Kept deposit {} of {} from customer {}: it is money on account now",
                    kept.deposit.number,
                    kept.deposit.amount.said(),
                    kept.deposit.customer_id
                ),
                json!({
                    "deposit": kept.deposit.id,
                    "number": kept.deposit.number,
                    "customer": kept.deposit.customer_id,
                    "amount": kept.deposit.amount,
                    "payment": kept.payment.id,
                    "reason": kept.deposit.ended_note,
                    "date_confirmed": params.date_confirmed,
                }),
            );
            deposit_changed(&app, "kept", &kept.deposit);
            payments_changed(&app, "recorded", &[&kept.payment], &[]);
            Ok(kept)
        },
    );

    router.add(
        "isp.deposit.reopen",
        |app: App, params: ReasonParams| async move {
            let reopened = deposits::reopen(&app, &params.id, &params.reason)?;
            let deposit = &reopened.deposit;
            app.audit(
                "isp.deposit.reopen",
                None,
                format!(
                    "Took back the end of deposit {} of {} from customer {}: it is held again",
                    deposit.number,
                    deposit.amount.said(),
                    deposit.customer_id
                ),
                json!({
                    "deposit": deposit.id,
                    "number": deposit.number,
                    "customer": deposit.customer_id,
                    "amount": deposit.amount,
                    "voided_payment": reopened.voided.as_ref().map(|payment| &payment.id),
                    "reason": params.reason.trim(),
                }),
            );
            deposit_changed(&app, "reopened", deposit);
            if let Some(payment) = &reopened.voided {
                payments_changed(&app, "voided", &[payment], &bills_of(payment));
            }
            Ok(reopened)
        },
    );

    router.add(
        "isp.deposit.void",
        |app: App, params: ReasonParams| async move {
            let deposit = deposits::void(&app, &calendar(&app)?, &params.id, &params.reason)?;
            app.audit(
                "isp.deposit.void",
                None,
                format!(
                    "Voided deposit {} of {} from customer {}",
                    deposit.number,
                    deposit.amount.said(),
                    deposit.customer_id
                ),
                json!({
                    "deposit": deposit.id,
                    "number": deposit.number,
                    "customer": deposit.customer_id,
                    "amount": deposit.amount,
                    "reason": deposit.ended_note,
                }),
            );
            deposit_changed(&app, "voided", &deposit);
            Ok(deposit)
        },
    );

    // --------------------------------------------------------- credit notes

    router.add(
        "isp.credits",
        |app: App, params: db::CreditQuery| async move { db::credits(app.store(), &params) },
    );

    router.add(
        "isp.credit.issue",
        |app: App, params: billing::CreditInput| async move {
            let settings = config(&app)?;
            let date_confirmed = params.date_confirmed;
            let issued = billing::issue_credit(&app, &settings, &Calendar::of(&settings)?, params)?;
            let credit = &issued.credit;
            app.audit(
                "isp.credit.issue",
                None,
                format!(
                    "Credited {} to customer {}{}, as {}",
                    credit.amount.said(),
                    credit.customer_id,
                    against(issued.invoice.as_ref(), credit.invoice_id.as_ref()),
                    credit.number
                ),
                json!({
                    "credit": credit.id,
                    "number": credit.number,
                    "customer": credit.customer_id,
                    "invoice": credit.invoice_id,
                    "amount": credit.amount,
                    "reason": credit.reason,
                    "date_confirmed": date_confirmed,
                }),
            );
            credit_changed(&app, "issued", credit);
            Ok(issued)
        },
    );

    router.add(
        "isp.credit.allocate",
        |app: App, params: AllocateParams| async move {
            let allocated =
                billing::allocate_credit(&app, &calendar(&app)?, &params.id, &params.invoice_id)?;
            let credit = &allocated.credit;
            app.audit(
                "isp.credit.allocate",
                None,
                format!(
                    "Set credit note {} of {} to customer {}{}",
                    credit.number,
                    credit.amount.said(),
                    credit.customer_id,
                    against(allocated.invoice.as_ref(), credit.invoice_id.as_ref())
                ),
                json!({
                    "credit": credit.id,
                    "number": credit.number,
                    "customer": credit.customer_id,
                    "invoice": credit.invoice_id,
                    "amount": credit.amount,
                }),
            );
            credit_changed(&app, "allocated", credit);
            Ok(allocated)
        },
    );

    router.add(
        "isp.credit.void",
        |app: App, params: ReasonParams| async move {
            let credit = billing::void_credit(&app, &params.id, &params.reason)?;
            app.audit(
                "isp.credit.void",
                None,
                format!(
                    "Voided credit note {} of {} to customer {}",
                    credit.number,
                    credit.amount.said(),
                    credit.customer_id
                ),
                json!({
                    "credit": credit.id,
                    "number": credit.number,
                    "customer": credit.customer_id,
                    "invoice": credit.invoice_id,
                    "amount": credit.amount,
                    "reason": credit.void_reason,
                }),
            );
            credit_changed(&app, "voided", &credit);
            Ok(credit)
        },
    );

    // -------------------------------------------------------------- reports

    router.add(
        "isp.arrears",
        |app: App, params: ArrearsParams| async move {
            reports::arrears(&app, &config(&app)?, params.customer_id.as_deref())
        },
    );

    router.add(
        "isp.revenue",
        |app: App, params: RevenueParams| async move {
            reports::revenue(
                &app,
                params.since,
                open_end(params.until, util::now_ms()),
                params.convert,
            )
        },
    );

    router.add("isp.usage", |app: App, params: UsageParams| async move {
        let settings = config(&app)?;
        let (customers, page) = match &params.customer_id {
            Some(id) => (
                vec![db::require_customer(app.store(), id)?],
                network::PageOf::one(),
            ),
            None => {
                let page = db::customers(
                    app.store(),
                    &db::CustomerQuery {
                        query: params.query.clone(),
                        state: params.state.clone(),
                        currency: params.currency.clone(),
                        tower: params.tower.clone(),
                        device_id: params.device_id.clone(),
                        limit: Some(params.limit.unwrap_or(200)),
                        cursor: params.cursor.clone(),
                    },
                )?;
                (
                    page.customers,
                    network::PageOf {
                        matching: page.matching,
                        next_cursor: page.next_cursor,
                    },
                )
            }
        };
        let window = params
            .since
            .map(|since| (since, open_end(params.until, util::now_ms())));
        network::usage(&app, &settings, &customers, page, window).await
    });

    router.add(
        "isp.capacity",
        |app: App, params: CapacityParams| async move {
            let settings = config(&app)?;
            let window = params
                .since
                .map(|since| (since, open_end(params.until, util::now_ms())));
            network::capacity(
                &app,
                &settings,
                params.link_id.as_deref(),
                params.tower.as_deref(),
                window,
            )
            .await
        },
    );

    router.add("isp.margin", |app: App, params: MarginParams| async move {
        network::margin(
            &app,
            params.link_id.as_deref(),
            params.tower.as_deref(),
            params.customer_id.as_deref(),
        )
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rounding_step_that_is_no_step_is_refused_before_it_is_stored() {
        for good in [
            json!({}),
            json!({"payment_terms_days": 30}),
            json!({"bill_rounding": {}}),
            json!({"bill_rounding": {"IQD": 250, "usd": 0}}),
        ] {
            assert!(check_settings(&good).is_ok(), "{good}");
        }
        for bad in [
            json!({"bill_rounding": null}),
            json!({"bill_rounding": 250}),
            json!({"bill_rounding": {"IQD": null}}),
            json!({"bill_rounding": {"IQD": -250}}),
            json!({"bill_rounding": {"IQD": 2.5}}),
            json!({"bill_rounding": {"IQD": "250"}}),
            json!({"bill_rounding": {"IQD": 250_000}}),
            json!({"bill_rounding": {"XXX": 250}}),
        ] {
            let err = check_settings(&bad).expect_err("not a step");
            assert_eq!(err.code, "invalid", "{bad}");
        }
    }

    #[test]
    fn a_subscription_state_is_a_record_and_not_a_device_action() {
        // Nothing in this crate can be asked to change a device, so there is
        // no method name here that could be mistaken for one.
        let mut builder = nocturne_app::AppBuilder::new(nocturne_app::AppConfig::in_memory())
            .expect("an in-memory app");
        nocturne_app::init(&mut builder);
        init(&mut builder);
        let app = builder.build();
        let methods = app.methods();
        for method in methods.iter().filter(|name| name.starts_with("isp.")) {
            for forbidden in [
                "apply",
                "push",
                "configure",
                "suspend_service",
                "disconnect",
            ] {
                assert!(
                    !method.contains(forbidden),
                    "{method} sounds like it touches a device"
                );
            }
        }
    }

    #[test]
    fn subscription_state_serialises_in_snake_case() {
        assert_eq!(
            serde_json::to_value(crate::model::SubscriptionState::Ended).unwrap(),
            json!("ended")
        );
        assert_eq!(
            serde_json::to_value(crate::model::CustomerState::Cancelled).unwrap(),
            json!("cancelled")
        );
    }

    #[test]
    fn unknown_parameters_are_refused_rather_than_ignored() {
        // A caller who means `price` and types `prices` on a money path has
        // to be told, not quietly given the tariff's figure.
        let input: Result<records::TariffInput, _> =
            serde_json::from_value(json!({"name": "x", "prices": {"currency": "USD", "minor": 1}}));
        assert!(input.is_err(), "deny_unknown_fields on every input struct");
    }
}
