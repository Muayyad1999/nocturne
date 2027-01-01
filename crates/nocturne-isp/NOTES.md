# nocturne-isp — working notes

Specification: `docs/dev/features/isp.md`. The "What was built" half of that
file is the contract as it now stands; this is the log.

## Done

* `money.rs` — `Currency` (21 codes from a fixed table, per-currency minor
  digits, `IQD` = 0), `Money` (i64 minor units + currency, no float in, no
  float out), exact decimal parsing, `plus`/`minus`/`times`/`scale_by`
  returning `AppResult` instead of operators, `Conversion` (direction-aware,
  stored, never recomputed), `Totals` (one figure per currency, no scalar) and
  `convert_totals` → a `Converted` labelled as a conversion with its rates.
* `model.rs` — `Customer`, `Tariff`, `Subscription` (its own copy of the
  agreed figures), `Invoice`/`InvoiceLine`/`Proration`, `Payment`, `Link`,
  `Settings`.
* `calendar.rs` — the business's calendar: a fixed offset from UTC
  (`utc_offset_minutes` in the settings), the month a name like `2025-10`
  means in it, which day a moment falls on, and `days_overdue`, the one
  answer to "is this late?". Daylight-saving rules are not modelled. `Days`
  is a stretch of whole days, and what everything below counts in: `meet`,
  `without`, `count`.
* `plans.rs` — which day belongs to which agreement. One *plan* is every
  subscription an amendment replaced, oldest first, each with its days; from
  that and the bills that are not void it says which days are on a bill,
  what to bill next (`next`, `own_periods`), what is on no bill by now, and
  what a plan that ended leaves to settle (`Closing`). Nothing in it writes.
