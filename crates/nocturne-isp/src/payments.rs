//! Money that came in, and the bills it pays.
//!
//! **One act of paying is one receipt with one number, whatever it settles.**
//! Somebody who owes for September, October and November puts 150,000 on the
//! table once. It used to be three payments — three receipts, three rows in
//! the day's cash, and three sums in somebody's head — because a payment named
//! the one invoice it settled. Now a [`Payment`] is what was handed over and a
//! [`Settlement`] is so much of it against one bill, so:
//!
//! * the bills are paid oldest first unless somebody says otherwise, and what
//!   that comes to is worked out here and shown before it is written
//!   (`dry_run`): the preview is made by the code that writes;
//! * what the bills do not use stands **on account**, and is set against a
//!   bill later by [`settle`] — in whole or in part, and taken back with a
//!   reason by [`take_back`] when it was the wrong one;
//! * **a report counts the money once, on the day it came.** Setting it
//!   against a bill moves no money, and so changes no figure but what is owed;
//! * voiding the receipt takes back all it settled, because what is paid on a
//!   bill is only ever added up from receipts that are not void.
//!
//! **A bill is never paid beyond its total here.** What is more than it asks
//! for stays on account, where it can be used. (A bill can still end up
//! settled beyond its total, by a credit note on one that was paid: that is
//! reported and never netted, and taking the payment back and setting it
//! again frees what was too much.)
//!
//! **Several bills at one rate are worked out together**, for the reason the
//! parts of an amended plan are: each rounded alone, three bills of 33.33
//! dollars would use up three dinars that nobody handed over. What each bill
//! uses is what all of them up to it use, less what the ones before it did.

use std::collections::BTreeMap;

use nocturne_app::{App, AppError, AppResult, util};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::billing::{invoice_view, named};
use crate::calendar::Calendar;
use crate::clock;
use crate::db;
use crate::deposits;
use crate::model::{
    Invoice, InvoiceState, InvoiceView, Payment, PaymentState, Settings, Settlement,
    SettlementState,
};
use crate::money::{Conversion, ConversionInput, Currency, Money, Totals};

// -------------------------------------------------------------- what is asked

/// Which bills a sum of money is to pay.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Settles {
    /// None: it stands on account.
    #[default]
    Nothing,
    /// Every bill that is not paid, the one that fell due first before the
    /// next, as far as the money goes.
    OldestFirst,
    /// These, in the order they are named.
    These(Vec<Asked>),
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asked {
    pub invoice_id: String,
    /// How much of this bill, in the bill's currency. As much as is owed on it
    /// and there is money for, when it is left out.
    #[serde(default)]
    pub amount: Option<Money>,
}

impl<'de> Deserialize<'de> for Settles {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Settles, D::Error> {
        use serde::de::Error;
        match Value::deserialize(deserializer)? {
            Value::Null => Ok(Settles::Nothing),
            Value::String(text) if text == "oldest_first" => Ok(Settles::OldestFirst),
            Value::Array(rows) => rows
                .into_iter()
                .map(|row| serde_json::from_value::<Asked>(row).map_err(D::Error::custom))
                .collect::<Result<Vec<_>, _>>()
                .map(|rows| {
                    if rows.is_empty() {
                        Settles::Nothing
                    } else {
                        Settles::These(rows)
                    }
                }),
            _ => Err(D::Error::custom(
                "say which bills this pays: \"oldest_first\", or a list of them, each with its \
                 invoice_id and, for a part of it, an amount",
            )),
        }
    }
}

// ------------------------------------------------------------- working it out

/// A bill of theirs that is not paid, and what these payments do to it.
struct Open {
    invoice: Invoice,
    /// What was owed on it before any of this.
    owed: Money,
    settles: Money,
    uses: i64,
}

impl Open {
    fn left(&self) -> AppResult<Money> {
        self.owed.minus(self.settles)
    }
}

/// So much of a sum for one bill.
struct Share {
    invoice_id: String,
    uses: Money,
    settles: Money,
    exact: bool,
}

/// A customer's unpaid bills, the oldest first, with which of them are to be
/// paid and how far that has got.
struct Split {
    open: Vec<Open>,
    /// Positions in `open`, in the order they are paid, each with the most it
    /// may take: what was asked for it, or what is owed on it.
    wanted: Vec<(usize, Money)>,
    /// Somebody named the amounts, so each has to be met and not only begun.
    by_amount: Vec<usize>,
}

