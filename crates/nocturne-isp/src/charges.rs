//! What is charged once: the prices of it, and what waits for a bill.
//!
//! An installation, a visit, a router. Its price is in the price list beside
//! the tariffs, so that two people do not ask two prices for one visit — and
//! like a tariff's it is only where a figure comes from. What a customer is
//! charged is written on their own record when it is agreed, and moves no more.
//!
//! **Agreed today, billed with the next bill.** A plan is sold on the 20th with
//! its installation, and the bill is made on the 1st. Until then the charge
//! waits on the customer ([`crate::model::NextCharge`]) and goes on the next
//! draft that bills them a plan, whoever makes it — a run, or a person on
//! their page. Whether it is on a bill is asked of the bills and is not written
//! down: a draft that is withdrawn gives it back, and it cannot be on two.

use nocturne_app::{App, AppError, AppResult, util};
use serde::{Deserialize, Serialize};

use crate::billing::ChargeInput;
use crate::db;
use crate::model::{Customer, CustomerState, NextCharge, PricedCharge};
use crate::money::Money;

// -------------------------------------------------------------- the price list

pub fn prices(app: &App) -> AppResult<Vec<PricedCharge>> {
    let mut rows = app.store().list::<PricedCharge>(db::CHARGES)?;
    rows.sort_by_key(|row| row.name.to_lowercase());
    Ok(rows)
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PriceInput {
    pub id: Option<String>,
    pub name: Option<String>,
    pub price: Option<Money>,
}

pub fn save_price(app: &App, input: PriceInput) -> AppResult<(PricedCharge, bool)> {
    let store = app.store();
    let now = util::now_ms();
    let existing = match input.id.as_deref().map(str::trim) {
        Some(id) if !id.is_empty() => Some(known(app, id)?),
        _ => None,
    };
    let created = existing.is_none();
    let Some(price) = input.price.or(existing.as_ref().map(|known| known.price)) else {
        return Err(AppError::invalid("say what it costs"));
    };
    let mut charge = existing.unwrap_or_else(|| PricedCharge {
        id: util::new_id(),
        created_at: now,
        ..PricedCharge::default()
    });
    if let Some(name) = input.name {
        charge.name = name.trim().to_string();
    }
    if charge.name.is_empty() {
        return Err(AppError::invalid(
            "say what it is for: that is what the line on the bill will say",
        ));
    }
    charge.price = more_than_nothing(price)?;
    // One price to a name for everybody who is billed in a currency: whoever
    // has customers in two has an installation in both.
    if store
        .list::<PricedCharge>(db::CHARGES)?
        .iter()
        .any(|other| {
            other.id != charge.id
                && other.price.currency == charge.price.currency
                && other.name.to_lowercase() == charge.name.to_lowercase()
        })
    {
        return Err(AppError::conflict(format!(
            "“{}” is in the price list already, in {}",
            charge.name, charge.price.currency
        )));
    }
    charge.updated_at = now;
    store.put(db::CHARGES, &charge.id, &charge)?;
    Ok((charge, created))
}

fn known(app: &App, id: &str) -> AppResult<PricedCharge> {
    app.store()
        .get::<PricedCharge>(db::CHARGES, id)?
        .ok_or_else(|| {
            AppError::not_found("that single charge").with_details(serde_json::json!({"id": id}))
        })
}

/// Take it off the price list. What was agreed with somebody is theirs and
/// stays as it is.
pub fn delete_price(app: &App, id: &str) -> AppResult<(bool, String)> {
    let store = app.store();
    let charge = known(app, id.trim())?;
    Ok((store.delete(db::CHARGES, &charge.id)?, charge.name))
}

fn more_than_nothing(price: Money) -> AppResult<Money> {
    if price.minor <= 0 {
        return Err(AppError::invalid(
            "a charge is for something, so it is more than nothing. What a customer is owed is a \
             credit note, which carries its reason.",
        ));
    }
    price.enterable("a charge")
}

// ------------------------------------------------------------- the next bill

/// Put a charge on a customer's next bill, in the customer this hands back.
/// For the transaction that writes them.
pub(crate) fn agree(
    customer: &mut Customer,
    input: &ChargeInput,
    now: i64,
) -> AppResult<NextCharge> {
    let description = input.description.trim();
    if description.is_empty() {
        return Err(AppError::invalid(
            "say what is charged for: that is what the line on the bill will say",
        ));
    }
    if input.amount.currency != customer.currency {
        return Err(AppError::invalid(format!(
            "{} is billed in {}, and “{description}” is priced in {}: a bill is in one currency, \
             and nothing here converts between them",
            customer.name, customer.currency, input.amount.currency
        )));
    }
    let charge = NextCharge {
        id: util::new_id(),
        description: description.to_string(),
        amount: more_than_nothing(input.amount)?,
        added_at: now,
    };
    customer.next_bill.push(charge.clone());
    customer.updated_at = now;
    Ok(charge)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NextBillInput {
    pub customer_id: String,
    pub description: String,
    pub amount: Money,
}

#[derive(Debug, Serialize)]
pub struct NextBill {
    pub customer_id: String,
    /// What was added or taken off.
    pub charge: NextCharge,
    /// What waits for their next bill now.
    pub next_bill: Vec<NextCharge>,
}

pub fn add_to_next_bill(app: &App, input: NextBillInput) -> AppResult<NextBill> {
    db::atomically(app.store(), |conn| {
        let mut customer = db::require_customer(conn, input.customer_id.trim())?;
        if customer.state == CustomerState::Cancelled {
            return Err(AppError::conflict(format!(
                "{} is cancelled, so there is no next bill of theirs to wait for. Write a bill \
                 for the charge alone",
                customer.name
            )));
        }
        let charge = agree(
            &mut customer,
            &ChargeInput {
                description: input.description,
                amount: input.amount,
            },
            util::now_ms(),
        )?;
        db::put_customer(conn, &customer)?;
        Ok(NextBill {
            next_bill: customer.to_charge(&db::bills_of(conn, &customer.id)?),
            customer_id: customer.id,
            charge,
        })
    })
}

/// Not to be charged after all. Only while it is on no bill: what is on one is
/// taken off there.
pub fn take_off_next_bill(app: &App, customer_id: &str, id: &str) -> AppResult<NextBill> {
    db::atomically(app.store(), |conn| {
        let mut customer = db::require_customer(conn, customer_id.trim())?;
        let bills = db::bills_of(conn, &customer.id)?;
        let waiting = customer.to_charge(&bills);
        let Some(charge) = waiting.iter().find(|charge| charge.id == id.trim()) else {
            return Err(
                if customer.next_bill.iter().any(|one| one.id == id.trim()) {
                    AppError::conflict(
                        "that is on a bill already. Take the line off the draft, or void the bill if \
                     it has gone out",
                    )
                } else {
                    AppError::not_found("that charge").with_details(serde_json::json!({"id": id}))
                },
            );
        };
        let charge = charge.clone();
        customer.next_bill.retain(|one| one.id != charge.id);
        customer.updated_at = util::now_ms();
        db::put_customer(conn, &customer)?;
        Ok(NextBill {
            next_bill: customer.to_charge(&bills),
            customer_id: customer.id,
            charge,
        })
    })
}