* `db.rs` — seven tables of this feature's own (`CREATE TABLE IF NOT EXISTS`
  via `store.with`; a feature cannot add a core migration), three document
  collections, `adopt` (a payment from before settlements existed is given its
  one, with the payment's own id, so that doing it again does nothing), paged queries, the shortfall join the arrears report is made
  of and its mirror for invoices settled beyond their total, and
  `atomically`: one transaction around a check and the write it guards. Every
  query takes `&impl Sql` — the store, or the connection of an open
  transaction — so the same query serves both. The per-year invoice and
  credit-note counters take the transaction's connection, so a number is
  only ever taken together with the document that carries it. Every sum of
  a money column is taken in two halves (`halves`, `whole`), so SQLite's
  "integer overflow" cannot reach a caller as an internal error.
* `records.rs` — customers, tariffs, subscriptions, links. `device_id` is
  checked against the inventory. A customer's currency is fixed once they have
  a ledger. A tariff somebody is on cannot be deleted. A plan cannot be ended
  or amended from before it started; with no date given, "now" becomes the
  plan's start when it has not begun. An end has a last day, takes back the
  terms that were to follow it, and can be taken back itself; an amendment
  can take over a tariff whole; cancelling an account ends its plans.
* `billing.rs` — what a period charges, in whole days (`share_of`,
  `charges`), draft (and `build`, which writes nothing, for the preview; both
  refuse a period of the same kind that overlaps one already billed, leave
  out days that are on a bill, and round the parts of one amended plan
  together), the line that rounds a bill (`round_and_add_up`, the only place
  one is written), what is charged once and waits for a next bill, issue
  (freezes, numbers, reads the due date as a
  day) and `would_issue`, void (reason required, refused with payments or
  issued credit notes against it), reissue, lines on drafts, credit notes (issue, allocate to an invoice, void), and
  the derived `InvoiceStatus`/`paid`/`credited`/`outstanding`. Every function
  that writes is one transaction.
* `payments.rs` — one receipt for several bills. `Split` holds the unpaid bills
  of one customer, oldest first, and lays money on them; recording, a preview
  and settling money on account are that one piece of arithmetic. Dividing a
  sum in another currency over bills is by what each bill comes to and the
  last one takes the rest, so the parts add up to what was handed over.
  `takings` is the day's cash.
* `deposits.rs` — the customer's money in our drawer: take, give back, keep
  (which writes a payment under the deposit's own number), hold again, void.
* `charges.rs` — the single charges of the price list, and those that wait for
  a customer's next bill.
* `clock.rs` — `believed`: paper dated by a clock more than 31 days from the
  last entry asks first. `db::note_entry` keeps when that was.
* `runs.rs` — what `billing.rs` does to one, done to many: the billing run
  over everybody who had a plan in the period, and issuing several drafts.
  Both preview unless told otherwise, write each customer or draft in a
  transaction of its own between two audit entries that share a `run`, and
  account for everybody they looked at.
* `reports.rs` — arrears aged per currency, revenue per currency with an
  optional caller-supplied conversion, and the personal-detail-free summary.
* `network.rs` — used against sold, oversubscription, margin. Reaches
  `monitor.interfaces` and `metrics.query` **by name** and copes with
  `unknown_method`; `Coverage` keeps ten kinds of "no figure" apart from a
  zero, among them a latest reading older than the usage window
  (`no_recent_reading`) and one direction missing where the basis needs it
  (`no_rate_yet`, with a note naming the direction).
* `api.rs` — 53 methods, five events, settings. No background task: nothing
  here needs a clock, and a watcher would only have invented one.
* `ui/src/api/types/isp.ts`; `cargo test`, `clippy -D warnings` and `fmt`
  clean.

## Deliberately not done

* **Not registered in `nocturne-suite`.** The edition split is the lead's; the
  free edition must not contain this crate. `nocturne_isp::init(&mut builder)`
  is the whole of the wiring when the paid edition is assembled.
* **No assistant tool.** `nocturne-assistant` is another crate and not mine to
  edit. `isp.summary` exists to be the only tool target: counts, states and
  per-currency money, no personal detail. A tool that returns a customer row
  would put a name and a phone number in a model's context.
* **No write path to the network, of any kind.** Suspending a customer sets a
  field and returns `device_changed: false`. `tests/boundaries.rs` scans the
  crate's own source for `connect::`, `nocturne_drivers`, `session()`,
  `changes.create` and friends, so a later change cannot quietly add one.
* **No refunds, no tax.** Both are the owner's decision, recorded in the
  specification, and not gaps. A wrong invoice is voided and reissued, a
  wrongly recorded payment is voided, and an amount a customer no longer owes
  is a credit note; a negative payment is refused.
* **The store's lock is not re-entrant.** Inside `db::atomically` the closure
  has the connection and nothing else. Anything that goes through the app or
  the store — the inventory, a tariff or link document, settings, `audit`,
  `publish` — happens before the transaction or after it, never inside; a
  second attempt to take the lock on the same thread does not return.
* **No unique index on (customer, period).** The transaction is the guard. An
  index would refuse to be created on a database that already holds two
  drafts for one period from before the guard was atomic, and that would
  stop the application starting. It could not express the rule now in any
  case: "already billed" is overlap between periods of the same kind, read
  in two calendars, not equality of two columns.
* **No named time zone.** `utc_offset_minutes` is a fixed offset. A zone
  would need a zone database and its updates, and the offset on each invoice
  already keeps old documents' dates where they were when the setting is
  changed, which is all a daylight-saving change needs.
* **Megabit sums are not taken in halves.** Megabits are bounded where they
  are entered (`model::MBIT_LIMIT`), which is enough for anything written
  from now on; the capacity and summary reports still add them with plain
  `i64` arithmetic, so a subscription row from before the limit with an
  absurd figure is not handled the way an absurd amount is.
* **Of the settings, only `bill_rounding` is checked as it is saved**
  (`settings::check_writes`): it is a map, so a wrong figure in it would be
  found by a customer. `Calendar::of` refuses an offset out of range where it
  is used, so nothing is billed on a calendar that was guessed; checking it
  at the write as well would be a line in `api.rs: check_settings`.
* **Nothing reads old lines anew.** A line from before plans were counted in
  days keeps its milliseconds (`prorated.whole_days: false`) on a draft as on
  an issued invoice. Working drafts out again would change figures somebody
  may already have read out over the telephone; voiding a draft and drafting
  it again does it on purpose.
* **An account that was cancelled before cancelling ended the plans still
  has plans without a last day.** Nobody recorded the day they left, so none
  is made up: a run leaves them out as `open_plan` until somebody ends the
  plan with it.
* **No automatic billing run.** `isp.invoice.run` is a method; whatever calls
  it monthly belongs in `nocturne-automation`, which already has a schedule.

## Next, if this is picked up again

* A deposit that is given back in part. It ends whole today (decision 29).
* A statement of account per customer (invoices and payments interleaved), for
  printing.
* A run over the quarters and years that fall due in a month. Each is named
  by the month's run today, with the button that drafts it; an ISP with forty
  yearly customers would rather tick them.
* `customer_name` on `Payment` and `CreditNote`, and `invoice_number` on the
  second: the screens join for them (`ui/src/pages/isp/NOTES.md`).
* `isp.usage` currently reads `monitor.interfaces` once per device and
  `metrics.query` twice per customer for a windowed report. That is fine for a
  page of 200 customers; a whole estate at once would want a batched
  `metrics.query_many`, which the monitor already has.