impl Split {
    fn of(conn: &Connection, customer_id: &str, settles: &Settles) -> AppResult<Split> {
        let mut open = Vec::new();
        for short in db::shortfalls(conn, Some(customer_id))? {
            open.push(Open {
                owed: short.outstanding()?,
                settles: Money::zero(short.currency),
                uses: 0,
                invoice: db::require_invoice(conn, &short.invoice_id)?,
            });
        }
        let mut wanted = Vec::new();
        let mut by_amount = Vec::new();
        match settles {
            Settles::Nothing => {}
            Settles::OldestFirst => {
                wanted = open.iter().map(|bill| bill.owed).enumerate().collect();
            }
            Settles::These(asked) => {
                for one in asked {
                    let id = one.invoice_id.trim();
                    let Some(at) = open.iter().position(|bill| bill.invoice.id == id) else {
                        return Err(not_open(conn, customer_id, id)?);
                    };
                    if wanted.iter().any(|(known, _)| *known == at) {
                        return Err(AppError::invalid(format!(
                            "{} is named twice: say once how much of it is paid",
                            named(&open[at].invoice)
                        )));
                    }
                    let most = match one.amount {
                        None => open[at].owed,
                        Some(amount) => {
                            by_amount.push(at);
                            part_of(&open[at], amount)?
                        }
                    };
                    wanted.push((at, most));
                }
            }
        }
        Ok(Split {
            open,
            wanted,
            by_amount,
        })
    }

    /// The currency of the bills that are to be paid. A customer is billed in
    /// one; two would need two rates, and a payment has one.
    fn currency(&self) -> AppResult<Option<Currency>> {
        let mut currencies = self
            .wanted
            .iter()
            .map(|(at, _)| self.open[*at].owed.currency);
        let Some(first) = currencies.next() else {
            return Ok(None);
        };
        if currencies.any(|other| other != first) {
            return Err(AppError::invalid(
                "these bills are in different currencies: pay the ones in each with a payment of \
                 its own",
            ));
        }
        Ok(Some(first))
    }

    /// What the bills that are to be paid still ask for, together.
    fn asked(&self) -> AppResult<Option<Money>> {
        let Some(currency) = self.currency()? else {
            return Ok(None);
        };
        let mut asked = Money::zero(currency);
        for (at, most) in &self.wanted {
            asked = asked.plus(most.minus(self.open[*at].settles)?)?;
        }
        Ok(Some(asked))
    }

    /// Set a sum against the bills, each as far as the money goes, and say
    /// what each takes of it.
    fn take(&mut self, pool: Money, conversion: Option<&Conversion>) -> AppResult<Vec<Share>> {
        let Some(currency) = self.currency()? else {
            return Ok(Vec::new());
        };
        let worth = match conversion {
            None => pool,
            Some(conversion) => conversion.apply(pool)?.amount,
        };
        let mut shares = Vec::new();
        // What all the bills so far have taken: of the bills' currency, and
        // of the money itself.
        let mut settled = Money::zero(currency);
        let mut used = 0_i64;
        for (at, most) in &self.wanted {
            let bill = &mut self.open[*at];
            let takes = most
                .minus(bill.settles)?
                .minor
                .min(worth.minus(settled)?.minor);
            if takes <= 0 {
                continue;
            }
            let takes = Money::new(takes, currency);
            settled = settled.plus(takes)?;
            let uses = match conversion {
                // All of it, to the last dinar that no cent is worth.
                _ if settled == worth => pool.minor - used,
                None => takes.minor,
                // Never nothing while there is money left: a bill smaller than
                // the smallest coin it is paid in takes that coin.
                Some(conversion) => (conversion.apply(settled)?.amount.minor.min(pool.minor)
                    - used)
                    .max(i64::from(used < pool.minor)),
            };
            used += uses;
            let uses = Money::new(uses, pool.currency);
            bill.settles = bill.settles.plus(takes)?;
            bill.uses = bill
                .uses
                .checked_add(uses.minor)
                .ok_or_else(|| crate::money::overflow("adding up"))?;
            shares.push(Share {
                invoice_id: bill.invoice.id.clone(),
                uses,
                settles: takes,
                exact: match conversion {
                    None => true,
                    Some(conversion) => {
                        let back = conversion.apply(uses)?;
                        back.exact && back.amount == takes
                    }
                },
            });
        }
        Ok(shares)
    }

    /// The refusal when somebody named amounts that there was not the money
    /// for. Paying what there is instead would be another split than theirs.
    fn all_met(&self, money: Money) -> AppResult<()> {
        for (at, most) in &self.wanted {
            if self.by_amount.contains(at) && self.open[*at].settles != *most {
                let mut asked = Money::zero(most.currency);
                for (_, most) in &self.wanted {
                    asked = asked.plus(*most)?;
                }
                return Err(AppError::invalid(format!(
                    "the bills are to take {} between them, and {} does not come to that",
                    asked.said(),
                    money.said()
                )));
            }
        }
        Ok(())
    }

