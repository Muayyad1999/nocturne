//! The records a person writes: customers, tariffs, subscriptions and links.
//!
//! Nothing in here touches a device. `service.device_id` is checked against
//! the inventory so that a customer cannot be hung off a device that does not
//! exist, and that is the whole of this feature's reach into the network from
//! the writing side.
//!
//! The writes that are guarded by a check on the customer's books — deleting
//! them, changing the currency they are billed in, agreeing a plan in it — do
//! the check and the write in one transaction ([`db::atomically`]), for the
//! reason `billing.rs` gives: a check that another request can overtake is
//! not a check.
//!
//! A plan begins and ends on a **day** of the business's calendar, because
//! that is how it is charged ([`crate::plans`]). A caller names the day; two
//! instants are still taken from one that has them, and the days they fall
//! on count whole.

use nocturne_app::{App, AppError, AppResult, inventory, util};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::billing::{ChargeInput, counted};
use crate::calendar::{Calendar, day_text, parse_day};
use crate::charges;
use crate::db;
use crate::model::{
    Customer, CustomerState, Link, NextCharge, Period, Promise, Service, Settings, Subscription,
    SubscriptionState, Tariff, Unit, agreed_price, megabits, period_price, upload,
};
use crate::money::{Currency, Money};
use crate::plans::{self, Closing};

// ----------------------------------------------------------------- customers

/// Everything about a customer a caller may set. Absent fields are left as
/// they are on an update; `state` is deliberately not one of them — it goes
/// through `isp.customer.state`, so that the reason is recorded with it.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CustomerInput {
    pub id: Option<String>,
    pub code: Option<String>,
    pub name: Option<String>,
    /// Required when creating; changing it afterwards is refused while the
    /// customer has a ledger.
    pub currency: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub address: Option<String>,
    pub site: Option<String>,
    /// An inventory device id; it must exist.
    pub device_id: Option<String>,
    pub interface: Option<String>,
    pub tower: Option<String>,
    pub location: Option<String>,
    pub tags: Option<Vec<String>>,
    pub notes: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct SavedCustomer {
    pub customer: Customer,
    pub created: bool,
    /// Things worth telling the person who saved it, that are not errors.
    pub warnings: Vec<String>,
}

fn trimmed(value: Option<String>) -> Option<String> {
    value.map(|text| text.trim().to_string())
}

/// A count out of the database, for a sentence.
fn whole(count: u64) -> usize {
    usize::try_from(count).unwrap_or(usize::MAX)
}

