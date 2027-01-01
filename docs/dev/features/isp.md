# ISP: subscribers, bandwidth and money

The feature that makes Nocturne worth paying for, and the only one that is
not in the free edition. It is for a wireless or fibre ISP who sells
bandwidth by the megabit — typically over point-to-point links — and needs to
know who their customers are, what each was sold, what each owes, and whether
what they are actually using matches what they are paying for.

It is **bookkeeping, not control.** `nocturne-isp` reads the network through
the other features' RPC methods and keeps its own ledger. It never configures
a device: suspending a customer for non-payment is a decision a person makes
on the router, and Nocturne's job is to tell them who is in arrears, not to
cut anybody off. That is a deliberate limit — a billing bug that disconnects a
paying customer is a worse failure than a late suspension.

## Money

The part that is easiest to get catastrophically wrong, so it is settled here
before anything else.

**Every amount is an integer in the currency's minor unit, with the currency
beside it.** Never a float: `0.1 + 0.2` is not `0.3`, and a rounding error in
a ledger is indistinguishable from theft when somebody audits it.

```rust
pub struct Money {
    /// Whole minor units. Never fractional, never floating point.
    pub minor: i64,
    pub currency: Currency,
}
```

The minor unit is per currency and is **not** always hundredths:

| Currency | Minor digits | 1,000 units is | Why |
|---|---|---|---|
| `USD` | 2 | `minor = 100_000` | cents |
| `IQD` | 0 | `minor = 1_000` | the fils is long out of circulation; dinars are whole |

A currency this table does not know is refused when it is entered, not
guessed at with two digits.

### Customers are billed in their own currency

Each customer carries the currency they are billed in; some in USD, some in
IQD, as the owner asked for. Two consequences, and they are not negotiable:

1. **An amount in one currency is never silently converted to another.** Not
   for a total, not for a chart, not for a sort.
2. **A total across customers of different currencies is therefore not a
   number.** It is one number per currency. Any report that shows "revenue"
   shows it per currency, or it shows a converted figure *and* states the rate
   and the date it used — labelled as a conversion, never as the ledger.

This is the project's "no fabricated data" rule (`CLAUDE.md`) applied to
money. A single mixed total is an invented figure, and an invented figure
about money is the one a person will act on.

### When a conversion really happens

Only when a customer pays in a currency other than the one they were invoiced
in. Then the rate is recorded **on that payment**, at the moment it is taken:

```rust
pub struct Conversion {
    pub from: Currency,
    pub to: Currency,
    /// Minor units of `to` per *one major unit* of `from`, as entered.
    pub rate: i64,
    pub at: i64,
}
```

The rate is stored, never looked up again. A receipt from March must still
reconcile in November, and it cannot if the figure is recomputed at today's
rate. There is no rate feed and no default rate: whoever takes the payment
enters what they actually got.

## What it keeps

| | |
|---|---|
| **Customer** | Who they are, how to reach them, where the service is, what state they are in (`active`, `suspended`, `cancelled`), and — the join to the rest of Nocturne — the device and interface that serves them |
| **Tariff** | A named plan: how many megabits down and, where it is less, up, the price (per megabit or flat), the currency, the billing period |
| **Single charge** | What is charged once and has a price in the list: an installation, a visit, a router. Chosen, it is copied onto the bill and is that bill's from then on |
| **Subscription** | A customer on a tariff from a first day to a last one, once it has one, holding **its own copy** of the agreed megabits and price |
| **Invoice** | A period — or none, for a single charge — its lines, its total, its currency, when it is due, and its state |
| **Payment** | One act of paying, and one receipt with one `R-` number: amount, currency, date, method, who took it, reference. What no bill uses of it stands on account |
| **Settlement** | So much of a payment set against one invoice, with a `Conversion` if the currencies differ. It stands until it is taken back, with a reason, and is kept then too |
| **Deposit** | The customer's money in our drawer, for a router or a dish: its own kind of receipt (`D-`), in no revenue and in no balance, that ends given back or kept (decision 29) |
| **Credit note** | An amount a customer no longer owes, with a **required reason**, its own `CN-` number, and the invoice it credits — or the account, until it is set against an invoice. Not a payment and not an edit |

A subscription copies the price it was agreed at rather than pointing at the
tariff. Raising a tariff must not rewrite what somebody was charged last
year, and an issued invoice is never recalculated — if it was wrong, it is
voided and a new one issued, so the trail shows what happened.

## What it works out

The part an ISP cannot get from a spreadsheet, because it needs the network:

* **Used against sold.** A subscription says 10 Mbit; `monitor`'s interface
  rates say what the customer is actually pulling. Both numbers, and the
  period they cover — a customer at 140% of their plan and a customer at 4%
  are two different conversations.
* **Oversubscription.** What an upstream link or a tower has been sold,
  against what it can carry. Stated as a ratio with both figures, so 3:1 on a
  link that is never busy reads differently from 3:1 on one that saturates
  nightly.
* **Margin.** With a wholesale cost per megabit recorded, what a customer or a
  tower earns after what the bandwidth cost. Per currency, for the reason
  above.
* **Arrears.** Who owes what, and for how long, aged into periods. Per
  currency.

Every one of these is reported with its coverage. A customer whose serving
interface has never been collected has **no** usage figure, not a zero — the
difference between "using nothing" and "we have not looked" is the whole
point, and in a billing dispute it is the difference between a fact and a
guess.

## Rules

* **Nothing here configures a device.** No exceptions; this crate has no
  write path to the network at all.
* **A payment is never invented.** Nothing marks an invoice paid except a
  recorded payment, and nothing adjusts a balance except a recorded entry.
* **Every mutation is audited** (`audit(...)`), because this is money. An
  entry's message is the line other features may repeat — a log search hands
  messages on, and a person's export of the trail carries them; incident
  timelines and the assistant's tools leave the ledger's entries out — so it
  **names a customer by id and carries nothing anybody typed**: no name, no reason (for a state change, a void, a reissue,
  a voided payment or credit note, a credit note itself), no line
  description, no payment method. Those are in the entry's detail, where a
  person reading the trail finds them. What the line does carry can be read:
  an amount has its currency beside it, a date is a day of the business's
  calendar and an invoice is named by its number — never a count of minor
  units, and never a moment in milliseconds. A customer's own entries are
  filed under no device: their record is not part of the history of the
  device that serves them.
* **A customer's personal details are not secrets but are not public either.**
  A phone number, an e-mail address, a postal address, an account code and a
  note never reach a model, under any setting: `nocturne-ai::redact` is for
  device configurations, so the assistant's tools pass on only the fields
  they name. By default they pass on nothing of the ledger at all: no
  customer, no invoice and no total. An operator who switches the assistant's
  `isp_access` setting
  on (off by default) lets it see, per customer, an id, the name, the state,
  the plan and the balance, and invoices by number, state and amount; that is
  the whole of it, and it is written in
  [`assistant.md`](assistant.md).
* **Deleting a customer does not delete their ledger.** A customer is
  `cancelled`; their invoices, payments and credit notes stay, because
  somebody will ask about them.
* **A check and the write it guards are one transaction.** Two requests can
  arrive at the same instant, and "this period is not billed yet" has to
  still be true when the invoice is written.
* **A day is the business's day.** A billing period is a calendar month, an
  invoice falls due on a day, and it is overdue when that day is over. Where
  midnight is, is a setting of the ISP's — never UTC by default of thought,
  and never the zone of whichever browser is open.

---

# What was built

Everything above is the contract and none of it is weakened below. This part
records what `crates/nocturne-isp` actually does, so the UI and the assistant
have something exact to be written against.

## RPC (contract)

Every method is `App::rpc` only, every mutation calls `audit(...)`, and
nothing here touches a device.