    /// Every bill that was not paid, with what this does to it.
    fn rows(&self, calendar: &Calendar, paying_in: Currency, now: i64) -> AppResult<Vec<SplitRow>> {
        self.open
            .iter()
            .map(|bill| {
                Ok(SplitRow {
                    invoice_id: bill.invoice.id.clone(),
                    number: bill.invoice.number.clone(),
                    period_start: bill.invoice.period_start,
                    period_end: bill.invoice.period_end,
                    span: bill.invoice.span,
                    due_at: bill.invoice.due_at,
                    days_overdue: bill.invoice.due_at.and_then(|due| {
                        calendar.days_overdue(
                            due,
                            Calendar::stored(bill.invoice.utc_offset_minutes),
                            now,
                        )
                    }),
                    utc_offset_minutes: bill.invoice.utc_offset_minutes,
                    outstanding: bill.owed,
                    settles: bill.settles,
                    uses: Money::new(bill.uses, paying_in),
                    leaves: bill.left()?,
                })
            })
            .collect()
    }
}

/// A part of one bill, as somebody typed it.
fn part_of(bill: &Open, amount: Money) -> AppResult<Money> {
    let name = named(&bill.invoice);
    if amount.currency != bill.owed.currency {
        return Err(AppError::invalid(format!(
            "{name} is in {}, and how much of it is paid is said in that currency, not in {}",
            bill.owed.currency, amount.currency
        )));
    }
    if amount.minor <= 0 {
        return Err(AppError::invalid(format!(
            "say how much of {name} is paid, or leave it out"
        )));
    }
    if amount.minor > bill.owed.minor {
        return Err(AppError::invalid(format!(
            "{} is owed on {name}, which is less than {}. What a payment is more than its bills \
             stands on account",
            bill.owed.said(),
            amount.said()
        )));
    }
    Ok(amount)
}

/// Why a bill that was named cannot be paid.
fn not_open(conn: &Connection, customer_id: &str, id: &str) -> AppResult<AppError> {
    let invoice = db::require_invoice(conn, id)?;
    let name = named(&invoice);
    if invoice.customer_id != customer_id {
        return Ok(AppError::invalid(format!(
            "{name} belongs to another customer"
        )));
    }
    Ok(AppError::conflict(match invoice.state {
        InvoiceState::Draft => {
            "that invoice is still a draft: issue it before taking money against it, or record \
             the payment on account"
                .to_string()
        }
        InvoiceState::Void => format!(
            "{name} is void; record the payment against the invoice that replaced it, or on \
             account"
        ),
        InvoiceState::Issued => format!(
            "nothing is owed on {name} any more, so there is nothing of it to pay. The money can \
             stand on account until there is a bill"
        ),
    }))
}

/// One unpaid bill, before and after.
#[derive(Clone, Debug, Serialize)]
pub struct SplitRow {
    pub invoice_id: String,
    pub number: Option<String>,
    pub period_start: i64,
    pub period_end: i64,
    pub span: Option<crate::model::Span>,
    pub due_at: Option<i64>,
    pub days_overdue: Option<i64>,
    pub utc_offset_minutes: i32,
    /// What is owed on it before this.
    pub outstanding: Money,
    /// What this pays of it, and what of the money that takes.
    pub settles: Money,
    pub uses: Money,
    pub leaves: Money,
}

/// The rate money in one currency pays bills in another at: none when they
/// are one, and a refusal when there should be one and is not.
fn rate(
    given: Option<&ConversionInput>,
    money: Currency,
    bills: Option<Currency>,
    at: i64,
) -> AppResult<Option<Conversion>> {
    let Some(bills) = bills else {
        if given.is_some() {
            return Err(AppError::invalid(
                "a rate belongs to money that pays a bill in another currency; this stands on \
                 account, so it is simply the amount that was received",
            ));
        }
        return Ok(None);
    };
    if money == bills {
        if given.is_some() {
            return Err(AppError::invalid(format!(
                "this money and the bills it pays are both in {bills}: there is nothing to \
                 convert, so no rate is recorded"
            )));
        }
        return Ok(None);
    }
    let conversion = given
        .ok_or_else(|| {
            AppError::invalid(format!(
                "this money is in {money} and the bills are in {bills}. Enter the rate you \
                 actually got: there is no rate feed, and nothing here will guess one."
            ))
            .with_details(json!({"reason": "rate", "from": money, "to": bills}))
        })?
        .resolve(at)?;
    if !conversion.relates(money, bills) {
        return Err(AppError::invalid(format!(
            "that rate is between {} and {}, and this pays {money} against bills in {bills}",
            conversion.from, conversion.to
        )));
    }
    Ok(Some(conversion))
}