/// `None` for an empty string: "no interface" and "the interface called ''"
/// are different things, and only one of them is real.
fn optional(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

pub fn save_customer(app: &App, mut input: CustomerInput) -> AppResult<SavedCustomer> {
    // The inventory is read through the app, which takes the store's lock, so
    // it is asked before the transaction below rather than inside it.
    // `Some(None)` is a caller clearing the device.
    let device: Option<Option<String>> = match trimmed(input.device_id.take()) {
        Some(device_id) => Some(match optional(&device_id) {
            // A customer hung off a device that is not in the inventory
            // would silently have no usage figure for ever.
            Some(id) => Some(inventory::get(app, &id)?.id),
            None => None,
        }),
        None => None,
    };
    db::atomically(app.store(), |conn| {
        let now = util::now_ms();
        let mut warnings: Vec<String> = Vec::new();
        let existing = match &input.id {
            Some(id) if !id.trim().is_empty() => Some(db::require_customer(conn, id.trim())?),
            _ => None,
        };
        let created = existing.is_none();
        let mut customer = existing.clone().unwrap_or_else(|| Customer {
            id: util::new_id(),
            created_at: now,
            ..Customer::default()
        });

        if let Some(name) = trimmed(input.name) {
            if name.is_empty() {
                return Err(AppError::invalid("a customer needs a name"));
            }
            customer.name = name;
        }
        if customer.name.trim().is_empty() {
            return Err(AppError::invalid("a customer needs a name"));
        }

        match (trimmed(input.currency), &existing) {
            (Some(code), None) => customer.currency = Currency::of(&code)?,
            (Some(code), Some(before)) => {
                let wanted = Currency::of(&code)?;
                if wanted != before.currency {
                    let invoices = db::count_invoices(conn, &before.id)?;
                    let payments = db::count_payments(conn, &before.id)?;
                    // A credit note is as much a part of their books as an
                    // invoice: a numbered document, in the old currency.
                    let credits = db::count_credits(conn, &before.id)?;
                    if invoices > 0 || payments > 0 || credits > 0 {
                        return Err(AppError::conflict(format!(
                            "{} is billed in {} and has {}, {} and {} in it. Changing the \
                             currency now would leave a ledger in two currencies with nothing \
                             saying which figure was which. Cancel this account and open a new \
                             one instead.",
                            before.name,
                            before.currency,
                            counted(whole(invoices), "invoice"),
                            counted(whole(payments), "payment"),
                            counted(whole(credits), "credit note")
                        )));
                    }
                    // Ended ones count too. A plan is invoiced in the currency
                    // it was agreed in, so with the customer's currency moved
                    // from under it every draft would leave it out — for an
                    // ended plan, the part of it nobody has billed yet.
                    let subscriptions = db::count_subscriptions(conn, &before.id)?;
                    if subscriptions > 0 {
                        return Err(AppError::conflict(format!(
                            "{} has {} agreed in {}, and a plan is invoiced in the currency it \
                             was agreed in: with the customer billed in {wanted} instead, every \
                             billing run would leave them out. Nothing has been billed, so this \
                             customer can be deleted and the account created again in {wanted}; \
                             or cancel it and open a new one, if what was agreed in {} still has \
                             to be invoiced.",
                            before.name,
                            counted(whole(subscriptions), "subscription"),
                            before.currency,
                            before.currency
                        )));
                    }
                    if !customer.to_charge(&[]).is_empty() {
                        return Err(AppError::conflict(format!(
                            "{} has a charge in {} waiting for their next bill, which will be in \
                             {wanted} then. Take it off first, and add it again at its price in \
                             {wanted}.",
                            before.name, before.currency
                        )));
                    }
                    customer.currency = wanted;
                }
            }
            (None, None) => {
                return Err(AppError::invalid(format!(
                    "say which currency this customer is billed in: nothing here guesses one. \
                     Accepted: {}",
                    crate::money::CURRENCIES
                        .iter()
                        .map(|known| known.code)
                        .collect::<Vec<_>>()
                        .join(", ")
                )));
            }
            (None, Some(_)) => {}
        }

        if let Some(code) = trimmed(input.code) {
            if !code.is_empty()
                && let Some(other) = db::customer_by_code(conn, &code)?
                && other != customer.id
            {
                return Err(AppError::conflict(format!(
                    "account code “{code}” already belongs to another customer"
                )));
            }
            customer.code = code;
        }
        if let Some(phone) = trimmed(input.phone) {
            customer.contact.phone = phone;
        }
        if let Some(email) = trimmed(input.email) {
            customer.contact.email = email;
        }
        if let Some(address) = trimmed(input.address) {
            customer.contact.address = address;
        }
        if let Some(site) = trimmed(input.site) {
            customer.site = site;
        }
        if let Some(tags) = input.tags {
            customer.tags = tags
                .into_iter()
                .map(|tag| tag.trim().to_string())
                .filter(|tag| !tag.is_empty())
                .collect();
        }
        if let Some(notes) = input.notes {
            customer.notes = notes;
        }

        let mut service = Service {
            ..customer.service.clone()
        };
        if let Some(device_id) = device {
            service.device_id = device_id;
        }
        if let Some(interface) = trimmed(input.interface) {
            service.interface = optional(&interface);
        }
        if let Some(tower) = trimmed(input.tower) {
            service.tower = optional(&tower);
        }
        if let Some(location) = input.location {
            service.location = location.trim().to_string();
        }
        if service.interface.is_some() && service.device_id.is_none() {
            warnings.push(
                "an interface is recorded but no device, so there is nothing to measure this \
                 customer's usage on"
                    .to_string(),
            );
        }
        if service.device_id.is_some() && service.interface.is_none() {
            warnings.push(
                "a device is recorded but no interface, so this customer has no usage figure until \
                 one is"
                    .to_string(),
            );
        }
        customer.service = service;
        customer.updated_at = now;
        db::put_customer(conn, &customer)?;
        Ok(SavedCustomer {
            customer,
            created,
            warnings,
        })
    })
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StateInput {
    pub id: String,
    pub state: String,
    #[serde(default)]
    pub reason: String,
    /// The last day they had the service, `2025-12-20`, when the account is
    /// cancelled: today unless another is named.
    #[serde(default)]
    pub last_day: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct StateChange {
    pub customer: Customer,
    pub was: CustomerState,
    /// The plans that ended with a cancelled account, each with what of it is
    /// still to be billed. Empty for any other change.
    pub ended: Vec<Closing>,
    /// Always false, and here to be read: nothing in this crate configures a
    /// device, so suspending a customer changes a record and nothing else.
    pub device_changed: bool,
    pub note: String,
}

/// What a change of an account's state did not do, for whoever made it. The
/// book and the port are two things: one is changed here and the other by a
/// person on the router, and each state leaves a different thing to go and
/// look at. `idle`: the account is open again and none of its plans is.
fn state_note(state: CustomerState, ended: usize, idle: bool) -> String {
    let after = match state {
        CustomerState::Active => {
            "If their port was shut on the router it is still shut: opening it is a change \
             somebody makes there."
        }
        CustomerState::Suspended => {
            "The service goes on until somebody makes the change on the router. Their plans go on \
             too, and a billing run leaves them out by name until they are ticked."
        }
        CustomerState::Cancelled => {
            "Their port may still be open: shutting it is a change somebody makes on the router."
        }
    };
    let plans = if ended > 0 {
        format!(" {} ended with the account.", counted(ended, "plan"))
    } else if idle {
        " The plans that ended with the account stay ended, so nothing is billed: take back the \
         end of the one that goes on, or sell them a plan again."
            .to_string()
    } else {
        String::new()
    };
    format!(
        "this records a decision about the account; nothing was sent to a device. {after}{plans}"
    )
}

/// Set an account active, suspended or cancelled.
///
/// Cancelling ends the plans that are still running, on the last day the
/// customer had the service. An account that is closed while its plans run on
/// has no last day anywhere, and a billing run would then have to choose
/// between charging somebody who left and forgetting the days they were here.
///
/// Why the account changed state is not stored on the customer: it belongs in
/// the audit trail with the person and the moment, which is where the caller
/// puts it.
pub fn set_customer_state(
    app: &App,
    settings: &Settings,
    input: &StateInput,
) -> AppResult<StateChange> {
    let business = Calendar::of(settings)?;
    let state = CustomerState::of(&input.state)?;
    let named = input.last_day.as_deref().map(parse_day).transpose()?;
    if named.is_some() && state != CustomerState::Cancelled {
        return Err(AppError::invalid(
            "a last day goes with cancelling an account. A plan is ended with a last day of its \
             own while the account goes on.",
        ));
    }
    // One transaction, so that a save of the same customer that read its
    // copy a moment earlier cannot write the old state back over this one.
    db::atomically(app.store(), |conn| {
        let now = util::now_ms();
        let today = business.day(now);
        let mut customer = db::require_customer(conn, &input.id)?;
        let was = customer.state;
        let mut ended = Vec::new();
        if state == CustomerState::Cancelled {
            let last_day = named.unwrap_or(today);
            if last_day > today {
                return Err(AppError::invalid(format!(
                    "{} is a day that has not come. End the plan with that last day, which bills \
                     it to then, and cancel the account when they have gone.",
                    day_text(last_day)
                )));
            }
            ended = end_with_the_account(conn, &business, &customer.id, last_day, now)?;
        }
        let idle = was == CustomerState::Cancelled && state == CustomerState::Active && {
            let (plans, _) = plans::books(conn, &customer.id)?;
            !plans.is_empty()
                && plans
                    .iter()
                    .all(|plan| plan.state == SubscriptionState::Ended)
        };
        customer.state = state;
        if was != state {
            customer.state_since = Some(now);
        }
        customer.updated_at = now;
        db::put_customer(conn, &customer)?;
        Ok(StateChange {
            customer,
            was,
            device_changed: false,
            note: state_note(state, ended.len(), idle),
            ended,
        })
    })
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PromiseInput {
    pub id: String,
    /// The day they said they would pay, `2026-01-08`. None takes the promise
    /// off.
    #[serde(default)]
    pub day: Option<String>,
    #[serde(default)]
    pub note: String,
}

/// Write down the day a customer said they would pay, in place of any they
/// said before.
pub fn promise(app: &App, settings: &Settings, input: &PromiseInput) -> AppResult<Customer> {
    let business = Calendar::of(settings)?;
    let day = input
        .day
        .as_deref()
        .map(str::trim)
        .filter(|day| !day.is_empty())
        .map(parse_day)
        .transpose()?;
    db::atomically(app.store(), |conn| {
        let now = util::now_ms();
        let mut customer = db::require_customer(conn, input.id.trim())?;
        customer.promise = match day {
            None => None,
            Some(day) if day < business.day(now) => {
                return Err(AppError::invalid(format!(
                    "{} is over. A promise is for a day to come, or for today",
                    day_text(day)
                )));
            }
            Some(day) => Some(Promise {
                day: day_text(day),
                note: input.note.trim().to_string(),
                made_at: now,
            }),
        };
        customer.updated_at = now;
        db::put_customer(conn, &customer)?;
        Ok(customer)
    })
}

/// End every plan of a customer that has not ended, on this day. One that was
/// to begin after it is taken back.
fn end_with_the_account(
    conn: &Connection,
    business: &Calendar,
    customer_id: &str,
    last_day: i64,
    now: i64,
) -> AppResult<Vec<Closing>> {
    let (subscriptions, bills) = plans::books(conn, customer_id)?;
    let all = plans::plans(&subscriptions, &bills, business);
    let after = |subscription: &Subscription| {
        let days = subscription.days(business);
        !days.is_empty() && days.end > last_day + 1
    };
    let mut changed: Vec<String> = Vec::new();
    for subscription in &subscriptions {
        // One that was to end by then anyway keeps the day it has.
        if !after(subscription) {
            continue;
        }
        // It is the plan that runs or does not, and not this set of its
        // terms: terms that were amended on the 11th have ended, and when the
        // customer left on the 5th they had a last day that is five days too
        // late. A plan somebody ended before is not this account's doing.
        let runs = all
            .iter()
            .find(|plan| plan.is_made_of(&subscription.id))
            .is_some_and(|plan| {
                subscriptions.iter().any(|terms| {
                    terms.state == SubscriptionState::Active
                        && plan.is_made_of(&terms.id)
                        && after(terms)
                })
            });
        if !runs {
            continue;
        }
        let days = subscription.days(business);
        let ended_at = if days.first > last_day {
            subscription.started_at
        } else {
            end_of(subscription, business, last_day, now)
        };
        db::put_subscription(
            conn,
            &Subscription {
                state: SubscriptionState::Ended,
                ended_at: Some(ended_at),
                end_reason: "the account was cancelled".to_string(),
                updated_at: now,
                ..subscription.clone()
            },
        )?;
        changed.push(subscription.id.clone());
    }
    let (subscriptions, bills) = plans::books(conn, customer_id)?;
    plans::plans(&subscriptions, &bills, business)
        .iter()
        .filter(|plan| changed.iter().any(|id| plan.is_made_of(id)))
        .map(|plan| plan.closing(business, business.day(now)))
        .collect()
}

#[derive(Debug, Serialize)]
pub struct DeletedCustomer {
    pub deleted: bool,
    pub name: String,
}

/// Delete a customer who has no ledger at all. One invoice, payment or
/// credit note — void ones included, because they are still documents — and
/// this is refused: their books outlive the account.
///
/// The count and the delete are one transaction, so an invoice being drafted
/// for them at the same moment either lands first and stops this, or finds
/// them gone.
pub fn delete_customer(app: &App, id: &str) -> AppResult<DeletedCustomer> {
    db::atomically(app.store(), |conn| {
        let customer = db::require_customer(conn, id)?;
        let invoices = db::count_invoices(conn, id)?;
        let payments = db::count_payments(conn, id)?;
        let credits = db::count_credits(conn, id)?;
        let deposits = db::count_deposits(conn, id)?;
        if invoices > 0 || payments > 0 || credits > 0 || deposits > 0 {
            return Err(AppError::conflict(format!(
                "{} has {}, {} and {}{}, and deleting a customer does not delete their ledger — \
                 somebody will ask about them. An account can be cancelled instead: its \
                 invoices, payments and credit notes stay.",
                customer.name,
                counted(whole(invoices), "invoice"),
                counted(whole(payments), "payment"),
                counted(whole(credits), "credit note"),
                if deposits > 0 {
                    format!(", and {} beside them", counted(whole(deposits), "deposit"))
                } else {
                    String::new()
                }
            )));
        }
        // Nothing charged for these, so there is nothing for them to be the
        // provenance of; leaving them would point at a customer who is gone.
        db::delete_subscriptions_of(conn, id)?;
        let deleted = db::delete_customer(conn, id)?;
        Ok(DeletedCustomer {
            deleted,
            name: customer.name,
        })
    })
}

// ------------------------------------------------------------------- tariffs

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TariffInput {
    pub id: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub mbit: Option<i64>,
    /// The speed the other way, where it is another one; `0` is the same both
    /// ways.
    pub upload_mbit: Option<i64>,
    /// `per_mbit` or `flat`.
    pub unit: Option<String>,
    /// Per megabit for `per_mbit`, the whole plan for `flat`.
    pub price: Option<Money>,
    /// `monthly`, `quarterly` or `yearly`.
    pub period: Option<String>,
}

/// A tariff with the figure one period of it costs worked out.
#[derive(Debug, Serialize)]
pub struct TariffRow {
    #[serde(flatten)]
    pub tariff: Tariff,
    /// `price × mbit` for a per-megabit tariff, `price` for a flat one.
    pub period_price: Money,
    /// How many subscriptions were agreed on these terms, and how many of
    /// those are still running. A subscription keeps its own copy of the
    /// figures, so changing this tariff will not move them.
    pub subscriptions: u32,
    pub active_subscriptions: u32,
}

pub fn tariff_rows(app: &App) -> AppResult<Vec<TariffRow>> {
    let store = app.store();
    let mut rows = Vec::new();
    for tariff in store.list::<Tariff>(db::TARIFFS)? {
        let all = db::subscriptions(
            store,
            &db::SubscriptionQuery {
                tariff_id: Some(tariff.id.clone()),
                ..db::SubscriptionQuery::default()
            },
        )?;
        let active = all
            .iter()
            .filter(|subscription| subscription.state == SubscriptionState::Active)
            .count();
        rows.push(TariffRow {
            period_price: period_price(tariff.unit, tariff.price, tariff.mbit)?,
            subscriptions: u32::try_from(all.len()).unwrap_or(u32::MAX),
            active_subscriptions: u32::try_from(active).unwrap_or(u32::MAX),
            tariff,
        });
    }
    rows.sort_by_key(|row| row.tariff.name.to_lowercase());
    Ok(rows)
}

#[derive(Debug, Serialize)]
pub struct SavedTariff {
    pub tariff: Tariff,
    pub period_price: Money,
    pub created: bool,
    /// How many running subscriptions keep their own copy of the old figures
    /// and are therefore untouched by this save.
    pub subscriptions_unaffected: u32,
}

pub fn save_tariff(app: &App, input: TariffInput) -> AppResult<SavedTariff> {
    let store = app.store();
    let now = util::now_ms();
    let existing = match &input.id {
        Some(id) if !id.trim().is_empty() => {
            Some(store.require::<Tariff>(db::TARIFFS, id.trim(), "tariff")?)
        }
        _ => None,
    };
    let created = existing.is_none();
    let mut tariff = existing.unwrap_or_else(|| Tariff {
        id: util::new_id(),
        created_at: now,
        ..Tariff::default()
    });
    if let Some(name) = trimmed(input.name) {
        if name.is_empty() {
            return Err(AppError::invalid("a tariff needs a name"));
        }
        if let Some(other) = store.named(db::TARIFFS, &name)?
            && other != tariff.id
        {
            return Err(AppError::conflict(format!(
                "there is already a tariff called “{name}”"
            )));
        }
        tariff.name = name;
    }
    if tariff.name.trim().is_empty() {
        return Err(AppError::invalid("a tariff needs a name"));
    }
    if let Some(description) = input.description {
        tariff.description = description;
    }
    if let Some(mbit) = input.mbit {
        tariff.mbit = mbit;
    }
    tariff.upload_mbit = upload(input.upload_mbit.or(tariff.upload_mbit), tariff.mbit)?;
    if let Some(unit) = &input.unit {
        tariff.unit = Unit::of(unit)?;
    }
    if let Some(price) = input.price {
        tariff.price = price;
    }
    if let Some(period) = &input.period {
        tariff.period = Period::of(period)?;
    }
    if tariff.mbit <= 0 {
        return Err(AppError::invalid(
            "a tariff sells a number of megabits: say how many",
        ));
    }
    if tariff.price.is_negative() {
        return Err(AppError::invalid("a tariff's price cannot be negative"));
    }
    let period_price = agreed_price(tariff.unit, tariff.price, tariff.mbit)?;
    tariff.updated_at = now;
    store.put(db::TARIFFS, &tariff.id, &tariff)?;
    let unaffected = db::subscriptions(
        store,
        &db::SubscriptionQuery {
            tariff_id: Some(tariff.id.clone()),
            state: Some("active".to_string()),
            ..db::SubscriptionQuery::default()
        },
    )?
    .len();
    Ok(SavedTariff {
        tariff,
        period_price,
        created,
        subscriptions_unaffected: u32::try_from(unaffected).unwrap_or(u32::MAX),
    })
}

pub fn delete_tariff(app: &App, id: &str) -> AppResult<(bool, String)> {
    let store = app.store();
    let tariff = store.require::<Tariff>(db::TARIFFS, id, "tariff")?;
    let active = db::subscriptions(
        store,
        &db::SubscriptionQuery {
            tariff_id: Some(id.to_string()),
            state: Some("active".to_string()),
            ..db::SubscriptionQuery::default()
        },
    )?;
    if !active.is_empty() {
        return Err(AppError::conflict(format!(
            "{} running on “{}” right now. End their subscriptions first, or move them to \
             another tariff — the figures they were agreed at are their own copies and will \
             survive this either way.",
            if active.len() == 1 {
                "1 plan is".to_string()
            } else {
                format!("{} plans are", active.len())
            },
            tariff.name
        )));
    }
    Ok((store.delete(db::TARIFFS, id)?, tariff.name))
}

// ------------------------------------------------------------- subscriptions

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SubscriptionInput {
    pub customer_id: Option<String>,
    pub tariff_id: Option<String>,
    /// Override the tariff's megabits for this customer.
    pub mbit: Option<i64>,
    /// Override the speed the other way; `0` is the same both ways.
    pub upload_mbit: Option<i64>,
    /// Override the tariff's unit price (a negotiated figure).
    pub price: Option<Money>,
    /// Override the tariff's pricing unit.
    pub unit: Option<String>,
    /// Override the tariff's billing period.
    pub period: Option<String>,
    /// Its first day, `2025-12-25`, charged whole; today by default.
    pub first_day: Option<String>,
    /// The same as a moment, for a caller that has one. One or the other.
    pub started_at: Option<i64>,
    pub note: Option<String>,
    /// What is charged once with it, on the next bill: an installation, a
    /// router ([`crate::charges`]).
    pub charges: Vec<ChargeInput>,
}

#[derive(Debug, Serialize)]
pub struct SavedSubscription {
    pub subscription: Subscription,
    /// The subscription this one replaced, when terms were amended.
    pub ended: Option<Subscription>,
    /// What was agreed with it and waits for the next bill.
    pub charges: Vec<NextCharge>,
    pub note: String,
    /// Things worth telling the person who agreed it, that are not errors.
    pub warnings: Vec<String>,
}

fn named_twice() -> AppError {
    AppError::invalid("name the day once: by its date or as a moment, and not as both")
}

/// Put a customer on a tariff, copying the agreed figures into the
/// subscription. Nothing afterwards reads the tariff to work them out again.
pub fn create_subscription(
    app: &App,
    settings: &Settings,
    input: SubscriptionInput,
) -> AppResult<SavedSubscription> {
    let store = app.store();
    let now = util::now_ms();
    let business = Calendar::of(settings)?;
    let customer_id = input
        .customer_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| AppError::invalid("say which customer this subscription is for"))?;
    let tariff_id = input
        .tariff_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| AppError::invalid("say which tariff they are on"))?;
    let started_at = match (&input.first_day, input.started_at) {
        (Some(_), Some(_)) => return Err(named_twice()),
        (Some(day), None) => business.first_moment_of(parse_day(day)?),
        (None, at) => at.unwrap_or(now),
    };
    // A tariff is a document in the core's collection, read through the
    // store, so it is fetched before the transaction rather than inside it.
    // The subscription takes a copy of its figures either way.
    let tariff = store.require::<Tariff>(db::TARIFFS, tariff_id, "tariff")?;

    let unit = match &input.unit {
        Some(unit) => Unit::of(unit)?,
        None => tariff.unit,
    };
    let period = match &input.period {
        Some(period) => Period::of(period)?,
        None => tariff.period,
    };
    let mbit = input.mbit.unwrap_or(tariff.mbit);
    if mbit <= 0 {
        return Err(AppError::invalid(
            "a subscription is for a number of megabits: say how many",
        ));
    }
    let upload_mbit = upload(input.upload_mbit.or(tariff.upload_mbit), mbit)?;
    let unit_price = input.price.unwrap_or(tariff.price);
    if unit_price.is_negative() {
        return Err(AppError::invalid("an agreed price cannot be negative"));
    }
    let price = agreed_price(unit, unit_price, mbit)?;

    // The customer's currency is checked in the transaction that writes the
    // subscription: a currency change is refused once a plan exists, and the
    // two would otherwise each pass the other's check.
    let (subscription, charges, warnings) = db::atomically(store, |conn| {
        let mut customer = db::require_customer(conn, customer_id)?;
        if customer.state == CustomerState::Cancelled {
            return Err(AppError::conflict(format!(
                "{} is cancelled; reactivate the account before selling them a plan",
                customer.name
            )));
        }
        in_the_customers_currency(&customer, unit_price)?;
        let subscription = Subscription {
            id: util::new_id(),
            customer_id: customer.id.clone(),
            tariff_id: tariff.id.clone(),
            tariff_name: tariff.name.clone(),
            mbit,
            upload_mbit,
            unit,
            unit_price,
            price,
            period,
            started_at,
            ended_at: None,
            end_reason: String::new(),
            state: SubscriptionState::Active,
            utc_offset_minutes: Some(business.offset_minutes()),
            amends: None,
            note: input.note.clone().unwrap_or_default(),
            created_at: now,
            updated_at: now,
        };
        db::put_subscription(conn, &subscription)?;
        let charges = input
            .charges
            .iter()
            .map(|charge| charges::agree(&mut customer, charge, now))
            .collect::<AppResult<Vec<_>>>()?;
        if !charges.is_empty() {
            db::put_customer(conn, &customer)?;
        }
        let warnings = sold_warnings(conn, &business, &subscription)?;
        Ok((subscription, charges, warnings))
    })?;
    Ok(SavedSubscription {
        subscription,
        ended: None,
        charges,
        note: format!(
            "the agreed megabits and price are this subscription's own copy; changing the tariff \
             “{}” later will not move them",
            tariff.name
        ),
        warnings,
    })
}

fn in_the_customers_currency(customer: &Customer, price: Money) -> AppResult<()> {
    if price.currency == customer.currency {
        return Ok(());
    }
    Err(AppError::invalid(format!(
        "{} is billed in {} and this price is in {}. Nothing here converts between them: price \
         the plan in the customer's currency, or bill the customer in the price's.",
        customer.name, customer.currency, price.currency
    )))
}

/// What is worth saying about the first day of a plan that was just sold.
fn sold_warnings(
    conn: &Connection,
    business: &Calendar,
    sold: &Subscription,
) -> AppResult<Vec<String>> {
    let (subscriptions, bills) = plans::books(conn, &sold.customer_id)?;
    let all = plans::plans(&subscriptions, &bills, business);
    let first = sold.days(business).first;
    let mut warnings = Vec::new();
    for plan in &all {
        if plan.is_made_of(&sold.id) {
            if let Some(from) = plan.unbilled_from(business).filter(|from| *from > first) {
                warnings.push(format!(
                    "It began on {}, before the month it is entered in, so its bills are proposed \
                     from {} on: what came before is taken to have been billed already. Draft an \
                     invoice for those days by their dates if it was not.",
                    day_text(first),
                    day_text(from)
                ));
            }
        } else if plan.end() == Some(first + 1) {
            warnings.push(format!(
                "{} is the last day of {} and the first of {}, and both charge for it. To move \
                 somebody from one plan to another without charging a day twice, amend the plan \
                 they are on.",
                day_text(first),
                plan.last().tariff_name,
                sold.tariff_name
            ));
        }
    }
    Ok(warnings)
}

/// The moment terms end when this is their last day.
///
/// Today is over for them as soon as somebody says so: the day still counts
/// whole, and the megabits are free and the tariff can be put away at once.
/// Any other day ends when it is over.
fn end_of(terms: &Subscription, business: &Calendar, last_day: i64, now: i64) -> i64 {
    let calendar = terms.calendar(business);
    if calendar.day(now) == last_day
        && now > calendar.first_moment_of(last_day)
        && now > terms.started_at
    {
        now
    } else {
        calendar.first_moment_of(last_day + 1)
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EndInput {
    pub id: String,
    /// The last day it is charged for, `2025-12-20`; today by default. It may
    /// be a day still to come, and the plan goes on until then.
    #[serde(default)]
    pub last_day: Option<String>,
    /// The same as a moment, for a caller that has one. The moment a plan
    /// began takes back a plan that never ran.
    #[serde(default)]
    pub ended_at: Option<i64>,
    #[serde(default)]
    pub reason: String,
    /// Take its end back: the plan goes on as if none had been recorded.
    #[serde(default)]
    pub undo: bool,
}

#[derive(Debug, Serialize)]
pub struct EndedSubscription {
    #[serde(flatten)]
    pub subscription: Subscription,
    /// What of the plan is still to be billed, and what was billed beyond its
    /// last day.
    pub closing: Closing,
    /// Terms that were to follow these and now never will.
    pub taken_back: Vec<Subscription>,
    /// Days between the terms whose end was taken back and the ones before
    /// them, which are on no terms and would be charged to nobody.
    pub between: Option<Between>,
    pub warnings: Vec<String>,
}

/// Days of a plan that none of its terms have, and the terms that had them
/// until an account was closed from before an amendment.
#[derive(Debug, Serialize)]
pub struct Between {
    /// The earlier terms. Taking back their end as well gives them these
    /// days.
    pub subscription_id: String,
    pub tariff_name: String,
    pub first_day: String,
    pub last_day: String,
    pub days: i64,
}

/// The terms that were amended by these, and by what those amended, as far
/// back as it goes. Counted out, so that a circle in damaged data ends.
fn terms_before<'a>(
    subscriptions: &'a [Subscription],
    terms: &Subscription,
) -> Vec<&'a Subscription> {
    let mut found: Vec<&Subscription> = Vec::new();
    let mut amends = terms.amends.as_ref();
    while let Some(before) = subscriptions.iter().find(|known| Some(&known.id) == amends) {
        if before.id == terms.id || found.iter().any(|known| known.id == before.id) {
            break;
        }
        found.push(before);
        amends = before.amends.as_ref();
    }
    found
}

/// The days that lie between these terms and the ones before them.
fn between(
    subscriptions: &[Subscription],
    terms: &Subscription,
    business: &Calendar,
) -> Option<Between> {
    let first = terms.days(business).first;
    // Terms that were replaced on their very first day have no days to give.
    let (before, ended) = terms_before(subscriptions, terms)
        .into_iter()
        .map(|before| (before, before.days(business)))
        .find(|(_, days)| days.first < first)?;
    (ended.end < first).then(|| Between {
        subscription_id: before.id.clone(),
        tariff_name: before.tariff_name.clone(),
        first_day: day_text(ended.end),
        last_day: day_text(first - 1),
        days: first - ended.end,
    })
}

/// Terms that never had a day: they end where they would have begun.
fn taken_back(terms: &Subscription, reason: &str, now: i64) -> Subscription {
    Subscription {
        state: SubscriptionState::Ended,
        ended_at: Some(terms.started_at),
        end_reason: reason.to_string(),
        updated_at: now,
        ..terms.clone()
    }
}

pub fn end_subscription(
    app: &App,
    settings: &Settings,
    input: &EndInput,
) -> AppResult<EndedSubscription> {
    let business = Calendar::of(settings)?;
    if input.last_day.is_some() && input.ended_at.is_some() {
        return Err(named_twice());
    }
    if input.undo && (input.last_day.is_some() || input.ended_at.is_some()) {
        return Err(AppError::invalid(
            "a plan's end is either taken back or set to a day: ask for one of the two",
        ));
    }
    db::atomically(app.store(), |conn| {
        let now = util::now_ms();
        let terms = db::require_subscription(conn, &input.id)?;
        let (subscriptions, bills) = plans::books(conn, &terms.customer_id)?;
        let all = plans::plans(&subscriptions, &bills, &business);
        let later: Vec<(Subscription, i64)> = all
            .iter()
            .find(|plan| plan.is_made_of(&terms.id))
            .map(|plan| plan.terms_after(&terms, &business))
            .unwrap_or_default()
            .iter()
            .map(|(later, days)| ((*later).clone(), days.first))
            .collect();
        let (after, follow_until) = if input.undo {
            let after = continued(conn, &business, &subscriptions, &terms, &later, now)?;
            // Terms that only get back the days before the next ones are
            // still followed by those.
            let follow_until = if after.ended_at.is_some() {
                i64::MAX
            } else {
                i64::MIN
            };
            (after, follow_until)
        } else {
            let after = ended(&business, &terms, &later, input, now)?;
            let last = after.days(&business).last();
            (after, last)
        };
        db::put_subscription(conn, &after)?;
        let mut taken = Vec::new();
        for (later, first) in &later {
            // The new terms of a plan that ends before they begin have
            // nothing to be terms of. Left as they were, somebody who left
            // on the 20th would be billed again from the 1st.
            if *first > follow_until {
                let reason = if input.undo {
                    "the plan went on as it was before these terms began"
                } else {
                    "the plan ended before these terms began"
                };
                let later = taken_back(later, reason, now);
                db::put_subscription(conn, &later)?;
                taken.push(later);
            }
        }
        let (subscriptions, bills) = plans::books(conn, &terms.customer_id)?;
        let all = plans::plans(&subscriptions, &bills, &business);
        let closing = all
            .iter()
            .find(|plan| plan.is_made_of(&terms.id))
            .ok_or_else(|| AppError::internal("a plan that was just written cannot be read"))?
            .closing(&business, business.day(now))?;
        let mut warnings = Vec::new();
        if input.undo {
            let gone = terms.days(&business);
            for other in &all {
                if !other.is_made_of(&terms.id) && other.days().is_some_and(|on| on.end > gone.end)
                {
                    warnings.push(format!(
                        "{} is on this account as well, and both are charged for from now on",
                        other.last().tariff_name
                    ));
                }
            }
        } else if !after.ran()
            && let Some(before) = subscriptions
                .iter()
                .find(|before| after.amends.as_ref() == Some(&before.id))
            && before.ran()
            && before.ended_at == Some(after.started_at)
        {
            warnings.push(format!(
                "{} still has {} as its last day, which it was given when these terms were agreed. \
                 Take that back if the plan goes on as it was.",
                before.tariff_name,
                day_text(before.days(&business).last())
            ));
        }
        Ok(EndedSubscription {
            between: input
                .undo
                .then(|| between(&subscriptions, &after, &business))
                .flatten(),
            subscription: db::require_subscription(conn, &terms.id)?,
            closing,
            taken_back: taken,
            warnings,
        })
    })
}

/// These terms with the end that was asked for.
fn ended(
    business: &Calendar,
    terms: &Subscription,
    later: &[(Subscription, i64)],
    input: &EndInput,
    now: i64,
) -> AppResult<Subscription> {
    let calendar = terms.calendar(business);
    let first = calendar.day(terms.started_at);
    if terms.state == SubscriptionState::Ended {
        return Err(AppError::conflict(if terms.ran() {
            format!(
                "that plan already ended: {} was its last day. If that is wrong, take its end \
                 back first and end it again.",
                day_text(terms.days(business).last())
            )
        } else {
            "that plan already ended: it was taken back before it began".to_string()
        }));
    }
    let ended_at = match (&input.last_day, input.ended_at) {
        (Some(day), _) => {
            let last_day = parse_day(day)?;
            if last_day < first {
                return Err(AppError::invalid(format!(
                    "a plan cannot end before it began: {} is its first day. One that never ran \
                     is taken back instead, by ending it at the moment it began.",
                    day_text(first)
                )));
            }
            end_of(terms, business, last_day, now)
        }
        // Ending it at its first moment is a plan that never ran, which is a
        // thing that happens. Ending it before that is a plan that covers
        // less than no time, and every later sum over it would be nonsense.
        // A date the caller gave is taken at its word and refused.
        (None, Some(at)) if at < terms.started_at => {
            return Err(AppError::invalid(
                "a plan cannot end before it began. To take back a plan that never ran, end it at \
                 the moment it began.",
            ));
        }
        (None, Some(at)) => at,
        // With no date given it ends now — unless it has not begun yet. A
        // plan sold to start on the first of next month and taken back today
        // never ran, and "now" would end it before it started; it ends where
        // it would have begun.
        (None, None) => now.max(terms.started_at),
    };
    let after = Subscription {
        state: SubscriptionState::Ended,
        ended_at: Some(ended_at),
        end_reason: input.reason.trim().to_string(),
        updated_at: now,
        ..terms.clone()
    };
    if after.ran()
        && let Some((next, from)) = later.first()
        && after.days(business).last() >= *from
    {
        return Err(AppError::conflict(format!(
            "{} takes the place of these terms on {}: end that instead, or name a last day before \
             it",
            next.tariff_name,
            day_text(*from)
        )));
    }
    Ok(after)
}

/// These terms with no end again, when nothing has taken their place.
fn continued(
    conn: &Connection,
    business: &Calendar,
    subscriptions: &[Subscription],
    terms: &Subscription,
    later: &[(Subscription, i64)],
    now: i64,
) -> AppResult<Subscription> {
    if terms.ended_at.is_none() {
        return Err(AppError::conflict(
            "that plan has no last day, so there is none to take back",
        ));
    }
    let customer = db::require_customer(conn, &terms.customer_id)?;
    if customer.state == CustomerState::Cancelled {
        return Err(AppError::conflict(format!(
            "{} is cancelled; reactivate the account before letting a plan of theirs go on",
            customer.name
        )));
    }
    // An amendment that was taken back, and whose old terms then went on:
    // both would be in force from the day it was to begin.
    if let Some(before) = terms_before(subscriptions, terms)
        .into_iter()
        .find(|before| before.ended_at.is_none_or(|ended| ended > terms.started_at))
    {
        return Err(AppError::conflict(format!(
            "{} went on in place of these terms: amend it again instead",
            before.tariff_name
        )));
    }
    // An account that was closed from before an amendment, and the amendment
    // was let go on since: these terms have their days again up to it.
    if let Some((next, first)) = later.first()
        && terms.days(business).end < *first
    {
        return Ok(Subscription {
            ended_at: Some(next.started_at),
            end_reason: String::new(),
            updated_at: now,
            ..terms.clone()
        });
    }
    if let Some((next, from)) = later.iter().find(|(_, first)| *first <= business.day(now)) {
        return Err(AppError::conflict(format!(
            "{} took the place of these terms on {}, and that is the plan now: amend it to change \
             what they pay",
            next.tariff_name,
            day_text(*from)
        )));
    }
    Ok(Subscription {
        state: SubscriptionState::Active,
        ended_at: None,
        end_reason: String::new(),
        updated_at: now,
        ..terms.clone()
    })
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AmendInput {
    pub id: String,
    /// Move them to this tariff: its name, megabits, price, unit and period
    /// become theirs, except for what is given here as well.
    #[serde(default)]
    pub tariff_id: Option<String>,
    #[serde(default)]
    pub mbit: Option<i64>,
    /// The speed the other way; `0` is the same both ways.
    #[serde(default)]
    pub upload_mbit: Option<i64>,
    #[serde(default)]
    pub price: Option<Money>,
    #[serde(default)]
    pub unit: Option<String>,
    #[serde(default)]
    pub period: Option<String>,
    /// The first day of the new terms, `2026-01-01`; today by default. The
    /// day counts at the new terms, and the one before it is the last of the
    /// old.
    #[serde(default)]
    pub first_day: Option<String>,
    /// The same as a moment, for a caller that has one.
    #[serde(default)]
    pub from_at: Option<i64>,
    #[serde(default)]
    pub note: String,
}

/// Change what a customer pays from a day: the old subscription ends and a
/// new one starts, so last year's invoices still say what they said.
///
/// One transaction: the old terms ending and the new ones starting are one
/// event, and half of it would be a customer with no plan or with two.
pub fn amend_subscription(
    app: &App,
    settings: &Settings,
    input: &AmendInput,
) -> AppResult<SavedSubscription> {
    let store = app.store();
    let business = Calendar::of(settings)?;
    if input.first_day.is_some() && input.from_at.is_some() {
        return Err(named_twice());
    }
    // Read before the transaction, as it is when a plan is sold.
    let tariff = match input.tariff_id.as_deref().map(str::trim) {
        Some(id) if !id.is_empty() => Some(store.require::<Tariff>(db::TARIFFS, id, "tariff")?),
        _ => None,
    };
    db::atomically(store, |conn| {
        let now = util::now_ms();
        let before = db::require_subscription(conn, &input.id)?;
        if before.state == SubscriptionState::Ended {
            return Err(AppError::conflict(
                "that plan has ended; sell a new one rather than amending history",
            ));
        }
        let from = amended_from(&business, &before, input, now)?;
        let customer = db::require_customer(conn, &before.customer_id)?;
        let after = Subscription {
            id: util::new_id(),
            started_at: from,
            // An end that was named before stands: a plan that was to stop
            // on the 31st stops then on its new terms too.
            state: SubscriptionState::Active,
            amends: Some(before.id.clone()),
            note: input.note.trim().to_string(),
            created_at: now,
            updated_at: now,
            ..amended_terms(&before, tariff.as_ref(), input)?
        };
        in_the_customers_currency(&customer, after.unit_price)?;
        let ended = Subscription {
            state: SubscriptionState::Ended,
            ended_at: Some(from),
            end_reason: String::new(),
            updated_at: now,
            ..before
        };
        // What was agreed for a later day in place of the old terms follows
        // these ones now. Left pointing at terms that are over, it would be
        // counted as a plan of its own until its day came, and could be let
        // go on beside the plan it was to change.
        for later in db::subscriptions(
            conn,
            &db::SubscriptionQuery {
                customer_id: Some(after.customer_id.clone()),
                ..db::SubscriptionQuery::default()
            },
        )? {
            if later.amends.as_ref() == Some(&ended.id) && later.started_at > from {
                db::put_subscription(
                    conn,
                    &Subscription {
                        amends: Some(after.id.clone()),
                        updated_at: now,
                        ..later
                    },
                )?;
            }
        }
        db::put_subscription(conn, &ended)?;
        db::put_subscription(conn, &after)?;
        let warnings = billed_at_the_old_terms(conn, &business, &after)?;
        Ok(SavedSubscription {
            subscription: db::require_subscription(conn, &after.id)?,
            ended: Some(db::require_subscription(conn, &ended.id)?),
            charges: Vec::new(),
            note: "the old terms ended rather than being overwritten: invoices already issued on \
                   them are untouched and still say what they said"
                .to_string(),
            warnings,
        })
    })
}

/// The moment new terms take over.
///
/// The old terms end where the new ones start. Before the old ones began,
/// that would end them before they started and leave two subscriptions
/// claiming the same time; after they end, it would leave days on neither.
fn amended_from(
    business: &Calendar,
    before: &Subscription,
    input: &AmendInput,
    now: i64,
) -> AppResult<i64> {
    let calendar = before.calendar(business);
    let first = calendar.day(before.started_at);
    let from = match (&input.first_day, input.from_at) {
        (Some(day), _) => {
            let day = parse_day(day)?;
            if day == first {
                // From the very start, whatever the hour it was sold at.
                before.started_at
            } else {
                calendar.first_moment_of(day)
            }
        }
        (None, Some(at)) => at,
        // With no date given the new terms start now — or, for a plan that
        // has not begun yet, when it begins: they replace the old terms
        // before anybody was charged on them.
        (None, None) => now.max(before.started_at),
    };
    if from < before.started_at {
        return Err(AppError::invalid(format!(
            "new terms cannot start before the plan they amend did, which was on {}. To correct \
             terms from the very start, amend from that day.",
            day_text(first)
        )));
    }
    if before.ended_at.is_some_and(|ended| from >= ended) {
        return Err(AppError::invalid(format!(
            "these terms end with {}, so new ones cannot start after it",
            day_text(before.days(business).last())
        )));
    }
    Ok(from)
}

/// What was agreed, on the terms asked for: the tariff's when one is named,
/// the plan's own otherwise, and in either case what the caller gave.
fn amended_terms(
    before: &Subscription,
    tariff: Option<&Tariff>,
    input: &AmendInput,
) -> AppResult<Subscription> {
    if tariff.is_none()
        && input.mbit.is_none()
        && input.upload_mbit.is_none()
        && input.price.is_none()
        && input.unit.is_none()
        && input.period.is_none()
    {
        return Err(AppError::invalid(
            "an amendment changes the megabits, the price or both, or moves the customer to \
             another tariff",
        ));
    }
    let base = match tariff {
        Some(tariff) => Subscription {
            tariff_id: tariff.id.clone(),
            tariff_name: tariff.name.clone(),
            mbit: tariff.mbit,
            upload_mbit: tariff.upload_mbit,
            unit: tariff.unit,
            unit_price: tariff.price,
            period: tariff.period,
            ..before.clone()
        },
        None => before.clone(),
    };
    let unit = match &input.unit {
        Some(unit) => Unit::of(unit)?,
        None => base.unit,
    };
    let period = match &input.period {
        Some(period) => Period::of(period)?,
        None => base.period,
    };
    // 1.00 for each megabit and 1.00 for the whole plan are the same figure
    // and two different prices; so are 35,000 a month and 35,000 a year.
    if (unit != base.unit || period != base.period) && input.price.is_none() {
        return Err(AppError::invalid(
            "a plan that is priced another way, or for another period, needs its price said again",
        ));
    }
    let mbit = input.mbit.unwrap_or(base.mbit);
    if mbit <= 0 {
        return Err(AppError::invalid("a subscription needs its megabits"));
    }
    let unit_price = input.price.unwrap_or(base.unit_price);
    // Amended terms are terms: whatever a new subscription may not be
    // agreed at, an existing one may not be amended to.
    if unit_price.is_negative() {
        return Err(AppError::invalid("an agreed price cannot be negative"));
    }
    let after = Subscription {
        mbit,
        upload_mbit: upload(input.upload_mbit.or(base.upload_mbit), mbit)?,
        unit,
        unit_price,
        price: agreed_price(unit, unit_price, mbit)?,
        period,
        ..base
    };
    if after == *before {
        return Err(AppError::invalid(
            "those are the terms this plan is on already, so there is nothing to amend",
        ));
    }
    Ok(after)
}

/// The bills that charge days of the new terms at the old ones. Nothing is
/// done about them here: an issued bill never changes, and the days on it are
/// not charged again.
fn billed_at_the_old_terms(
    conn: &Connection,
    business: &Calendar,
    after: &Subscription,
) -> AppResult<Vec<String>> {
    let (subscriptions, bills) = plans::books(conn, &after.customer_id)?;
    let all = plans::plans(&subscriptions, &bills, business);
    let Some(plan) = all.iter().find(|plan| plan.is_made_of(&after.id)) else {
        return Ok(Vec::new());
    };
    let from = after.days(business);
    let on: Vec<String> = plan
        .billed
        .iter()
        .map(|billed| (billed.days.meet(from), billed.invoice))
        .filter(|(days, _)| !days.is_empty())
        .map(|(days, invoice)| format!("{} on {}", days.text(), invoice.called()))
        .collect();
    Ok(if on.is_empty() {
        Vec::new()
    } else {
        vec![format!(
            "Already billed at the old terms: {}. The new ones are charged for the days after \
             that; to charge them from the day they begin, void that bill and draft it again.",
            on.join(", ")
        )]
    })
}

// --------------------------------------------------------------------- links

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LinkInput {
    pub id: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub device_id: Option<String>,
    pub interface: Option<String>,
    /// The label the customers behind it carry in their service.
    pub tower: Option<String>,
    /// What it can carry. `0` takes a capacity off again: the link then has
    /// no ratio, or falls back to its interface's own speed.
    pub capacity_mbit: Option<i64>,
    /// The wholesale cost of one megabit for one `cost_period`.
    pub cost_per_mbit: Option<Money>,
    /// Take the wholesale cost off the link. A field left out of a save
    /// keeps what is stored, and `null` reads as left out, so neither can
    /// say "there is no cost any more" — and without a way to say it, a
    /// margin goes on subtracting a cost that was removed. No cost is no
    /// margin, which is not the same as a cost of nothing.
    pub clear_cost: bool,
    pub cost_period: Option<String>,
}

pub fn links(app: &App) -> AppResult<Vec<Link>> {
    let mut links = app.store().list::<Link>(db::LINKS)?;
    links.sort_by_key(|link| link.name.to_lowercase());
    Ok(links)
}

pub fn save_link(app: &App, input: LinkInput) -> AppResult<(Link, bool)> {
    let store = app.store();
    let now = util::now_ms();
    let existing = match &input.id {
        Some(id) if !id.trim().is_empty() => {
            Some(store.require::<Link>(db::LINKS, id.trim(), "link")?)
        }
        _ => None,
    };
    let created = existing.is_none();
    let mut link = existing.unwrap_or_else(|| Link {
        id: util::new_id(),
        created_at: now,
        ..Link::default()
    });
    if let Some(name) = trimmed(input.name) {
        if name.is_empty() {
            return Err(AppError::invalid("a link needs a name"));
        }
        if let Some(other) = store.named(db::LINKS, &name)?
            && other != link.id
        {
            return Err(AppError::conflict(format!(
                "there is already a link called “{name}”"
            )));
        }
        link.name = name;
    }
    if link.name.trim().is_empty() {
        return Err(AppError::invalid("a link needs a name"));
    }
    if let Some(description) = input.description {
        link.description = description;
    }
    if let Some(device_id) = trimmed(input.device_id) {
        link.device_id = match optional(&device_id) {
            Some(id) => Some(inventory::get(app, &id)?.id),
            None => None,
        };
    }
    if let Some(interface) = trimmed(input.interface) {
        link.interface = optional(&interface);
    }
    if let Some(tower) = trimmed(input.tower) {
        link.tower = optional(&tower);
    }
    if let Some(capacity) = input.capacity_mbit {
        link.capacity_mbit = megabits(capacity, "a link's capacity")?;
    }
    if input.clear_cost {
        if input.cost_per_mbit.is_some() {
            return Err(AppError::invalid(
                "a wholesale cost is either taken off the link or set on it: send one or the other",
            ));
        }
        link.cost_per_mbit = None;
    }
    if let Some(cost) = input.cost_per_mbit {
        if cost.is_negative() {
            return Err(AppError::invalid("a wholesale cost cannot be negative"));
        }
        link.cost_per_mbit = Some(cost.enterable("a wholesale cost")?);
    }
    if let Some(period) = &input.cost_period {
        link.cost_period = Period::of(period)?;
    }
    if link.capacity_mbit < 0 {
        return Err(AppError::invalid("a link's capacity cannot be negative"));
    }
    link.updated_at = now;
    store.put(db::LINKS, &link.id, &link)?;
    Ok((link, created))
}

pub fn delete_link(app: &App, id: &str) -> AppResult<(bool, String)> {
    let store = app.store();
    let link = store.require::<Link>(db::LINKS, id, "link")?;
    Ok((store.delete(db::LINKS, id)?, link.name))
}