| Method | Params | Result |
|---|---|---|
| `isp.currencies` | — | the accepted codes, their minor digits, their scale, and what 1,000 minor units of each is |
| `isp.summary` | — | counts, states, per-currency arrears, what was received in the last 30 days (to one millisecond past now, as `isp.revenue`), usage coverage — **and no personal detail**, which makes it the one method fit to put in front of a model |
| `isp.customers` | `{query?, state?, currency?, tower?, device_id?, limit?, cursor?}` | `{customers, matching, next_cursor}`, by name. `cursor` is the `next_cursor` of the page before (decision 20); the count and the page are read together |
| `isp.customer.get` | `{id, invoices?}` | the customer (with `state_since`: when the account came into its state, null for one that never left it), their subscriptions, `billing` — `{today, plans, unbilled}`: per plan its first and last day, `billed_to`, the `next` stretch to bill it for and what of it is on no bill (decision 21) — their invoices, their balance per currency (`outstanding`, `on_account`, `credit_on_account`, `overpaid` — none netted against another), `next_bill` — the single charges that wait for their next bill (decision 32) — `deposits`, and their usage row. The customer carries `promise`, the day they said they would pay (decision 31) |
| `isp.customer.save` | `{id?, code?, name?, currency?, phone?, email?, address?, site?, device_id?, interface?, tower?, location?, tags?, notes?}` | `{customer, created, warnings}` |
| `isp.customer.state` | `{id, state, reason?, last_day?}` | `{customer, was, ended, device_changed: false, note}`. Cancelling ends the plans that still run, on `last_day` — today when none is given, never a day to come — and `ended` is what each leaves to settle, as `closing` below (decision 22). `last_day` with any other state is refused (`invalid`) |
| `isp.customer.promise` | `{id, day?, note?}` | the customer. `day` (`2026-01-08`) is the day they said they would pay, today or later; no `day` takes the promise off (decision 31) |
| `isp.next_bill.add` | `{customer_id, description, amount}` | `{customer_id, charge, next_bill}`: one charge that goes onto their next bill, once (decision 32). Refused (`conflict`) for a cancelled account, and (`invalid`) in a currency they are not billed in |
| `isp.next_bill.remove` | `{customer_id, id}` | the same, with what was taken off |
| `isp.customer.delete` | `{id}` | refused (`conflict`) once there is one invoice, payment, deposit or credit note, void ones included |
| `isp.tariffs` | — | each tariff with its period price and how many subscriptions were agreed on it |
| `isp.tariff.save` | `{id?, name?, description?, mbit?, upload_mbit?, unit?, price?, period?}` | `{tariff, period_price, created, subscriptions_unaffected}` |
| `isp.tariff.delete` | `{id}` | refused while an active subscription is on it |
| `isp.charges` | — | the single charges of the price list, by name: `{id, name, price}` |
| `isp.charge.save` | `{id?, name?, price?}` | `{charge, created}`. One price to a name in each currency (`conflict`). What stands on a bill already keeps its own price |
| `isp.charge.delete` | `{id}` | `{deleted, name}` |
| `isp.subscriptions` | `{customer_id?, tariff_id?, state?}` | each with its `first_day` and `last_day` (null while it has none, and for terms that never had a day), `end_reason`, its monthly-equivalent price, and whether that division was exact |
| `isp.subscription.create` | `{customer_id, tariff_id, mbit?, upload_mbit?, price?, unit?, period?, first_day? \| started_at?, note?, charges?}` | `{subscription, ended: null, charges, warnings, note}` — `charges` is a list of `{description, amount}` that go onto their next bill with it, or the whole sale is refused (decision 32); the agreed figures are copied in |
| `isp.subscription.amend` | `{id, tariff_id?, mbit?, upload_mbit?, price?, unit?, period?, first_day? \| from_at?, note?}` | `{subscription, ended, warnings, note}` — the old terms end, the new ones start on `first_day`. With `tariff_id` the name, megabits, price, unit and period are that tariff's, except for what is given beside it (decision 23). Refused (`invalid`) for a negative price, like a new subscription, for a day before the subscription started, and for a unit or a period that changes with no price said. With no day: today, or the plan's start if it has not begun (decision 19) |
| `isp.subscription.end` | `{id, last_day? \| ended_at?, reason?, undo?}` | the subscription, with `closing` — `{subscription_id, tariff_name, first_day, last_day, billed_to, unbilled, beyond}`: the days a final bill is for, and each bill that charges for days after the last one, with what it charged for them — `taken_back` (terms that were to follow it), `between` (`{subscription_id, tariff_name, first_day, last_day, days}` or null: days on no terms, decision 19) and `warnings`. `last_day` may be a day still to come. Refused (`invalid`) for a day before its first. With no day: today, or the plan's start if it has not begun. `undo: true` takes the end back (decision 19) |
| `isp.links` | — | the upstream links and tower feeds |
| `isp.link.save` | `{id?, name?, description?, device_id?, interface?, tower?, capacity_mbit?, cost_per_mbit?, clear_cost?, cost_period?}` | `{link, created}`. A field left out keeps what is stored, so taking a figure off again is said outright: `capacity_mbit: 0` for the capacity, `clear_cost: true` for the wholesale cost (refused, `invalid`, together with `cost_per_mbit`). No cost is no margin, not a margin against a cost of nothing |
| `isp.link.delete` | `{id}` | `{deleted, name}` |
| `isp.invoices` | `{customer_id?, state?, currency?, since?, until?, limit?, cursor?}` | invoices with their derived settlement, newest period first. `since`/`until` select invoices whose period overlaps `[since, until)`: a period is half-open, so one month's bounds list that month and not the one before. `cursor` is the `id` of the last invoice of the page before (decision 20) |
| `isp.invoice.get` | `{id}` | the invoice, its status, what is paid, what is outstanding, and its `payments`: each with its own `settles`, of which those naming this invoice are what it paid here, what was taken off again included |
| `isp.invoice.draft` | `{customer_id, month \| first_day + last_day \| period_start + period_end, subscription_id?, charge?, allow_empty?, dry_run?}` | `{invoice, skipped, warnings, earlier, dry_run}`. `month` is `"2025-10"`, a month of the business's calendar (decision 13); `first_day` and `last_day` are both charged. `subscription_id` bills one plan alone, and with no period its next one (decision 21). `charge {description, amount}` is one line beside the plans or, with no period and no plan, a bill of its own for no period; `allow_empty` a draft with no lines. `dry_run` writes nothing and is what the draft would say. A plan that is not charged is in `skipped` with a `code` (`billed`, `own_period`, `currency`), its reason, the quarter or year of its own that would charge it (`own_period`) and the bill its days are on (`on`); `earlier` is the days before the period that are on no bill either. A refusal carries `details {reason, invoice_id, number, skipped, unbilled}`, so that a screen can offer the way on beside it |
| `isp.invoice.run` | `{month \| first_day + last_day \| period_start + period_end, customer_ids?, suspended_ids?, dry_run?, issue?, date_confirmed?}` | `{period_start, period_end, first_day, last_day, utc_offset_minutes, dry_run, considered, not_reached, drafted, issued, invoices, skipped, totals, warnings, note}`: a per-customer preview (default) or the invoices it wrote, with what each plan is charged and for which days, and what is charged `once` (decision 32); everyone left out, by name, with a `code` and why, the plans passed over (`skipped_subscriptions`) and the days no bill has (`unbilled`); and the totals per currency. Everybody who had a plan in the period, and whom a shutdown kept it from (decision 16) |
| `isp.invoice.line.add` | `{invoice_id, description, amount}` or `{invoice_id, round_to}` | drafts only. `round_to` is the line that rounds this draft, to so many minor units (1 to 10,000), whatever the setting says; it replaces the rounding the draft had (decision 25) |
| `isp.invoice.line.remove` | `{invoice_id, line_id}` | drafts only |
| `isp.invoice.issue` | `{id, due_at?, issued_at?, date_confirmed?}` or `{ids, dry_run?, due_at?, issued_at?, date_confirmed?}` | the frozen invoice, with its number. `due_at` is read as a day and may be the day of issue (decision 15). Refused (`invalid`) when the lines come to less than nothing (decision 18). With `ids`, several drafts in one go, a preview unless `dry_run` is `false`: `{dry_run, considered, not_reached, issued, invoices, not_issued, totals, warnings, note}` (decision 24). Dated by this computer's clock, it may be refused until somebody says the date is right (decision 30) |
| `isp.invoice.void` | `{id, reason}` | the void invoice; the reason is required. Refused (`conflict`) while a recorded payment or an issued credit note stands against it |
| `isp.invoice.reissue` | `{id, reason}` | `{voided, draft, note}`; refused whenever the void would be |
| `isp.payments` | `{customer_id?, invoice_id?, since?, until?, state?, method?, taken_by?, limit?, cursor?}` | the payments, void ones included, newest first, each with its `number`, `taken_by`, its `settles` and what of it is `on_account`. `invoice_id`, `settled`, `settled_exact` and `conversion` say the same of a payment that stands whole against one bill, and are empty otherwise. `invoice_id` as a filter finds what stands or ever stood against that bill. `cursor` is the `id` of the last payment of the page before (decision 20) |
| `isp.payments.totals` | the filters of `isp.payments` | what all of them come to, whatever page is on screen: `{received, payments, by_method, by_person, kept_deposits, deposits_taken, deposits_given_back, deposits_held}`, each a figure per currency (decision 28). `by_method` and `by_person` are the ways and the people to choose from, each worked out without its own filter |
| `isp.payment.record` | `{customer_id, settles? \| invoice_id?, amount, currency?, method, reference?, taken_by?, note?, at?, conversion?, date_confirmed?, dry_run?}` | `{dry_run, payment, split, left, pays_all, invoice, warnings}`. `settles` is `"oldest_first"` or a list of `{invoice_id, amount?}`; nothing is money on account (decision 28). `split` is every unpaid bill of theirs with what this pays of it, `left` what no bill takes, `pays_all` what all the bills asked about come to in the currency of this payment. With `dry_run` nothing is written, and `amount` and `method` may be left out |
| `isp.payment.settle` | `{id? \| customer_id?, currency?, settles?, amount?, conversion?, dry_run?}` | `{dry_run, customer_id, payments, split, on_account, left, pays_all, warnings}`: money that stands on account, of one receipt or of all a customer has in one currency, set against their bills — the oldest first when none is named |
| `isp.payment.take_back` | `{id, settlement_id?, reason}` | `{payment, settlements, invoices}`: what was set against a bill, or all of it, stands on account again. The reason is required and kept with the settlement |
| `isp.payment.void` | `{id, reason}` | the void payment, and with it everything it had settled; it is never deleted. The payment a kept deposit became, voided, is a deposit that is held again |
| `isp.deposits` | `{customer_id?, state?, since?, until?, limit?, cursor?}` | the deposits, newest first; `since` and `until` are of the day they were taken; `state` is `held`, `given_back`, `kept` or `void` |
| `isp.deposit.take` | `{customer_id, amount, held_for?, method, reference?, taken_by?, note?, at?, date_confirmed?}` | the deposit, with its number |
| `isp.deposit.give_back` | `{id, at?, by?, note?, date_confirmed?}` | the deposit, given back: when, and by whom |
| `isp.deposit.keep` | `{id, reason, at?, date_confirmed?}` | `{deposit, payment}`: it is ours from now on, and stands on their account |
| `isp.deposit.reopen` | `{id, reason}` | `{deposit, voided}`: it was not given back, or not kept, after all, and is held again. How it had ended stays in `undone`, with the reason |
| `isp.deposit.void` | `{id, reason}` | the void deposit: it was never taken. Only one that is held |
| `isp.credits` | `{customer_id?, invoice_id?, since?, until?, state?, limit?, cursor?}` | the credit notes, newest first. `cursor` is the `id` of the last credit note of the page before (decision 20) |
| `isp.credit.issue` | `{customer_id, invoice_id?, amount, reason, note?, at?, date_confirmed?}` | `{credit, invoice?, warnings}`. Dated by the clock, it may ask (decision 30) |
| `isp.credit.allocate` | `{id, invoice_id}` | `{credit, invoice, warnings}` — a note that was issued on the account, set against one invoice; once only |
| `isp.credit.void` | `{id, reason}` | the void credit note; the debt it cancelled comes back |
| `isp.arrears` | `{customer_id?}` | one aged report **per currency**, plus who owes what — `customers`, in the order to work through (decision 31), each with their `code`, `phone`, `address`, `tower`, the part that is `overdue`, their `promise`, and, beside it, what they have `on_account` and in `deposits` — and — never netted against it — `overpaid` per currency and `customers_overpaid`, who is in credit |
| `isp.revenue` | `{since, until?, convert?}` | issued and received per currency (a payment once, on the day it came, whatever it settled and when; a deposit never, until it is kept), what is outstanding, and a converted figure only if the caller supplied the rates. The window is `[since, until)`; with no `until` it ends one millisecond past now, so what was written this instant is counted (the same for `isp.usage` and `isp.capacity`) |
| `isp.usage` | `{customer_id? \| filters, limit?, cursor?, since?, until?}` | used against sold, with coverage per row and counted per reason, for one page of the customers `isp.customers` would list with the same filters and cursor: `customers` is how many are in it, `matching` how many there are in all, and `next_cursor` where the next page begins. Every count is of the page (decision 6) |
| `isp.capacity` | `{link_id?, tower?, since?, until?}` | sold against capacity as a ratio with both figures, and what is measured |
| `isp.margin` | `{link_id?, tower?, customer_id?}` | revenue per currency, the wholesale cost, and the margin **in the cost's currency only** |