/// The amount in `currency` that pays `owed`: converted, and one more of the
/// smallest unit when the nearest one falls short of it.
fn amount_for(
    owed: Money,
    currency: Currency,
    conversion: Option<&Conversion>,
) -> AppResult<Money> {
    let Some(conversion) = conversion else {
        return Ok(owed);
    };
    let near = conversion.apply(owed)?.amount;
    let near = Money::new(near.minor.max(1), currency);
    if conversion.apply(near)?.amount.minor >= owed.minor {
        return Ok(near);
    }
    near.plus(Money::new(1, currency))
}

// ------------------------------------------------------------------ recording

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PaymentInput {
    pub customer_id: String,
    /// The one bill it pays, as far as the money goes. The same as naming it
    /// alone in `settles`.
    #[serde(default)]
    pub invoice_id: Option<String>,
    /// The bills it pays; on account when nothing is said.
    #[serde(default)]
    pub settles: Settles,
    /// What was handed over. A preview may leave it out and be told what the
    /// bills come to.
    #[serde(default)]
    pub amount: Option<Money>,
    /// The currency such a preview is asked in; the bills' by default.
    #[serde(default)]
    pub currency: Option<String>,
    /// Cash, bank transfer, a mobile wallet — the ISP's own words.
    #[serde(default)]
    pub method: String,
    #[serde(default)]
    pub reference: String,
    #[serde(default)]
    pub note: String,
    /// Who took it.
    #[serde(default)]
    pub taken_by: String,
    /// When the money changed hands; now by default.
    #[serde(default)]
    pub at: Option<i64>,
    /// Required when the money is in a currency other than the bills'.
    #[serde(default)]
    pub conversion: Option<ConversionInput>,
    /// Somebody looked at the date and it is right ([`clock`]).
    #[serde(default)]
    pub date_confirmed: bool,
    /// Work out what it would pay and write nothing.
    #[serde(default)]
    pub dry_run: bool,
}

#[derive(Debug, Serialize)]
pub struct RecordedPayment {
    pub dry_run: bool,
    pub payment: Payment,
    /// Every bill of theirs that was not paid, oldest first, with what this
    /// payment does to each.
    pub split: Vec<SplitRow>,
    /// What no bill takes.
    pub left: Money,
    /// What it would take to pay all the bills asked about, in the currency
    /// of this payment. `None` when none is, or none is owed.
    pub pays_all: Option<Money>,
    /// The invoice as it now reads, when the payment settles one and no more.
    pub invoice: Option<InvoiceView>,
    pub warnings: Vec<String>,
}

