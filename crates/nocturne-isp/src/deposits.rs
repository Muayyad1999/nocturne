//! The customer's money in our drawer.
//!
//! Somebody takes a router home and leaves 50,000 for it. That money is in the
//! drawer and it is not ours: it is no payment, it pays no bill, it is in no
//! revenue and in no balance, and the day they bring the router back it goes
//! across the counter again. So a [`Deposit`] is a record of its own, in a
//! table of its own, and ends in one of two ways:
//!
//! * **given back** — when, by whom, and a note;
//! * **kept**, with a reason. Then it is ours, and it becomes a payment **on
//!   that day** ([`crate::payments`]), standing on account until somebody sets
//!   it against a bill for the router. It is counted as received on the day it
//!   was kept and not on the day it was left here, which may be in a month
//!   whose books are closed and in which it was not ours.
//!
//! Neither is a refund. Giving back what was never ours takes nothing out of
//! what was received.
//!
//! An end that was marked by mistake is undone with a reason ([`reopen`]), and
//! the deposit says so; one that was recorded by mistake is voided.

use nocturne_app::{App, AppError, AppResult, util};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::calendar::Calendar;
use crate::clock;
use crate::db;
use crate::model::{Deposit, DepositState, Payment, PaymentState, Settings, UndoneEnd};
use crate::money::Money;
use crate::payments;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DepositInput {
    pub customer_id: String,
    /// In whatever currency was left: nothing is billed with it.
    pub amount: Money,
    /// What it is held for.
    #[serde(default)]
    pub held_for: String,
    #[serde(default)]
    pub method: String,
    #[serde(default)]
    pub reference: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub taken_by: String,
    /// When it was left here; now by default.
    #[serde(default)]
    pub at: Option<i64>,
    #[serde(default)]
    pub date_confirmed: bool,
}