Events: `isp.changed {kinds}` for the records (`customers`, `tariffs`,
`subscriptions`, `links`, `charges`, `credits`), `isp.invoices.changed {change, ids, customer_ids}`
(`drafted`, `issued`, `voided`, `updated`; the `issued` one also carries
`currency`, `total_minor` and `due_at`),
`isp.payments.changed {change, ids, customer_ids, invoice_ids}`
(`recorded`, `settled`, `taken_back`, `voided`; `invoice_ids` is every bill
that reads differently for it),
`isp.deposits.changed {change, ids, customer_ids}` (`taken`, `given_back`,
`kept`, `reopened`, `voided`) and
`isp.credits.changed {change, ids, customer_ids, invoice_ids}`
(`issued`, `allocated`, `voided`). Reads publish nothing.

A real billing run publishes `isp.invoices.changed` once for the drafts it
left (`drafted`) and once for the invoices it issued (`issued`), and neither
for an empty list. Issuing several drafts in one go publishes one `issued`
for all of them. Neither carries `currency`, `total_minor` or `due_at`: those
are one invoice's.

A credit note changes what an invoice or a balance reads, so each of its
three mutations publishes a second event on a topic the screens already
follow: `isp.invoices.changed {change: "updated"}` naming the invoice the
note stands against, or — for a note on the account, where no invoice moved —
`isp.changed {kinds: ["credits"]}`. A screen that refetches on `isp.changed`,
`isp.invoices.changed` and `isp.payments.changed` therefore needs nothing
new to stay right.

Settings section `isp`: `payment_terms_days` (14), `arrears_buckets`
(`[30, 60, 90]`), `usage_basis` (`greater`), `usage_window_hours` (24: how far
back a figure looks when no window is asked for — an older latest reading is
`no_recent_reading`, decision 6; one hour at the least),
`invoice_number_prefix` (`""`), `utc_offset_minutes` (`0`, `-720..=840`: the
business's calendar, decision 13), `bill_rounding` (`{}`: per currency, what a
bill is rounded to, decision 25). They are read and saved with the core's
`settings.get` / `settings.set {section: "isp"}`. `bill_rounding` is checked
as it is saved: a currency this feature knows, and a whole number of its minor
units from 0, which is off, to 10,000 — an object is merged key by key, so 0
is also how a currency is taken out again. The offset's range is checked where
it is used, and while it is out of range every method that bills, ages or
reads an invoice is refused (`invalid`) with a message naming the setting. In
the interface they are the ISP screen's own Settings tab, where the calendar
comes first and one button sets it to the offset of the computer the page is
open on.