pub fn record(
    app: &App,
    settings: &Settings,
    calendar: &Calendar,
    input: &PaymentInput,
) -> AppResult<RecordedPayment> {
    db::atomically(app.store(), |conn| {
        let now = util::now_ms();
        let at = input.at.unwrap_or(now);
        let customer = db::require_customer(conn, input.customer_id.trim())?;
        let one_bill = input
            .invoice_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty());
        let settles = match (one_bill, &input.settles) {
            (None, settles) => settles.clone(),
            (Some(id), Settles::Nothing) => Settles::These(vec![Asked {
                invoice_id: id.to_string(),
                amount: None,
            }]),
            (Some(_), _) => {
                return Err(AppError::invalid(
                    "name the bills once: the one, or the list of them",
                ));
            }
        };
        let mut split = Split::of(conn, &customer.id, &settles)?;
        let bills = split.currency()?;
        let currency = match (&input.amount, input.currency.as_deref()) {
            (Some(amount), _) => amount.currency,
            (None, Some(code)) => Currency::of(code)?,
            (None, None) => bills.unwrap_or(customer.currency),
        };
        let conversion = rate(input.conversion.as_ref(), currency, bills, at)?;
        let asked = split.asked()?;
        let pays_all = match asked.filter(|asked| asked.minor > 0) {
            Some(asked) => Some(amount_for(asked, currency, conversion.as_ref())?),
            None => None,
        };
        let amount = match input.amount {
            Some(amount) => received(amount)?,
            None if input.dry_run => pays_all.unwrap_or_else(|| Money::zero(currency)),
            None => return Err(AppError::invalid("say how much was received")),
        };
        clock::has_come(calendar, at, now, "a payment")?;
        if !input.dry_run && input.method.trim().is_empty() {
            return Err(AppError::invalid(
                "say how the money came in (cash, bank transfer, a wallet): a payment with no \
                 method cannot be reconciled against anything",
            ));
        }

        let mut warnings: Vec<String> = Vec::new();
        if let Some(conversion) = &conversion {
            let worth = conversion.apply(amount)?;
            // What it settles is added up as well, in the bills' currency, and
            // a rate can make a sensible amount absurd — or nothing.
            worth.amount.enterable("what this payment settles")?;
            if worth.amount.minor == 0 && amount.minor > 0 {
                return Err(AppError::invalid(format!(
                    "at that rate {} is less than the smallest unit of {}, so it would pay \
                     nothing",
                    amount.said(),
                    worth.amount.currency
                )));
            }
            if !worth.exact {
                warnings.push(format!(
                    "at that rate {} is {}, which was rounded, and that is what the bills are \
                     settled by; the rate and the amount received are both recorded",
                    amount.said(),
                    worth.amount.said()
                ));
            }
        }
        let shares = split.take(amount, conversion.as_ref())?;
        split.all_met(amount)?;
        let mut left = amount;
        for share in &shares {
            left = left.minus(share.uses)?;
        }
        if !shares.is_empty() && left.minor > 0 {
            warnings.push(format!(
                "{} is more than {} to, and stands on account until somebody sets it against \
                 another bill",
                left.said(),
                if shares.len() == 1 {
                    "the bill comes"
                } else {
                    "the bills come"
                }
            ));
        }

        let mut payment = Payment {
            customer_id: customer.id.clone(),
            amount,
            method: input.method.trim().to_string(),
            reference: input.reference.trim().to_string(),
            note: input.note.clone(),
            taken_by: input.taken_by.trim().to_string(),
            at,
            state: PaymentState::Recorded,
            recorded_at: now,
            ..Payment::default()
        };
        if !input.dry_run {
            clock::believed(conn, calendar, input.at, now, input.date_confirmed)?;
            payment.id = util::new_id();
            payment.number = Some(db::next_receipt_number(
                conn,
                calendar.year(at)?,
                &settings.invoice_number_prefix,
            )?);
            db::put_payment(conn, &payment)?;
        }
        let settlements = settlements_of(&payment, &shares, conversion, at);
        let mut invoice = None;
        if input.dry_run {
            payment = payment.with(settlements)?;
        } else {
            for settlement in &settlements {
                db::put_settlement(conn, settlement)?;
            }
            payment = db::require_payment(conn, &payment.id)?;
            if let [only] = settlements.as_slice() {
                let bill = db::require_invoice(conn, &only.invoice_id)?;
                invoice = Some(invoice_view(conn, calendar, bill, now)?);
            }
        }
        Ok(RecordedPayment {
            dry_run: input.dry_run,
            split: split.rows(calendar, currency, now)?,
            left,
            pays_all,
            payment,
            invoice,
            warnings,
        })
    })
}

/// An amount that was received, or why it is not one.
pub fn received(amount: Money) -> AppResult<Money> {
    if amount.minor <= 0 {
        return Err(AppError::invalid(
            "a payment is what was received, so it is more than nothing. A correction is a void \
             of the payment that was wrong, not a negative one.",
        ));
    }
    amount.enterable("a payment")
}

fn settlements_of(
    payment: &Payment,
    shares: &[Share],
    conversion: Option<Conversion>,
    at: i64,
) -> Vec<Settlement> {
    shares
        .iter()
        .map(|share| Settlement {
            id: util::new_id(),
            payment_id: payment.id.clone(),
            customer_id: payment.customer_id.clone(),
            invoice_id: share.invoice_id.clone(),
            amount: share.uses,
            conversion,
            settled: share.settles,
            settled_exact: share.exact,
            at,
            ..Settlement::default()
        })
        .collect()
}

// ------------------------------------------------------------ money on account

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettleInput {
    /// The money of one receipt…
    #[serde(default)]
    pub id: Option<String>,
    /// …or all a customer has on account in one currency, the receipt that
    /// came first before the next.
    #[serde(default)]
    pub customer_id: Option<String>,
    /// Which currency, when they have several on account.
    #[serde(default)]
    pub currency: Option<String>,
    /// The bills, oldest first when nothing is said.
    #[serde(default)]
    pub settles: Settles,
    /// No more of the money than this.
    #[serde(default)]
    pub amount: Option<Money>,
    #[serde(default)]
    pub conversion: Option<ConversionInput>,
    #[serde(default)]
    pub dry_run: bool,
}

#[derive(Debug, Serialize)]
pub struct Settled {
    pub dry_run: bool,
    pub customer_id: String,
    /// The receipts the money came from, as they now read.
    pub payments: Vec<Payment>,
    pub split: Vec<SplitRow>,
    /// What there was on account, and what of it is left there.
    pub on_account: Money,
    pub left: Money,
    pub pays_all: Option<Money>,
    pub warnings: Vec<String>,
}