pub fn take(
    app: &App,
    settings: &Settings,
    calendar: &Calendar,
    input: &DepositInput,
) -> AppResult<Deposit> {
    db::atomically(app.store(), |conn| {
        let now = util::now_ms();
        let at = input.at.unwrap_or(now);
        let customer = db::require_customer(conn, input.customer_id.trim())?;
        if input.amount.minor <= 0 {
            return Err(AppError::invalid(
                "a deposit is money somebody left here, so it is more than nothing",
            ));
        }
        input.amount.enterable("a deposit")?;
        if input.method.trim().is_empty() {
            return Err(AppError::invalid(
                "say how the money came in (cash, bank transfer, a wallet): it has to go back \
                 some day, and out of the same drawer",
            ));
        }
        clock::believed(conn, calendar, input.at, now, input.date_confirmed)?;
        clock::has_come(calendar, at, now, "a deposit")?;
        let deposit = Deposit {
            id: util::new_id(),
            number: db::next_deposit_number(
                conn,
                calendar.year(at)?,
                &settings.invoice_number_prefix,
            )?,
            customer_id: customer.id,
            amount: input.amount,
            held_for: input.held_for.trim().to_string(),
            method: input.method.trim().to_string(),
            reference: input.reference.trim().to_string(),
            note: input.note.trim().to_string(),
            taken_by: input.taken_by.trim().to_string(),
            at,
            recorded_at: now,
            ..Deposit::default()
        };
        db::put_deposit(conn, &deposit)?;
        Ok(deposit)
    })
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GiveBackInput {
    pub id: String,
    /// When it was given back; now by default.
    #[serde(default)]
    pub at: Option<i64>,
    /// Who gave it back.
    #[serde(default)]
    pub by: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub date_confirmed: bool,
}

/// It is held, or why nothing can be done with it.
fn require_held(conn: &Connection, calendar: &Calendar, id: &str) -> AppResult<Deposit> {
    let deposit = db::require_deposit(conn, id.trim())?;
    let on = deposit
        .ended_at
        .map(|at| format!(" on {}", calendar.date_text(at)))
        .unwrap_or_default();
    let what = match deposit.state {
        DepositState::Held => return Ok(deposit),
        DepositState::GivenBack => format!("was given back{on}"),
        DepositState::Kept => format!("was kept{on}"),
        DepositState::Void => "is void: it was recorded by mistake".to_string(),
    };
    Err(AppError::conflict(format!(
        "deposit {} {what}, so it is not held any more",
        deposit.number
    )))
}

/// The day it ends cannot be before the day it was left.
fn not_before(deposit: &Deposit, calendar: &Calendar, at: i64) -> AppResult<()> {
    if calendar.day(at) < calendar.day(deposit.at) {
        return Err(AppError::invalid(format!(
            "deposit {} was left here on {}, and {} is before that",
            deposit.number,
            calendar.date_text(deposit.at),
            calendar.date_text(at)
        )));
    }
    Ok(())
}

pub fn give_back(app: &App, calendar: &Calendar, input: &GiveBackInput) -> AppResult<Deposit> {
    db::atomically(app.store(), |conn| {
        let now = util::now_ms();
        let at = input.at.unwrap_or(now);
        let deposit = require_held(conn, calendar, &input.id)?;
        // Before the day is compared with the deposit's: a clock that is
        // years off is the better answer to why one is before the other.
        clock::believed(conn, calendar, input.at, now, input.date_confirmed)?;
        clock::has_come(calendar, at, now, "giving back a deposit")?;
        not_before(&deposit, calendar, at)?;
        let given_back = Deposit {
            state: DepositState::GivenBack,
            ended_at: Some(at),
            ended_by: input.by.trim().to_string(),
            ended_note: input.note.trim().to_string(),
            ..deposit
        };
        db::put_deposit(conn, &given_back)?;
        Ok(given_back)
    })
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeepInput {
    pub id: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub at: Option<i64>,
    #[serde(default)]
    pub date_confirmed: bool,
}

#[derive(Debug, Serialize)]
pub struct KeptDeposit {
    pub deposit: Deposit,
    /// What it became: money on account, received that day.
    pub payment: Payment,
}

pub fn keep(app: &App, calendar: &Calendar, input: &KeepInput) -> AppResult<KeptDeposit> {
    db::atomically(app.store(), |conn| {
        let now = util::now_ms();
        let at = input.at.unwrap_or(now);
        let deposit = require_held(conn, calendar, &input.id)?;
        let reason = input.reason.trim();
        if reason.is_empty() {
            return Err(AppError::invalid(
                "keeping a deposit needs a reason: it was the customer's money, and they will ask",
            ));
        }
        clock::believed(conn, calendar, input.at, now, input.date_confirmed)?;
        clock::has_come(calendar, at, now, "keeping a deposit")?;
        not_before(&deposit, calendar, at)?;
        // The same paper: nobody hands the customer a second receipt for
        // money that was taken once.
        let payment = Payment {
            id: util::new_id(),
            number: Some(deposit.number.clone()),
            customer_id: deposit.customer_id.clone(),
            amount: deposit.amount,
            method: deposit.method.clone(),
            reference: deposit.reference.clone(),
            note: reason.to_string(),
            taken_by: deposit.taken_by.clone(),
            at,
            state: PaymentState::Recorded,
            deposit_id: Some(deposit.id.clone()),
            recorded_at: now,
            ..Payment::default()
        };
        db::put_payment(conn, &payment)?;
        let kept = Deposit {
            state: DepositState::Kept,
            ended_at: Some(at),
            ended_note: reason.to_string(),
            payment_id: Some(payment.id.clone()),
            ..deposit
        };
        db::put_deposit(conn, &kept)?;
        Ok(KeptDeposit {
            deposit: kept,
            payment: db::require_payment(conn, &payment.id)?,
        })
    })
}

#[derive(Debug, Serialize)]
pub struct Reopened {
    pub deposit: Deposit,
    /// The payment it had become, which is void now.
    pub voided: Option<Payment>,
}

/// It was not given back, or not kept, after all: it is held again.
pub fn reopen(app: &App, id: &str, reason: &str) -> AppResult<Reopened> {
    db::atomically(app.store(), |conn| {
        let now = util::now_ms();
        let deposit = db::require_deposit(conn, id.trim())?;
        let reason = reason.trim();
        if reason.is_empty() {
            return Err(AppError::invalid(
                "say why: this deposit was written down as ended, and that is being taken back",
            ));
        }
        match deposit.state {
            DepositState::GivenBack | DepositState::Kept => {}
            DepositState::Held => {
                return Err(AppError::conflict(format!(
                    "deposit {} is held: it has no end to take back",
                    deposit.number
                )));
            }
            DepositState::Void => {
                return Err(AppError::conflict(format!(
                    "deposit {} is void. Record the deposit again if the money is here",
                    deposit.number
                )));
            }
        }
        let voided = match &deposit.payment_id {
            Some(payment_id) => Some(payments::void_on(
                conn,
                db::require_payment(conn, payment_id)?,
                reason,
                now,
            )?),
            None => None,
        };
        Ok(Reopened {
            deposit: held_again(conn, deposit, reason, now)?,
            voided,
        })
    })
}

/// Hold a deposit again, keeping what its end had said.
pub(crate) fn held_again(
    conn: &Connection,
    deposit: Deposit,
    reason: &str,
    now: i64,
) -> AppResult<Deposit> {
    let mut undone = deposit.undone.clone();
    undone.push(UndoneEnd {
        state: deposit.state,
        ended_at: deposit.ended_at.unwrap_or(now),
        ended_by: deposit.ended_by.clone(),
        ended_note: deposit.ended_note.clone(),
        undone_at: now,
        reason: reason.to_string(),
    });
    let held = Deposit {
        state: DepositState::Held,
        ended_at: None,
        ended_by: String::new(),
        ended_note: String::new(),
        payment_id: None,
        undone,
        ..deposit
    };
    db::put_deposit(conn, &held)?;
    Ok(held)
}

/// Withdraw a deposit that was recorded in error, with a reason.
pub fn void(app: &App, calendar: &Calendar, id: &str, reason: &str) -> AppResult<Deposit> {
    db::atomically(app.store(), |conn| {
        let deposit = require_held(conn, calendar, id)?;
        if reason.trim().is_empty() {
            return Err(AppError::invalid(
                "voiding a deposit needs a reason: it says that money which was written down was \
                 never left here",
            ));
        }
        let voided = Deposit {
            state: DepositState::Void,
            ended_at: Some(util::now_ms()),
            ended_note: reason.trim().to_string(),
            ..deposit
        };
        db::put_deposit(conn, &voided)?;
        Ok(voided)
    })
}