Storage: `isp_customer`, `isp_subscription`, `isp_invoice`, `isp_payment`,
`isp_settlement`, `isp_deposit` and `isp_credit` are this feature's own tables,
created with `CREATE TABLE IF NOT EXISTS` through `store.with` (a feature cannot
add a core migration). Tariffs, links and the single charges of the price list
are document collections. A payment written before settlements existed is given
its one when the books are opened (decision 28). **No money column is a REAL**, every amount
is an INTEGER of minor units with its currency in a column beside it, and a
test reads the schema back to keep it that way. TypeScript:
`ui/src/api/types/isp.ts`.

## Decisions this needed, that the contract did not settle

1. **A rate is applied in whichever direction it was quoted.** `Conversion`
   is exactly as specified, and `rate` is minor units of `to` per one major
   unit of `from`. A dinar payment against a dollar invoice is therefore
   recorded as `{from: USD, to: IQD, rate: 1320}` — the rate a person
   actually quotes — and the settled amount is worked out by **dividing**:
   `33,000 IQD × 100 ÷ 1,320 = 2,500` minor USD, exactly. Storing the
   opposite direction instead would need 0.00076 USD per dinar, which in an
   integer rate is zero, and the payment would settle nothing. So
   `Conversion::apply` multiplies when the amount is in `from` and divides
   when it is in `to`, and refuses an amount in a third currency. What the
   payment settles is computed once, at that moment, and stored on it
   (`settled`, `settled_exact`); nothing recomputes it.
2. **An invoice may be issued with a date in the past** (`issued_at`), never
   in the future. An ISP migrating a year of paper invoices into Nocturne
   would otherwise have to enter them as if they were new, which is a worse
   lie than a backdated record. `due_at` may not fall on a day before the
   day of issue (decision 15).
3. **A plan is counted in whole days of the business's calendar.** A day
   belongs to one agreement: the first day of a plan counts whole whatever
   the hour it was sold at, its last day counts whole, and on the day of an
   amendment the new terms count. A plan in force on 24 of December's 31
   days at 35,000 is charged 27,097, and whoever is handed the bill can do
   that sum on paper. (This replaces a share of the milliseconds. Its lines
   said "24 of 31 days" and charged for 23 days and some hours, which nobody
   could work out again, and a year sold in the afternoon for 380,000 came
   to less than 380,000.) The line carries the arithmetic (`prorated`, with
   `whole_days: true`). **Bills that exist, drafts too, stay as they are
   written**: a line from before says `whole_days: false` and is not worked
   out anew.

   What a period charges depends on what a plan is sold by:
   * **A period of the plan's own kind** — a calendar month; a month, a
     quarter or a year from any day to the day before the same date; or two
     moments 28–31, 89–92 or 365–366 days apart — charges its price, or the
     days of it the plan was in force for.
   * **A monthly plan is charged for any other days as well**, month by
     month: seven days of December are seven thirty-firsts of its price.
     This used to be refused. But a customer who leaves on the 20th, or
     wants to pay up to today, needs exactly that bill, and a day of a month
     that has thirty-one is not an invented average.
   * **A quarterly or yearly plan is charged by a quarter or a year of its
     own and by nothing else**, counted from its first day that is on no
     bill, and only when the period holds all the days it was in force in
     it. What a month of a yearly price costs is something nobody agreed, so
     it is not worked out here: the plan is in `skipped` with the code
     `own_period` and the quarter or the year that would charge it.

   **The parts of one plan are rounded together.** A plan whose megabits
   were amended part of the way through a period at the same price is two
   subscriptions and two lines, and rounding each alone can make them come
   to a minor unit more than the price that was agreed (12.51 + 12.51 for a
   plan of 25.01). Each such part is instead what the plan has cost up to
   the end of that part, less what the earlier parts were charged: the lines
   add up to exactly what the plan would have cost un-amended, no part is
   more than one minor unit from its own share, none is negative, and each
   line's `basis` says so. Parts at different prices are different
   agreements, with no single figure to add up to, and are each rounded
   alone. What is rounded together is a *run*: parts of one plan that follow
   one another with no day between them, at one price and in one month,
   quarter or year. A change of price or a gap ends the run and the next
   begins after it, so a plan repriced on the 11th and given more megabits
   on the 16th is one part at the old price and one run at the new.

   A month that is billed on **several** bills is not rounded across them:
   each is worked out from its own days, so that whoever holds one can check
   it without the others. Together they can differ from the price by half a
   minor unit for each bill — at most one dinar for a month in two parts —
   and a month on one bill never does.
4. **Voiding an invoice that has a recorded payment or an issued credit note
   against it is refused**, and so is reissuing it, which begins with the
   void. With a payment, the void would hide money that really came in. With
   a credit note, it would leave a numbered document the customer was given
   issued against nothing: what it wrote off would stop counting in every
   figure, with no reason recorded. Each is voided first, with its own
   reason, and every record stays. A credit that should carry over to a
   replacement invoice is issued against the replacement once that is
   issued; nothing moves it there silently.
   A payment does not have to be voided for it: taking it off the bill
   (`isp.payment.take_back`) is enough, and the money stays received.
5. **What no bill uses of a payment is money on account**, kept in the
   currency it arrived in and reported as `on_account` in the customer's
   balance. A rate on a payment that settles nothing is refused: there is
   nothing to convert it towards yet, and the rate is asked for when it is
   set against a bill (decision 28).
6. **Which direction is "usage" is a setting** (`usage_basis`: `greater`,
   `in`, `out`), because it depends on which side of the link the serving
   interface is, and every figure says in `basis` which it used. A usage
   figure is `null` unless `coverage == "measured"`, and `Coverage`
   distinguishes ten states, including the one that matters most in a
   dispute: `interface_never_collected` ("nobody has looked") against
   `no_rate_yet` ("the interval could not be measured"). Three rules keep
   a figure from claiming more than was measured:
   * **The greater of two rates needs both.** While one direction could not
     be measured the other may be the smaller, so `greater` with one
     direction missing is `no_rate_yet`, not the one that was measured —
     over a window too, where samples in one direction only are a gap in
     the rate and not a window with nothing in it (`no_samples_in_window`
     is kept for that). The row's `coverage_note` names the missing
     direction.
   * **A latest reading is only current inside the usage window.** The
     monitor keeps a device's rows from its last poll that read them, for as
     long as the device stays unreachable, so with no window asked for, a
     reading older than `usage_window_hours` is `no_recent_reading` and its
     note says how old it is. A current one carries the moment it is from
     (`used.at`), and the screen shows it.
   * **A report says what part of the estate it covers.** `isp.usage` reads
     one page of customers; `matching` is how many the filter matches in
     all, and `customers`, `measured`, `without_usage` and every per-reason
     count are of that page. A report of more than one page is read page by
     page (`next_cursor`), never mistaken for the whole.
7. **Margin is only worked out in the currency the wholesale cost is in.**
   Revenue behind a tower can be in several; the others are returned
   untouched in `unconverted`, with a note saying so, rather than converted
   at a rate nobody entered.
8. **`IQD` has 0 minor digits**, as this specification settles, which is a
   deliberate departure from ISO 4217's 3. The currency table
   (`money::CURRENCIES`) is a fixed list of 21 codes including three-digit
   ones (`JOD`, `KWD`, `BHD`, `OMR`) so that nothing can assume hundredths;
   currencies whose everyday practice and ISO's minor unit disagree the way
   the dinar's does are deliberately absent rather than guessed at. Adding one
   is a line in that table and a decision recorded beside it.