/// Set money that stands on account against bills.
///
/// Nothing is received by it: no receipt is written, no day's cash changes,
/// and the receipts the money came on keep their dates.
pub fn settle(app: &App, calendar: &Calendar, input: &SettleInput) -> AppResult<Settled> {
    db::atomically(app.store(), |conn| {
        let now = util::now_ms();
        let (customer_id, mut receipts) = money_of(conn, input)?;
        let settles = match &input.settles {
            Settles::Nothing => Settles::OldestFirst,
            settles => settles.clone(),
        };
        let mut split = Split::of(conn, &customer_id, &settles)?;
        let bills = split.currency()?;
        let currency = which_money(&receipts, input, bills)?;
        receipts.retain(|receipt| receipt.on_account.currency == currency);
        let Some(bills) = bills else {
            return Err(AppError::conflict(
                "there is no bill of theirs to set it against: nothing is owed",
            ));
        };
        let conversion = rate(input.conversion.as_ref(), currency, Some(bills), now)?;
        let mut on_account = Money::zero(currency);
        for receipt in &receipts {
            on_account = on_account.plus(receipt.on_account)?;
        }
        let mut pool = match input.amount {
            None => on_account,
            Some(amount) if amount.currency != currency => {
                return Err(AppError::invalid(format!(
                    "how much of the money is used is said in {currency}, which it is in, and not \
                     in {}",
                    amount.currency
                )));
            }
            Some(amount) if amount.minor <= 0 => {
                return Err(AppError::invalid("say how much of the money is used"));
            }
            Some(amount) if amount.minor > on_account.minor => {
                return Err(AppError::invalid(format!(
                    "{} is on account, which is less than {}",
                    on_account.said(),
                    amount.said()
                )));
            }
            Some(amount) => amount,
        };
        let offered = pool;
        let pays_all = match split.asked()? {
            Some(asked) => Some(amount_for(asked, currency, conversion.as_ref())?),
            None => None,
        };
        let mut payments = Vec::new();
        let mut left = on_account;
        let mut inexact = false;
        for receipt in receipts {
            if pool.minor <= 0 {
                break;
            }
            let part = Money::new(receipt.on_account.minor.min(pool.minor), currency);
            let shares = split.take(part, conversion.as_ref())?;
            if shares.is_empty() {
                continue;
            }
            pool = pool.minus(part)?;
            inexact |= shares.iter().any(|share| !share.exact);
            for share in &shares {
                left = left.minus(share.uses)?;
            }
            let settlements = settlements_of(&receipt, &shares, conversion, now);
            payments.push(if input.dry_run {
                let all = receipt.settles.iter().cloned().chain(settlements);
                receipt.clone().with(all.collect())?
            } else {
                for settlement in &settlements {
                    db::put_settlement(conn, settlement)?;
                }
                db::require_payment(conn, &receipt.id)?
            });
        }
        split.all_met(offered)?;
        if payments.is_empty() {
            return Err(AppError::invalid(
                "at that rate the money on account is less than the smallest unit the bills are \
                 in, so it would pay nothing",
            ));
        }
        let mut warnings = Vec::new();
        if inexact {
            warnings.push(
                "what the bills are settled by was rounded at that rate; the rate and the amount \
                 used are both recorded"
                    .to_string(),
            );
        }
        Ok(Settled {
            dry_run: input.dry_run,
            customer_id,
            payments,
            split: split.rows(calendar, currency, now)?,
            on_account,
            left,
            pays_all,
            warnings,
        })
    })
}

/// Whose money is meant, and the receipts it is on.
fn money_of(conn: &Connection, input: &SettleInput) -> AppResult<(String, Vec<Payment>)> {
    let given = |text: &Option<String>| {
        text.as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(str::to_string)
    };
    match (given(&input.id), given(&input.customer_id)) {
        (Some(id), None) => {
            let payment = db::require_payment(conn, &id)?;
            if payment.state == PaymentState::Void {
                return Err(AppError::conflict(format!(
                    "{} is void, so there is no money to set against a bill",
                    payment.called()
                )));
            }
            if payment.on_account.minor <= 0 {
                return Err(AppError::conflict(format!(
                    "all of {} stands against bills already. To set it against another, take it \
                     back from the one it is on first",
                    payment.called()
                )));
            }
            Ok((payment.customer_id.clone(), vec![payment]))
        }
        (None, Some(customer_id)) => {
            let customer = db::require_customer(conn, &customer_id)?;
            let receipts = db::with_money_left(conn, &customer.id)?;
            if receipts.is_empty() {
                return Err(AppError::conflict(format!(
                    "{} has no money on account",
                    customer.name
                )));
            }
            Ok((customer.id, receipts))
        }
        _ => Err(AppError::invalid(
            "say whose money on account this is: one payment, or one customer",
        )),
    }
}