9. **A customer's currency cannot be changed once they have a ledger or a
   plan.** The ledger is their invoices, payments and credit notes — a
   credit note on the account is a numbered document in the old currency
   like any other. It can be corrected before anything is billed or agreed;
   afterwards it is a new account, because otherwise one customer's books
   would hold two currencies with nothing saying which figure was which. A
   subscription, running or ended, blocks the change as well: a plan is
   invoiced in the currency it was agreed in, so a customer whose currency
   moved from under their plan would be left out of every billing run. A
   customer who has a plan and no ledger can be deleted and created again.
10. **The assistant reads the ledger only when a person lets it.**
    `isp.summary` carries counts, states and per-currency money and no name,
    code, phone number, email address, street or note; a test fails if any
    of those appear in it. While the assistant's `isp_access` setting is off,
    which is the default, no method of this feature is reachable from any
    assistant tool, `isp.summary` included: the model gets nothing of the
    ledger, not even a total. With it on, the assistant's ledger tools read
    `isp.summary`, `isp.customers`, `isp.subscriptions`, `isp.arrears` and
    `isp.invoices`, and pass on an allow-list of fields (never contact
    details, codes or notes); the methods themselves are unchanged and no
    method of this feature that writes is reachable.
11. **Every check-then-write is one transaction** (`db::atomically`, over the
    core's `Store::transaction`). `App::rpc` runs handlers on several threads,
    so two operators — or one request and its retry — can land at the same
    instant. Drafting (and each customer of a billing run), adding or
    removing a line, issuing, voiding, reissuing, recording or voiding a
    payment, issuing, allocating or voiding a credit note, deleting a
    customer, changing their currency or state, and creating, amending or
    ending a subscription each read what they check and write what they
    decide with nothing able to run in between; the store has one connection
    and the transaction holds it. An invoice or credit note number is taken
    inside the same transaction as the document that carries it, so a call
    that is refused takes no number with it and the sequences have no holes.
    Of two calls that collide, one succeeds and the other is refused with
    the ordinary message (`conflict`: already billed, already issued, already
    void; `invalid`: more than was ever charged) — the second is never told a
    number that no document has. Tariffs and links are documents in the
    core's collection and are not covered: a subscription copies a tariff's
    figures when it is created, so nothing in the ledger depends on one
    afterwards.
12. **Money in a customer's favour is reported, and never netted.** An issued
    invoice settled beyond its total — a credit note on one already paid, or
    a payment larger than its bill from before decision 28: what is too much
    for a bill stands on account now — leaves the difference standing to the
    customer's favour. That figure is `overpaid` in the customer's balance
    (with `invoices_overpaid`) and in `isp.arrears` (`overpaid` per currency,
    `customers_overpaid` per customer), in the invoice's currency. It is not
    subtracted from `outstanding` anywhere: nothing has set it against
    another invoice, and a report that netted it off would be asserting an
    allocation nobody made. The same holds for the two on-account figures,
    and for the list of who to ring, which shows the money that is here
    beside what is owed, with "Set against their bills" next to it.

13. **The business has one calendar, and it is a setting.**
    `utc_offset_minutes` is how far the business's clock is ahead of UTC, in
    minutes: `180` for Baghdad, `-240` for UTC−4, `0` by default. It is a
    **fixed offset, not a zone: daylight-saving rules are not modelled.** A
    business that moves its clocks keeps its books on standard time all
    year, or changes the setting when the clocks change. It decides four
    things, and nothing else in this feature asks "which day?" of anything
    but it (`calendar::Calendar`):
    * **where a month begins and ends.** `month: "2025-10"` on
      `isp.invoice.draft` and `isp.invoice.run` is October from the first
      moment of the 1st in that calendar to the first moment of 1 November.
      Naming the month is the way that cannot go wrong; a caller who sends
      `period_start`/`period_end` instead is taken at their word, and those
      have to be instants of the same calendar or a plan that "starts on the
      1st" is billed three hours of the month before (east of UTC) or loses
      the first hours of its own (west);
    * **which day a due date falls on**, when an invoice is issued;
    * **what today is**, when something asks whether that day is over
      (decision 15);
    * **which year a number is counted in**: an invoice issued, or a credit
      note agreed, in the first hours of 1 January is numbered in the new
      year wherever UTC still is.

    **An invoice remembers the calendar it was written in**
    (`utc_offset_minutes` on the invoice, set when it is drafted; `0` on
    invoices from before the setting, which is how they were billed). Its
    period, its lines' periods, its issue date and its due date are days of
    *that* calendar for as long as it exists, so changing the setting moves
    no date on a document a customer has already been given. A reissued
    invoice's replacement keeps the original's.

    For the interface, which must use the same offset for what is typed and
    what is shown: a typed date `Y-M-D` is the instant
    `Date.UTC(Y, M-1, D) - utc_offset_minutes * 60000`; an instant is shown
    by adding `utc_offset_minutes * 60000` and reading the UTC fields. The
    offset is the setting for anything new (a subscription's start, a
    payment's date, a report's window, a month) and the invoice's own for
    the dates on an existing invoice.
14. **A day is billed once.** A draft for a period is refused (`conflict`,
    naming the invoice, its days and whatever is on no bill yet) when the
    customer already has an invoice that is not void whose period is
    identical, or is **the same kind of period and overlaps**: a month a day
    or a fortnight away from one already billed is that month typed wrong,
    and is refused rather than billed for the day that is left. The kind is
    written on the invoice when it is drafted (`span`: `monthly`,
    `quarterly`, `yearly`, `days`, `charge`), because the length does not
    say it: 1 to 28 December is as long as a February and is not a month. An
    invoice from before is read by its length, as it was when it was
    written. A quarter therefore overlaps its three monthly invoices freely,
    and bills only the quarterly plan.

    **Any other overlap is decided plan by plan and day by day.** Days of a
    plan that are on a bill already are left out of the line, and `warnings`
    names the bill they are on; a period in which every day is on a bill is
    refused. So a bill for 1 to 25 December leaves 26 to 31 for the month's
    run, and nobody pays for a day twice whichever of the two was made
    first. A refusal because of a bill says what that bill does not cover: a
    plan that was sold after it was made, with its days (`unbilled`), and one
    that is sold by the quarter or the year, with the period of its own that
    is on no bill (`skipped`). A bill for one plan alone
    (`for_subscription`) and one for no period (`charge`) stand in the way
    of no period: only the days they charge are taken.

    Both periods are compared **as days of the calendar each was written
    in** (decision 13): October billed under one offset is still October
    after the offset is changed, and the November that follows — whose first
    hours were, in milliseconds, inside the old October — is not, and is
    billed in full. The check and the write are still one transaction
    (decision 11).
15. **A due date is a day, and an invoice is overdue when that day is
    over.** Not at the instant in `due_at`, and not on the due day at any
    hour: an invoice due on the 15th reads `issued` throughout the 15th and
    is `overdue`, by one day, throughout the 16th. The due day is the day
    `due_at` falls on in the invoice's own calendar; "today" is the
    business's calendar as it is now set. One function answers the question
    (`Calendar::days_overdue`) and the invoice's `status` and
    `days_overdue`, the arrears report's `overdue`, `not_yet_due`, bands and
    `oldest_days`, and `isp.summary`'s `invoices.overdue` all ask it, so
    they cannot disagree about whether an invoice is late or by how many
    days. `due_at` defaults to whole days after `issued_at`
    (`payment_terms_days`); a caller's `due_at` may be any instant of the
    day meant, may be the day of issue, and is refused (`invalid`) on a day
    before it.
16. **A billing run names everybody who had a plan in the period.** With no
    `customer_ids` it looks at every active account — not a page of them —
    and at whoever else had a plan on a day of it, and each is either in
    `invoices` or in `skipped` with the reason: `considered` is how many it
    looked at and the two lists always add up to it. It used to look at
    active accounts only and say that it listed everybody it left out:
    customers who were cancelled or suspended before the run were in neither
    list, and a month that should have come to 300,000 came to 267,156
    without a word. So:
    * **a cancelled account is billed to its last day like any other.** When
      one of its plans has no last day — an account cancelled before
      cancelling ended the plans — it is left out as `open_plan`, because
      nobody can say how far to bill it;
    * **a suspended account is left out by name**, with since when it is
      suspended and what its invoice would be (`would_be`), and is billed
      when it is in `suspended_ids`: a tick in the preview. Whether the time
      somebody was cut off is charged is decided by a person, customer by
      customer, and never by a customer's not being mentioned;
    * a customer whose plans were in force and could not be charged (a
      yearly plan in a month) is told *that* reason, in the message and as
      `skipped_subscriptions`, and never that "none of them [were] in
      force"; that sentence is kept for an active account with no plan in
      force in the period;
    * whoever is named in `customer_ids` is billed whatever the state of the
      account, and once however often they are named.

    `skipped` says why in a word as well (`code`: `suspended`, `open_plan`,
    `billed`, `own_period`, `currency`, `nothing`, or `refused` for anything
    else), so that a screen can put what somebody has to decide before what
    needs nothing. `billed` needs nothing only when every day is: the row
    carries `unbilled` and `skipped_subscriptions` as the refusal does
    (decision 14), and the screen keeps a customer with either among those
    somebody has to decide about, with the draft of those days beside it.
    Once the first draft is written nothing stops the run before its audit
    entry: a draft that could not be issued stays in `invoices` as a draft
    with `not_issued` saying why, and anything about the run as a whole is
    in `warnings`.

    **A run that writes is in the trail before its first draft.** Each
    customer is billed in a transaction of its own, so a run cut off part way
    — the process killed, the power gone — leaves numbered invoices behind
    it. They are never invoices the trail knows nothing about:
    `isp.invoice.run.start` says what the run set out to do (the period, how
    many customers, whether it issues) before anything is written, and the
    closing `isp.invoice.run` entry carries the same `run` id. The one way a
    run stops early is **between two customers, when Nocturne is shutting
    down** — the only place it can stop and still say exactly whom it reached.
    It then writes its closing entry, says in `warnings` that it stopped, and
    counts in `not_reached` whom it never looked at; nothing was written for
    them, and the next run bills them and lists the rest as billed already.
    `considered` is then how many it looked at, and still `invoices` plus
    `skipped`. The loop never awaits, so a request dropped part way cannot
    end it anywhere else.
17. **A figure nobody could have meant is refused where it is entered.** One
    entry may be at most 1,000,000,000,000,000 minor units either side of
    zero (`money::ENTRY_LIMIT_MINOR`: ten million million dollars), and one
    plan or link at most 1,000,000,000 Mbit/s (`model::MBIT_LIMIT`). That
    covers a payment and what it settles after conversion, a credit note, a
    line and the invoice total it makes, a tariff's price, an agreed price
    and the period price it multiplies out to, and a wholesale cost;
    refusals are `invalid`. The reason is what such a row does afterwards:
    balances, arrears and revenue are sums over the ledger. Those sums are
    also taken so that they **cannot overflow in the database** — each in
    two halves that are put back together in Rust (`db::halves`,
    `db::whole`) — so that rows from before the limit, or more rows than a
    ledger has, end in the ledger's own refusal ("overflows the ledger's
    64-bit minor units") and never in an internal database error. The limit
    applies to what comes in, never to what is read back.
18. **An invoice never reads `paid` without a payment, and cannot be issued
    for less than nothing.** `paid` needs money to have arrived, so an
    issued invoice whose lines come to exactly nothing (a month given away
    as a line on the invoice) is `issued`, is never overdue, and is in no
    arrears figure; `credited` likewise needs a credit note. A draft whose
    lines come to *less* than nothing is refused at issue (`invalid`): an
    invoice asks for money, and what a customer is owed is a credit note,
    which carries its reason.
19. **A plan has a last day, and it can be taken back.** What is asked for
    is the last day somebody is charged for (`last_day`), because that is
    what a customer says and what the bill has to show; `ended_at` is the
    same as a moment, for a caller that has one. It may be a day still to
    come, and the plan goes on, and is `active`, until then. A plan that
    ends today is over from that moment — its megabits are free and its
    tariff can be put away — and today is still charged whole.

    **A plan never covers less than no time.** A last day before the plan's
    first, an `ended_at` before its `started_at` and an amendment from
    before it are refused (`invalid`); the first moment of the plan is
    allowed in both — a plan that never ran, and terms corrected from the
    very start. **With no day given, both mean today, or the plan's start if
    that is still to come.** A plan sold today to start on the first of next
    month has not begun: ending it "now" would end it before it started, so
    it ends where it would have begun, and the new terms of an amendment
    replace the old from that same day. A plan that ended at the moment it
    started was taken back: it was in force on no day, a draft neither
    charges it nor lists it in `skipped`, and its row has no last day.

    **An end takes with it what was to follow.** Terms agreed for after the
    last day are taken back in the same transaction and named in
    `taken_back`: left as they were, somebody who left on the 20th would be
    billed again from the 1st. An end named before an amendment stands for
    the new terms too.

    **New terms for a day still to come count from that day.** Until then the
    old terms and the new ones are both listed as active, and it is one plan:
    `isp.usage`, `isp.capacity`, `isp.margin` and the number of plans in
    `isp.summary` and `isp.customer.get` are made from the old terms alone. A
    plan that is sold and has yet to begin replaces nothing, and counts from
    the day it is sold, as a tower's capacity has to.

    **Terms put in before a change that is agreed already come between.** Home
    50 from 1 February and then twenty megabits from today are one plan on
    three sets of terms: the ones of today count until 31 January, and the
    change of February now amends those (`amends`) and not the ones before.

    **`undo: true` takes an end back**, and the plan goes on as if none had
    been named. It is refused (`conflict`) when the plan has no end, when
    other terms have taken its place already — two plans would then charge
    for the same days — and while the account is cancelled.

    An account closed from before an amendment, by mistake, leaves days
    between: the old terms end on the last day that was named, and the new
    ones, let go on again, begin where they always did. The answer names
    those days in `between`, with the terms that had them, and taking back
    the end of those as well gives them the days up to the new terms and no
    further. The screen offers that in the same dialog, and afterwards in the
    row of the earlier terms.
20. **A page continues after a row, not after a count of rows.** The
    invoices, payments and credit notes are listed newest first, so whatever
    is written between two page requests — a billing run's drafts, a payment
    being recorded — sorts in front of the page already read, and an offset
    would hand part of that page back; a customer deleted from the first
    page of a list by name would make an offset skip one. So `isp.invoices`,
    `isp.payments` and `isp.credits` take as `cursor` the `id` of the last
    row of the page before — none of those rows is ever deleted or changes
    its place in the order, so its id is the whole position — and
    `isp.customers` (and `isp.usage`, which pages the same list) gives a
    `next_cursor` that carries the last customer's name and id, because a
    name can change and a customer with no ledger can be deleted. A page
    begins strictly after that position in the list's own order. A count of
    rows, which is what the cursor used to be, is refused (`invalid`) rather
    than read as a position. A list that is an array says there may be more
    by being a full page; `isp.customers` and `isp.usage` read one row more
    than they return and say so with `next_cursor`.
21. **What is on no bill is the engine's answer.** `isp.customer.get` says,
    plan by plan, how far it is billed, what to bill it for next and which
    days of it are on no bill, so that a screen proposes a bill without a
    calendar of its own. Four things about it are choices:
    * **a proposal keeps to one kind of period.** A year that was moved to
      monthly terms after four months is proposed for those four months, by
      their days, and then month by month: the whole year would charge eight
      months ahead on terms that are paid by the month;
    * **today counts.** While a plan goes on, what is on no bill runs to
      today inclusive; once it has a last day, to that day, also when it is
      still to come;
    * **a plan answers from the month it was entered in.** Whoever comes
      over from a paper book is entered with a first day of long ago, and
      proposing those years would be bills somebody has paid. So bills are
      *proposed* from the calendar month the plan was entered in — for a
      quarterly or a yearly plan, from the quarter or year of its own that
      was running then — or from its first day when that is later. Selling
      such a plan says so in `warnings`, and any earlier period can still be
      asked for by its dates;
    * **what is not proposed is not called billed.** A plan that was over
      before the month it was entered in is on no bill and nothing proposes
      one. `closing.billed_to` is then null, and the screen says that no
      bill has those days, why none is offered, and how to make it.
      A bill that reaches back to such days of a quarter or a year, and
      charges only the quarter after them, names them in `skipped` with the
      quarter they belong to.
22. **Cancelling an account ends its plans.** An account that is closed
    while its plans run on has no last day anywhere, and a billing run would
    have to choose between charging somebody who left and forgetting the
    days they were here. So cancelling asks for the last day they had the
    service, ends every plan that still runs on it, takes back those that
    had not begun — also the earlier terms of a plan that was amended after
    that day, which have a last day already and a later one than the customer
    had — and says what each leaves to settle: the final bill is
    offered at once. A last day still to come is refused; that is a plan
    ended with that day, and an account cancelled once they have gone.
    Setting the account active again leaves the plans ended, and says so: an
    account can be opened again for one plan of three, or for none.
23. **An amendment can move somebody to another tariff.** Most changes are
    that — from Home 10 to Home 20 — and typed as megabits and a price they
    left the old tariff's name on the bill. With `tariff_id` everything the
    tariff says is agreed anew, its name first, except for what is given
    beside it. A unit or a period that changes needs its price said again:
    1.00 a megabit and 1.00 for the whole plan are the same figure and two
    prices. When days of the new terms are on a bill already, at the old
    ones, `warnings` names the bill: nothing is charged twice and nothing is
    corrected in silence.
24. **Several drafts are issued as one act, each on its own terms.**
    `isp.invoice.issue {ids}` makes for each draft the checks that issuing
    one makes, each in a transaction of its own; one that cannot be issued —
    no lines, less than nothing, issued by somebody else since — is in
    `not_issued` with its reason and stops none of the others. It is a
    preview unless `dry_run` is `false`, with what the drafts come to per
    currency, because a number that is given cannot be taken back. An id
    that is no invoice is refused before anything is written. Like a run
    (decision 16) it writes `isp.invoice.issue.start` before the first
    number is given and `isp.invoice.issue` when it is done, both with the
    same `run`, and stops between two drafts when Nocturne is shutting down.
    A single `{id}` issues that invoice at once, as it always has, and writes
    one entry.
25. **A bill can be rounded to a note there is, on a line of its own.**
    There is no coin or note for 97 dinars, so a bill of 27,097 is either
    rounded by whoever takes the money, and never settled in the books, or
    rounded here where it can be seen. `bill_rounding` says to what, per
    currency, and is **off until somebody switches it on**; for dinars the
    interface offers 250 because it is the smallest note. The sum of the
    lines goes to the nearest step, a half up, and never to nothing. What
    that adds or takes is a line of the kind `rounding`, so every other line
    still says what it charges for, and it is worked out afresh whenever a
    draft's lines change. The step is kept on the draft (`rounding`):
    changing the setting moves no bill that exists, and taking the line off
    leaves that one draft unrounded. `isp.invoice.line.add {round_to}` puts
    it on one draft, whatever the setting says.

    Nobody opens the settings while a customer waits, so the interface offers
    it **where the sum is seen that no notes pay**: under a draft, under what
    a draft would say, and above the bills of a run's preview. One press
    switches the setting on, and rounds the draft that is open with it; under
    a draft there is a second one for that draft alone. It is offered for the
    dinar only, because of that currency it is known that there is nothing
    smaller than its notes; of the others nobody has said, and nothing is
    claimed about them.
26. **The book is not the network, and says so.** Suspending or cancelling
    an account, ending a plan and amending one change this ledger and
    nothing else (see the top of this page). The answer to a change of state
    says what may still be so on the router — a port that was shut is still
    shut after "active", one that is open is still open after "cancelled" —
    and wherever a screen makes one of these changes, the way to the device
    stands beside it: that is where a person makes the other half of it.
27. **What a person reads is written for a person.** The engine's sentences
    write an amount with its thousands grouped and its currency (`27 097
    IQD`), a day as a day, and an invoice by its number or as a draft with
    its dates; "minor units", ids and field names are for the fields of a
    result. The groups are held together by a narrow **no-break** space
    (U+202F): at an ordinary thin one a line may break, and "11 / 667 IQD"
    on two lines is read as 11.

28. **One act of paying is one receipt, whatever it settles.** Somebody who
    brings money for three months gets one number and one piece of paper.
    What a payment pays is not a field of it but its *settlements*: so much
    of it against this bill, so much against that one, each with the rate it
    was worked out at, and what no bill uses stands on account.
    * **The oldest bill first** is what is offered, and is the default
      whenever a bill is open, because that is what people mean who just hand
      over money. Anybody can say otherwise: bills are ticked, and a list of
      them is paid in the order it is given. `dry_run` answers with the
      split, so it is on screen before anything is written, and asked
      without an amount it says what the ticked bills come to.
    * **A bill takes what is owed on it and no more.** What is over stands on
      account with a sentence that says so. (A payment used to be able to
      pay a bill beyond its total. Those that did still read so.)
    * **Settling is not receiving.** Money on account is set against a bill
      later, in whole or in part, and taken off again with a reason; no day's
      cash and no revenue changes by it. Both keep their dates: a settlement
      that was taken back is kept with its reason, and a bill shows it.
      Voiding a receipt says the money never came, and takes back everything
      it had settled.
    * **The rate belongs to the settlement.** Dollars on account are worth
      dinars only once they pay for dinars, at the rate of that moment; the
      same receipt can hold two. With `pays_all` the other way round is
      answered too: what a bill of 25 dollars comes to in dinars at the rate
      typed.
    * **A receipt has a number** (`R-2026-0001`, counted in the year it was
      written in, as invoices are), and who took the money when somebody
      says. Payments from before have none: one given out now would be on no
      paper.
    * **Everything written before reads the same.** When the books are opened,
      a payment that names a bill and has no settlement is given one, with
      the payment's own id and everything the payment says — once, so a
      settlement that was taken off stays off. `tests/before.rs` opens a
      database written by the version before and holds every answer against
      what that version said.
    * **The day's cash is the engine's sum.** `isp.payments.totals` adds up
      all that a filter finds, per currency, by way of paying and by person.
      A void payment is in the list and in no sum. Deposits are figures of
      their own beside it, because they are in the drawer that is counted.
29. **A deposit is the customer's money.** Fifty thousand dinars for a router
    that comes back is no revenue, pays no bill and is in no balance, so it is
    a receipt of a kind of its own. It ends in one of two ways. *Given back*
    says when, and by whom if somebody cares to say: that is not a refund,
    because it was never ours. *Kept* needs a reason, and only then is it
    money on their account: a payment under the deposit's own number, because
    nobody hands out a second receipt for money that was taken once, in the
    revenue of that day and in the day's cash only as `kept_deposits` —
    nothing was handed over then. A deposit ends whole: who means to keep
    half of one keeps it, and the rest stands on their account. Either end
    can be taken back with a reason, and how it had ended stays on record; of
    a kept one that voids the payment, and takes back whatever it had paid. A
    customer with a deposit cannot be deleted.
30. **Paper dated by a clock that may be wrong asks first.** A bill, a
    receipt, a credit note and a deposit carry today's date unless somebody
    types another, and a computer with a dead battery has another today. A
    receipt of 2031 cannot be put right: its number is counted in that year
    and the customer has it in their hand. Nothing here knows the time
    better, but the books are written in on most days. So when the clock is
    more than 31 days from the last entry, either way, writing is refused
    (`conflict`, `details {reason: "clock", now, last_entry,
    utc_offset_minutes}`) until it is asked again with `date_confirmed`. The
    dialog asks once: "This computer's clock says 3 March 2031. The last
    entry is of 1 January 2027. Is that right?" A date somebody typed is
    theirs and asks nothing. Books with nothing in them have nothing to hold
    the clock against. But no money changed hands on a day that is still to
    come, and no credit note was written then: a payment, a credit note and
    either end of a deposit with such a day are refused (`invalid`), confirmed
    or not, because a slip of the keyboard would begin the numbers of 2062.
    The refusal names today as this computer has it, which shows a clock that
    stands in the past; any hour of today is today.
31. **Arrears are a list to work through.** Whoever rings forty people needs
    the telephone number in the row, and must not ring again tomorrow
    somebody who said Thursday. So a promise is a day, with what they said,
    on the customer. The order is: promises whose day has come, then who is
    longest overdue, then who owes and is not late, then whoever has promised
    a day still to come. It is one promise, and a new one takes its place. A
    promise is over when they owe nothing that was issued before it was made:
    it was about those bills. In the interface the list is filtered by tower,
    by what is overdue and by words, and can be saved as a file (CSV, amounts
    as plain figures with the currency in a column of its own, because a
    spreadsheet adds up a column, and telephone numbers set apart by blanks,
    because it drops the nought of `07701234567`).
32. **What is charged once waits for the next bill.** An installation is
    agreed when a plan is sold, and the bill comes at the end of the month.
    `next_bill` on a customer holds such charges, copied from the price list
    or typed. The next bill for their plans takes them, one
    drafted for them or one of a run, and so does a draft that names nothing
    (`allow_empty`), which the dialog then offers as what waits. A bill for a
    single charge that is named takes that one only. Each is on one bill: a
    line says which charge it was (`charge_id`), and a charge that is on a
    bill which is not void waits no longer. Voided, it waits again. A preview
    shows them and takes nothing. Somebody without a plan, or who pays by the
    year, gets no bill from this month's run, so the run names whoever has a
    charge that waits on and is not billed by it (`warnings`).
33. **An amount is read the way people write it, and shown as it was read.**
    `50,000`, `50 000`, `50.000` of a currency with no hundredths, `٥٠٬٠٠٠`
    and the same with its currency behind it are fifty thousand. What was
    understood stands in the field before anything is written, in the writing
    of every other amount, so a nought too many is seen. The rule is the
    interface's (`ui/src/pages/isp/money.ts`): a figure that could be read
    two ways is refused with both, never guessed. The rate somebody typed
    today and the last way of paying are offered again the same day, from
    this browser and not from the books: a rate nobody typed is never
    offered.
34. **An upload speed, where it is another one.** A tariff and a plan may say
    how many megabits go up. Empty is the same as down. A bill and a sentence
    write `10/2 Mbit/s`; what is used is still held against the download
    figure, as before.

## Tax, refunds and credit notes

Three gaps were left open deliberately rather than guessed at. Two of them
are now settled, and the settlement is as much a part of the contract as
anything above.

**There is no tax, and that is the decision — not a gap waiting to be
filled.** An invoice's total is its lines, and that is the amount owed.
Nothing here computes, holds or reports a tax figure, and nothing should be
added that does without the owner asking for it: a tax model invented on
somebody's behalf is worse than no tax model, because an operator cannot
tell by looking at a total whether the number was reasoned about or made up.
Where tax applies it is handled in whatever the ISP files their returns
with, and an invoice from here is an input to that.

**There are no refunds.** Nothing in this crate says money went back out of
the business, because it has no way to know whether it did and no business
asserting it. A payment recorded in error is voided, with a reason. A deposit
that is given back is no refund: it was never the business's money (decision
29).

**Credit notes exist** (`isp.credit.*`), and they are a document rather than
a correction:

* An issued invoice's figures are still the figures. A credit note stands
  beside them and reduces what is owed; it never rewrites a total.
* **A reason is required.** An amount a customer stopped owing with no reason
  recorded cannot be told from a mistake six months later.
* It is written in the currency the customer is billed in, always. No money
  moves, so there is no rate anybody actually got, and converting here would
  put an invented figure in the ledger.
* It is **not money.** It lives in its own table rather than as a negative
  payment, because a negative payment would be counted as revenue by every
  report that sums payments. `isp.revenue` does not see it; `isp.payments`
  does not list it; the balance keeps `credit_on_account` apart from
  `on_account`, and nobody can be paid out of the former.
* An invoice that a credit note was needed to clear reads **`credited`, not
  `paid`**. `Paid` is a claim that the customer's money arrived for all of
  it, and a write-off is not that claim. The word turns on the money alone:
  an invoice whose payments cover its total reads `paid` whatever was
  credited besides, so a goodwill credit on a settled invoice does not take
  `paid` away from it. An invoice part credited with nothing paid is still
  `issued` or `overdue`: money is owed and nobody has paid any of it.
* You cannot credit more than was charged. The cap is the invoice's total,
  not what is left outstanding, so crediting an invoice that has already been
  paid is allowed — a real case — and leaves the customer in credit, with a
  warning saying so and the amount reported as `overpaid` (decision 12).