/// Which of the currencies on account is used: the one that was asked for, or
/// the bills' own, or the only one there is.
fn which_money(
    receipts: &[Payment],
    input: &SettleInput,
    bills: Option<Currency>,
) -> AppResult<Currency> {
    let mut held = Totals::new();
    for receipt in receipts {
        held.add(receipt.on_account)?;
    }
    let asked = match (&input.currency, &input.amount) {
        (Some(code), _) => Some(Currency::of(code)?),
        (None, Some(amount)) => Some(amount.currency),
        (None, None) => None,
    };
    let held = held.currencies();
    match asked {
        Some(currency) if held.contains(&currency) => Ok(currency),
        Some(currency) => Err(AppError::invalid(format!(
            "there is nothing in {currency} on account"
        ))),
        None => match (bills.filter(|bills| held.contains(bills)), held.as_slice()) {
            (Some(bills), _) => Ok(bills),
            (None, [only]) => Ok(*only),
            _ => Err(AppError::invalid(
                "there is money on account in several currencies: say which of them to use",
            )),
        },
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TakeBackInput {
    /// The payment.
    pub id: String,
    /// The settlement to take back. All that stand, when it is left out.
    #[serde(default)]
    pub settlement_id: Option<String>,
    #[serde(default)]
    pub reason: String,
}

#[derive(Debug, Serialize)]
pub struct TakenBack {
    pub payment: Payment,
    /// What was taken back.
    pub settlements: Vec<Settlement>,
    /// The bills it was taken from, as they now read.
    pub invoices: Vec<InvoiceView>,
}

/// Take money off a bill again. It was received and stays received: it stands
/// on account, and the bill is owed again.
pub fn take_back(app: &App, calendar: &Calendar, input: &TakeBackInput) -> AppResult<TakenBack> {
    db::atomically(app.store(), |conn| {
        let now = util::now_ms();
        let payment = db::require_payment(conn, input.id.trim())?;
        if input.reason.trim().is_empty() {
            return Err(AppError::invalid(
                "taking a payment off a bill needs a reason: the customer was told that bill was \
                 paid",
            ));
        }
        if payment.state == PaymentState::Void {
            return Err(AppError::conflict(format!(
                "{} is void, so it settles nothing that could be taken back",
                payment.called()
            )));
        }
        let one = input
            .settlement_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty());
        if let Some(id) = one
            && payment.settles.iter().all(|settlement| settlement.id != id)
        {
            return Err(
                AppError::not_found("that part of the payment").with_details(json!({"id": id}))
            );
        }
        let mut settlements = Vec::new();
        for settlement in &payment.settles {
            if settlement.stands() && one.is_none_or(|id| settlement.id == id) {
                let taken = Settlement {
                    state: SettlementState::TakenBack,
                    reason: input.reason.trim().to_string(),
                    taken_back_at: Some(now),
                    ..settlement.clone()
                };
                db::put_settlement(conn, &taken)?;
                settlements.push(taken);
            }
        }
        if settlements.is_empty() {
            return Err(AppError::conflict(
                "that was taken back already: the money stands on account",
            ));
        }
        let mut invoices: BTreeMap<String, InvoiceView> = BTreeMap::new();
        for settlement in &settlements {
            let bill = db::require_invoice(conn, &settlement.invoice_id)?;
            invoices.insert(bill.id.clone(), invoice_view(conn, calendar, bill, now)?);
        }
        Ok(TakenBack {
            payment: db::require_payment(conn, &payment.id)?,
            settlements,
            invoices: invoices.into_values().collect(),
        })
    })
}

/// Withdraw a receipt that was recorded in error, with a reason. What it
/// settled is owed again. One that had been a deposit until it was kept makes
/// it a deposit again: that the keeping was wrong does not make the money ours
/// or take it out of the drawer.
pub fn void(app: &App, id: &str, reason: &str) -> AppResult<Payment> {
    db::atomically(app.store(), |conn| {
        let payment = db::require_payment(conn, id.trim())?;
        if reason.trim().is_empty() {
            return Err(AppError::invalid(
                "voiding a payment needs a reason: money that was recorded and then withdrawn has \
                 to say why",
            ));
        }
        let voided = void_on(conn, payment, reason.trim(), util::now_ms())?;
        if let Some(deposit_id) = &voided.deposit_id {
            deposits::held_again(
                conn,
                db::require_deposit(conn, deposit_id)?,
                reason.trim(),
                util::now_ms(),
            )?;
        }
        Ok(voided)
    })
}

pub(crate) fn void_on(
    conn: &Connection,
    payment: Payment,
    reason: &str,
    now: i64,
) -> AppResult<Payment> {
    if payment.state == PaymentState::Void {
        return Err(AppError::conflict("that payment is already void"));
    }
    db::put_payment(
        conn,
        &Payment {
            state: PaymentState::Void,
            void_reason: reason.to_string(),
            voided_at: Some(now),
            ..payment.clone()
        },
    )?;
    db::require_payment(conn, &payment.id)
}

// -------------------------------------------------------------- the day's cash

/// What came in one way, or what one person took.
#[derive(Debug, Serialize)]
pub struct Taken {
    /// The way of paying, or the person. Empty for the payments that do not
    /// say.
    pub name: String,
    pub received: Totals,
    pub payments: u32,
}

/// What the payments a list is filtered to come to. All of them: a list is
/// read a page at a time, and the foot of a page is not the day's cash.
#[derive(Debug, Serialize)]
pub struct Takings {
    /// What was received, per currency as it was handed over. Void payments
    /// are not in it, nor is a deposit that was kept: that money was in the
    /// drawer before.
    pub received: Totals,
    pub payments: u32,
    /// By way of paying, and by who took it, with every other filter applied:
    /// what a list of ways to choose from is made of.
    pub by_method: Vec<Taken>,
    pub by_person: Vec<Taken>,
    /// Deposits that became ours in the window.
    pub kept_deposits: Totals,
    /// Customers' money that went into the drawer and out of it, which is
    /// nobody's income and has to be in the count all the same.
    pub deposits_taken: Totals,
    pub deposits_given_back: Totals,
    /// What is held in deposits now, whenever it was left here. Not of the
    /// window: what is still to be given back has no day.
    pub deposits_held: Totals,
}

pub fn takings(app: &App, query: &db::PaymentQuery) -> AppResult<Takings> {
    let store = app.store();
    let chosen = |wanted: &Option<String>, is: &str| {
        wanted
            .as_deref()
            .is_none_or(|wanted| wanted.trim().eq_ignore_ascii_case(is))
    };
    let mut received = Totals::new();
    let mut kept_deposits = Totals::new();
    let mut payments = 0_u64;
    let mut by_method: BTreeMap<String, Taken> = BTreeMap::new();
    let mut by_person: BTreeMap<String, Taken> = BTreeMap::new();
    for row in db::takings(
        store,
        &db::PaymentQuery {
            method: None,
            taken_by: None,
            ..query.clone()
        },
    )? {
        let of_method = chosen(&query.method, &row.method);
        let of_person = chosen(&query.taken_by, &row.taken_by);
        if row.kept_deposits {
            if of_method && of_person {
                kept_deposits.add(row.amount)?;
            }
            continue;
        }
        if of_method && of_person {
            received.add(row.amount)?;
            payments += row.payments;
        }
        if of_person {
            add_taken(&mut by_method, &row.method, row.amount, row.payments)?;
        }
        if of_method {
            add_taken(&mut by_person, &row.taken_by, row.amount, row.payments)?;
        }
    }
    let moved = |way| -> AppResult<Totals> {
        let mut moved = Totals::new();
        // A filter to one bill, or to the void payments, is about payments.
        if query.invoice_id.is_none() && query.state.is_none() {
            for (code, minor) in db::deposits_moved(store, query, way)? {
                moved.add(Money::new(minor, Currency::of(&code)?))?;
            }
        }
        Ok(moved)
    };
    let mut deposits_held = Totals::new();
    for ((_, code), minor) in db::deposits_held(store, query.customer_id.as_deref())? {
        deposits_held.add(Money::new(minor, Currency::of(&code)?))?;
    }
    Ok(Takings {
        received,
        payments: u32::try_from(payments).unwrap_or(u32::MAX),
        by_method: by_method.into_values().collect(),
        by_person: by_person.into_values().collect(),
        kept_deposits,
        deposits_taken: moved(db::Drawer::In)?,
        deposits_given_back: moved(db::Drawer::Out)?,
        deposits_held,
    })
}

fn add_taken(
    to: &mut BTreeMap<String, Taken>,
    name: &str,
    amount: Money,
    payments: u64,
) -> AppResult<()> {
    // The same names are one name here as in the filter and in SQLite: letters
    // of A to Z without regard to capitals. A rule of its own would list "É"
    // and "é" as one and then find the payments of only one of them.
    let taken = to.entry(name.to_ascii_lowercase()).or_insert_with(|| Taken {
        name: name.to_string(),
        received: Totals::new(),
        payments: 0,
    });
    taken.received.add(amount)?;
    taken.payments = taken
        .payments
        .saturating_add(u32::try_from(payments).unwrap_or(u32::MAX));
    Ok(())
}