* **A note on the account reduces nothing until it is set against an
  invoice**, and `isp.credit.allocate {id, invoice_id}` is how. It is the
  same document — same number, amount, reason and date — now standing
  against one issued invoice of the same customer, under the same cap as a
  note issued against it directly; `allocated_at` on the note records when,
  so the note does not read as if the invoice had been credited on the day
  the credit was agreed. It happens once. Moving a note from one invoice to
  another is a void, with its reason, and a new note, so the trail shows
  both. (A payment is another matter: money on account is set against bills
  and taken off them as often as somebody needs, decision 28.)
* It is never deleted. Voiding one needs its own reason, and puts the debt
  back.
* An invoice cannot be voided or reissued while an issued credit note stands
  against it (decision 4).

## Tests

`cargo test -p nocturne-isp`: unit tests beside the code they test, and the
rest through `App::rpc` (`tests/money.rs`, `tests/ledger.rs`,
`tests/credits.rs`, `tests/calendar.rs`, `tests/billing.rs`, `tests/days.rs`
for what a period charges, `tests/plans.rs` for the life of a plan and an
account, `tests/runs.rs` for the billing run and issuing many,
`tests/words.rs` for what refusals and audit lines may not say,
`tests/money_in.rs` for receipts, money on account and deposits,
`tests/desk.rs` for the day's cash, arrears, single charges and the clock,
`tests/before.rs` for books of the version before,
`tests/concurrency.rs`, `tests/network.rs`, `tests/rpc.rs`,
`tests/boundaries.rs`, `tests/histories.rs`). They build real state through
the RPC surface, never by writing to the store — except `tests/before.rs`, which
lays down a database that another version wrote, row for row. `tests/histories.rs` lives
random lives of customers beside a book of its own, kept in dates and sharing
nothing with the engine: no day is on two bills, none is passed over without
being named, a whole month is its price, and what was issued never changes.
`NOCTURNE_ISP_HISTORIES=10000` lives that many; change what a period charges
only with that run. `tests/concurrency.rs` makes two calls at the same
instant from two OS threads released by a barrier — which is what two HTTP
requests are; two tasks on one runtime worker take turns and prove nothing —
and runs each race forty times, because a losing interleaving is not certain
on any one attempt. The monitor is reached by name and stubbed in
`tests/common/mod.rs` with the shape the real one answers — including a
`null` rate for an interval that could not be measured — because a feature
crate may not link another feature crate; one fixture deliberately has no
monitor at all. Nothing waits on real time or asserts a duration. The tests
of what is overdue run against the real clock, so they first set a calendar
in which it is midday: no test can then straddle a midnight, and the offset
is rarely zero. The sums that must not overflow are tested in `db.rs` against
rows written straight to the tables, because the RPC surface now refuses to
create them.
