/**
 * ISP (`nocturne-isp`): subscribers, bandwidth and money — customers,
 * tariffs, subscriptions, invoices, payments, credit notes, arrears,
 * used-against-sold, oversubscription and margin.
 *
 * These types mirror the backend's parameter and result structs exactly:
 * field names are the backend's (`snake_case`), timestamps are milliseconds
 * since the epoch, `?` marks a field the backend may leave out (or a
 * parameter it defaults) and `| null` a field it always sends and that may be
 * null. Backend source: `crates/nocturne-isp`. Specification:
 * `docs/dev/features/isp.md`.
 *
 * Seven things about this surface decide how the screens have to be built.
 * They are not stylistic.
 *
 * 1. **Money is {@link Money}: whole minor units with a currency.** `minor`
 *    is an integer and the only truth; `digits` and `text` are there so no
 *    screen has to know that `1000` is ten dollars (`USD`, 2 digits) or a
 *    thousand dinars (`IQD`, 0 digits). **Never divide by 100** — use
 *    `digits`, or render `text`. Entering an amount means sending
 *    {@link MoneyInput}: `{currency, minor}` or `{currency, text: "25.00"}`.
 *    A JSON number with a decimal point in it is refused by the backend, so
 *    an input field must not hand a float to `minor`; `isp.currencies`
 *    returns the accepted codes and their minor digits.
 * 2. **A total across currencies is not a number.** {@link Totals} is one
 *    {@link Money} per currency and there is no scalar anywhere. Render it as
 *    several figures. One number requires the caller to supply the rates, and
 *    what comes back is {@link Converted} — `basis: "conversion"`, with the
 *    rates and the date it used. Label it as a conversion on screen; it is
 *    not the ledger.
 * 3. **An issued invoice is frozen.** `state: "issued"` means every edit is
 *    refused with `conflict`. A wrong invoice is voided (with a reason) and
 *    reissued: `isp.invoice.reissue` gives back the void original and a fresh
 *    draft that `replaces` it. {@link InvoiceStatus} (`part_paid`, `paid`,
 *    `credited`, `overdue`) is *derived* from the payments, the credit notes
 *    and the business's calendar at read time — there is no paid flag to
 *    set. Two documents move it and nothing else does: a recorded
 *    {@link Payment} (money that arrived) and a {@link CreditNote} (an
 *    amount written off, with its reason). `total − paid − credited` is
 *    `outstanding`, always, and the two are never added into one figure.
 * 4. **No usage figure is not a usage of zero.** On a
 *    {@link UsedAgainstSold} row, `used` is null unless
 *    `coverage === 'measured'`, and {@link Coverage} says which of the
 *    several different nothings it is. Show the reason
 *    (`coverage_note`), never a 0 Mbit bar. The same goes for `sold_mbit`,
 *    which is null for a customer with no subscription.
 * 5. **Nothing here touches a device.** `isp.customer.state` records a
 *    decision and returns `device_changed: false`; suspending the service is
 *    something a person does on the router. A screen must not imply
 *    otherwise.
 * 6. **A day is the business's day, never the browser's.**
 *    {@link IspSettings.utc_offset_minutes} is the business's calendar: a
 *    fixed offset from UTC. A date somebody types `Y-M-D` is the instant
 *    `Date.UTC(Y, M-1, D) - utc_offset_minutes * 60000`, and an instant is
 *    shown by adding `utc_offset_minutes * 60000` and reading the UTC fields
 *    — with the setting for anything new, and with the invoice's **own**
 *    {@link Invoice.utc_offset_minutes} for the dates on an existing invoice.
 *    A month is named (`month: "2025-10"`) and a day is written
 *    ({@link Day}, `"2025-12-25"`) rather than computed, and whether an
 *    invoice is overdue is read from `status` and `days_overdue`, never
 *    worked out again from `due_at` and the browser's clock.
 * 7. **A plan is counted in whole days.** Its first day counts and its last
 *    day counts, whatever the hour; on the day of an amendment the new terms
 *    count. A part of a month is the price times the days over the days of
 *    that month, so a screen can write the sum out and the customer can do
 *    it again. {@link Proration.whole_days} is false on a bill from before
 *    this, which charged the milliseconds beside its days.
 */

// ---------------------------------------------------------------- vocabulary

/**
 * An ISO 4217 code the backend accepts. The list is fixed in the backend
 * (`money::CURRENCIES`) and an unknown code is refused on entry rather than
 * assumed to have two minor digits; `isp.currencies` is the authority at
 * runtime.
 */
export type CurrencyCode =
  | 'AED'
  | 'AUD'
  | 'BHD'
  | 'CAD'
  | 'CHF'
  | 'EGP'
  | 'EUR'
  | 'GBP'
  | 'INR'
  | 'IQD'
  | 'JOD'
  | 'JPY'
  | 'KES'
  | 'KRW'
  | 'KWD'
  | 'OMR'
  | 'PKR'
  | 'SAR'
  | 'TRY'
  | 'USD'
  | 'ZAR';

/** The state of a customer's *account*. None of these does anything to a device. */
export type CustomerState = 'active' | 'suspended' | 'cancelled';

/**
 * A day of the business's calendar, written `YYYY-MM-DD`. The engine reads and
 * writes days this way wherever a plan or a bill is meant to begin or end on
 * one, so that no caller has to know where the business's midnight is.
 */
export type Day = string;

/** Days from one to another, both of them counted. */
export interface Stretch {
  first_day: Day;
  last_day: Day;
  /**
   * How many days there are of whatever the stretch is of. Fewer than from
   * the one to the other where there is a gap in between: three months of
   * which the middle one is billed already are two months of days.
   */
  days: number;
}

/** How a tariff's price is quoted. */
export type Unit = 'per_mbit' | 'flat';

export type Period = 'monthly' | 'quarterly' | 'yearly';

export type SubscriptionState = 'active' | 'ended';

/** What has happened to an invoice as a document. Settlement is not in here. */
export type InvoiceState = 'draft' | 'issued' | 'void';

/**
 * What to call an invoice: its state plus what the payments and the clock
 * say. Derived at read time, never stored.
 */
export type InvoiceStatus =
  | 'draft'
  /**
   * Issued, nothing paid, and its due day is not over — or it comes to
   * nothing and was never owed, which no payment settled either.
   */
  | 'issued'
  /** Something paid, something left, and its due day is not over. */
  | 'part_paid'
  /** Payments alone cover the total, whatever was credited besides. */
  | 'paid'
  /**
   * Nothing more is owed, and it took a credit note to get there. Kept
   * apart from `paid`: a write-off is not money that arrived.
   */
  | 'credited'
  /** Something left, and its due day is over in the business's calendar. */
  | 'overdue'
  | 'void';

/**
 * `rounding` is the difference that brings a bill's total to an amount there
 * is money for ({@link IspSettings.bill_rounding}). It follows the other
 * lines by itself; taking it off a draft leaves that draft unrounded.
 */
export type LineKind = 'subscription' | 'adjustment' | 'rounding';

export type PaymentState = 'recorded' | 'void';

export type CreditState = 'issued' | 'void';

/**
 * Why there is, or is not, a figure. Everything but `measured` means there is
 * **no** number — not a zero — and they are different nothings on purpose.
 */
export type Coverage =
  /** There is a figure, and it was measured. */
  | 'measured'
  /** Nobody has recorded which device serves this customer. */
  | 'no_serving_device'
  /** A device is recorded but not which interface. */
  | 'no_serving_interface'
  /** The device is not in the inventory any more. */
  | 'device_missing'
  /** This build has no monitoring, so no interface rate exists at all. */
  | 'monitor_unavailable'
  /** Monitoring has never recorded that interface: nobody has looked. */
  | 'interface_never_collected'
  /**
   * The rate could not be measured (first poll, reboot, failed poll) — or
   * only one direction was, where the usage basis needs the other or both.
   * The row's `coverage_note` then names the direction.
   */
  | 'no_rate_yet'
  /**
   * The interface's latest reading is older than the usage window
   * (`usage_window_hours`): what monitoring last saw of a device it can no
   * longer reach, not what is passing now. The note says how old it is.
   */
  | 'no_recent_reading'
  /** Nothing was recorded inside the window asked for. */
  | 'no_samples_in_window'
  /** Monitoring was asked and refused. */
  | 'monitor_failed';

/** Settings section `isp` (`settings.get {section: "isp"}`). */
export interface IspSettings {
  /** Days after issue that an invoice falls due, when no date is given. */
  payment_terms_days: number;
  /** The boundaries, in days overdue, of the arrears report's bands. */
  arrears_buckets: number[];
  /** `greater` (of the two directions), `in` or `out`. */
  usage_basis: string;
  /**
   * How far back a usage figure looks when the caller gives no window: a
   * latest reading older than this many hours is `no_recent_reading`, not a
   * figure. One hour at the least.
   */
  usage_window_hours: number;
  /** Put in front of an invoice number: `ACME-2026-0001`. */
  invoice_number_prefix: string;
  /**
   * The business's calendar: how far its clock is ahead of UTC, in minutes
   * (east positive, `-720..=840`; `180` for Baghdad, `0` by default). A fixed
   * offset, not a zone: daylight saving is not modelled. It decides where a
   * month begins, which day a due date is, when that day is over, and which
   * year a number is counted in. `settings.set` takes any value; while it is
   * out of range every method that bills, ages or reads an invoice answers
   * `invalid` with a message naming this setting.
   */
  utc_offset_minutes: number;
  /**
   * What a new bill's total is rounded to, per currency code, in minor units:
   * `{IQD: 250}`, because there is no smaller note. A currency that is not in
   * it, or is at `0`, is not rounded, which is how it starts. `settings.set`
   * merges objects key by key, so a currency is switched off with `0` and not
   * by leaving it out. An unknown code and anything but a whole number from 0
   * to 10,000 are refused (`invalid`). It changes no bill that exists, drafts
   * included.
   */
  bill_rounding: Record<string, number>;
}

// --------------------------------------------------------------------- money

/**
 * An amount: whole minor units of one currency.
 *
 * `minor` is the ledger. `digits` is how many decimal places the currency
 * has (2 for `USD`, **0** for `IQD`, 3 for `JOD`) and `text` is the amount
 * written out exactly. A screen formats from `digits` or shows `text`; it
 * never divides by a hundred.
 */
export interface Money {
  currency: CurrencyCode;
  /** Whole minor units. Never fractional, never a float. */
  minor: number;
  /** Decimal places this currency has. */
  digits: number;
  /** The amount as people write it: `25.00`, `1000`, `-1.07`. */
  text: string;
}

/**
 * An amount on the way in: the minor units, or an exact decimal string.
 * Sending a float in `minor` is refused (`invalid`), and so is a string with
 * a thousands separator, a currency symbol or more decimals than the
 * currency has.
 */
export type MoneyInput =
  | { currency: CurrencyCode | string; minor: number }
  | { currency: CurrencyCode | string; text: string };

/**
 * One figure per currency, in code order. There is deliberately no total: a
 * single mixed figure would be invented. Render every entry.
 */
export type Totals = Money[];

/**
 * The rate a payment was actually taken at, recorded on that payment and
 * never looked up again.
 *
 * `rate` is whole minor units of `to` for **one major unit** of `from`:
 * 1,320 for "1,320 dinars to the dollar" (`from: "USD"`, `to: "IQD"`). A rate
 * is kept in the direction it was quoted in — the other direction does not
 * fit in an integer — and the backend divides instead of multiplying when the
 * amount is in the `to` currency.
 */
export interface Conversion {
  from: CurrencyCode;
  to: CurrencyCode;
  /** Minor units of `to` per one major unit of `from`, as entered. */
  rate: number;
  at: number;
}

/** A rate on the way in. `at` defaults to the moment it is recorded. */
export interface ConversionInput {
  from: CurrencyCode | string;
  to: CurrencyCode | string;
  /** A whole number, greater than zero. A float is refused. */
  rate: number;
  at?: number;
}

/**
 * A figure that is **not** the ledger: a mixed total converted at rates the
 * caller supplied. Show it labelled, with `rates` and `at` beside it.
 */
export interface Converted {
  /** Always `"conversion"`. */
  basis: 'conversion';
  amount: Money;
  /** The per-currency ledger it was computed from. */
  of: Totals;
  rates: Conversion[];
  at: number;
  /** False when minor units were rounded away. */
  exact: boolean;
  note: string;
}

/** One row of `isp.currencies`. */
export interface CurrencyRow {
  code: CurrencyCode;
  /** Decimal places in everyday use. `IQD` is 0. */
  digits: number;
  /** Minor units in one major unit: 100 for `USD`, **1** for `IQD`. */
  scale: number;
  name: string;
  /** What 1,000 minor units of it is, written out. */
  thousand_minor_units: string;
}

// ------------------------------------------------------------------ customers

/** Personal details. Never put these in front of a model. */
export interface Contact {
  phone: string;
  email: string;
  address: string;
}

/** The join to the rest of Nocturne. */
export interface Service {
  /** An inventory device id. Null means nobody has said which device serves them. */
  device_id: string | null;
  /** The interface name as the device reports it (`ether3`, `Gi0/2`). */
  interface: string | null;
  /** The label the link that feeds them carries (`Tower A`). */
  tower: string | null;
  /** Where the service is, in the customer's own words. */
  location: string;
}

export interface Customer {
  id: string;
  /** The ISP's own account number; `''` when they do not use one. Unique when set. */
  code: string;
  name: string;
  contact: Contact;
  site: string;
  /** Every subscription and invoice of theirs is in this currency. */
  currency: CurrencyCode;
  state: CustomerState;
  /**
   * When the account came into that state. Null when nobody can say: it never
   * changed since the account was added, or it did before this was written
   * down.
   */
  state_since: number | null;
  service: Service;
  tags: string[];
  notes: string;
  /**
   * The day they last said they would pay. It is about what was owed then, so
   * show {@link CustomerArrears.promise}, which knows whether any of that is
   * still unpaid.
   */
  promise: PaymentPromise | null;
  /**
   * Every single charge ever agreed for a next bill, billed ones too: show
   * {@link CustomerDetail.next_bill}, which is what still waits.
   */
  next_bill: NextCharge[];
  created_at: number;
  updated_at: number;
}

export interface PaymentPromise {
  day: Day;
  note: string;
  made_at: number;
}

/** `isp.customer.promise` params. Answers the {@link Customer}. */
export interface PromiseParams {
  id: string;
  /** Today or a day to come. Null takes the promise off. */
  day: Day | null;
  note?: string;
}

/** One thing to charge for once, agreed with a customer. */
export interface NextCharge {
  id: string;
  description: string;
  /** In the currency they are billed in. */
  amount: Money;
  added_at: number;
}

/** `isp.next_bill.add` params: put a single charge on the next bill. */
export interface NextBillInput {
  customer_id: string;
  description: string;
  /** More than nothing, in the currency they are billed in. */
  amount: MoneyInput;
}

/** `isp.next_bill.remove` params. Only what is on no bill yet. */
export interface NextBillRemoveParams {
  customer_id: string;
  /** The {@link NextCharge}'s id. */
  id: string;
}

export interface NextBill {
  customer_id: string;
  /** What was added or taken off. */
  charge: NextCharge;
  /** What waits for their next bill now. */
  next_bill: NextCharge[];
}

/** Something in the price list that is charged once. */
export interface PricedCharge {
  id: string;
  /** What the line on a bill says. */
  name: string;
  price: Money;
  created_at: number;
  updated_at: number;
}

/** `isp.charge.save` params. Leave `id` out for a new one. */
export interface PricedChargeInput {
  id?: string;
  name?: string;
  price?: MoneyInput;
}

export interface SavedCharge {
  charge: PricedCharge;
  created: boolean;
}

/**
 * `isp.customer.save` params. Absent fields are left as they are on an
 * update. `currency` is required when creating and refused once they have a
 * ledger. The state is **not** here: it goes through `isp.customer.state`.
 */
export interface CustomerInput {
  /** Omit to create. */
  id?: string;
  code?: string;
  /** Required when creating. */
  name?: string;
  /** Required when creating; there is no default. */
  currency?: CurrencyCode | string;
  phone?: string;
  email?: string;
  address?: string;
  site?: string;
  /** An inventory device id; it must exist. */
  device_id?: string;
  interface?: string;
  tower?: string;
  location?: string;
  tags?: string[];
  notes?: string;
}

export interface SavedCustomer {
  customer: Customer;
  created: boolean;
  /** Worth showing, not errors: e.g. an interface recorded with no device. */
  warnings: string[];
}

/** `isp.customers` params. */
export interface CustomersParams {
  /** Free text over the name, code, contact details, site and tower. */
  query?: string;
  state?: CustomerState;
  currency?: CurrencyCode | string;
  tower?: string;
  device_id?: string;
  /** Default 200, at most 2,000. */
  limit?: number;
  /**
   * The `next_cursor` the page before ended with: this page begins after the
   * last customer of that one. A count of rows is refused (`invalid`).
   */
  cursor?: string;
}

export interface CustomerPage {
  customers: Customer[];
  /** How many match the filter in all. */
  matching: number;
  /**
   * Pass back as `cursor` for the next page; null on the last page. It
   * carries the last customer's sort key, so a customer added or deleted
   * before it moves nothing on the next page.
   */
  next_cursor: string | null;
}

/** `isp.customer.state` params. */
export interface CustomerStateParams {
  id: string;
  state: CustomerState;
  reason?: string;
  /**
   * Only with `cancelled`: the last day they had the service, today unless
   * another is named, and not a day still to come. Their running plans end on
   * it; one that has not begun by then is taken back.
   */
  last_day?: Day;
}

export interface StateChange {
  customer: Customer;
  was: CustomerState;
  /**
   * The plans that ended with a cancelled account, each with what of it is
   * still to be billed. Empty for any other change.
   */
  ended: Closing[];
  /** Always false: this feature has no write path to the network. */
  device_changed: boolean;
  /**
   * What the change did not do, for this state: what the port may still be
   * doing, and who changes that.
   */
  note: string;
}

export interface DeletedCustomer {
  deleted: boolean;
  name: string;
}

/** Result of `isp.customer.get`. */
export interface CustomerDetail {
  customer: Customer;
  currency: CurrencyCode;
  subscriptions: SubscriptionRow[];
  /** Newest first, as many as `invoices` asked for (default 20). */
  invoices: InvoiceView[];
  balance: Balance;
  /** What there is to bill, plan by plan. */
  billing: Standing;
  usage: UsedAgainstSold;
  /** Single charges that go on their next bill and are on none yet. */
  next_bill: NextCharge[];
  /** Their deposits, newest first, the ended ones too. In no figure above. */
  deposits: Deposit[];
}

/** How far a customer's plans are billed, for whoever bills them. */
export interface Standing {
  /** What day it is in the business's calendar. */
  today: Day;
  /** The plans that had a day, oldest first. An amendment is the same plan. */
  plans: PlanStanding[];
  /**
   * From the earliest day of any plan that is on no bill to the last there is
   * to bill by now: today while a plan goes on, its last day once it has one.
   * `days` counts only the days that are left, not one in between that is
   * billed. Null when everything is billed.
   */
  unbilled: Stretch | null;
}

export interface PlanStanding {
  /** The terms it is on now, or was on last. */
  subscription_id: string;
  tariff_name: string;
  period: Period;
  first_day: Day;
  /** Null while no end was named. */
  last_day: Day | null;
  /** The latest day of it that is on a bill. */
  billed_to: Day | null;
  /**
   * The next period of its own that is on no bill: a month of the calendar,
   * or a quarter or year counted from its first day. It may begin in the
   * future. `whole` says that it is charged at the price and not by the days.
   */
  next: (Stretch & { whole: boolean }) | null;
  /** What there is to bill of it by now. */
  unbilled: Stretch | null;
}

/** `isp.customer.get` params. */
export interface CustomerGetParams {
  id: string;
  /** How many invoices to send back, newest first. Default 20. */
  invoices?: number;
}

/** What one customer owes and what they have paid in advance. */
export interface Balance {
  customer_id: string;
  /** Still owed on issued invoices, in the invoices' currency. */
  outstanding: Totals;
  /**
   * Received and not yet against an invoice, as it was received: also what is
   * left of a payment that was more than its bills. `isp.payment.settle` sets
   * it against one. Deposits are never in it.
   */
  on_account: Totals;
  /**
   * Credit notes standing against the account rather than one invoice. Not
   * money — nobody can be paid out of it — and it reduces nothing until a
   * note is set against an invoice (`isp.credit.allocate`).
   */
  credit_on_account: Totals;
  /**
   * Settled beyond the total of an issued invoice (paid more than it
   * charged, or credited after it was paid). It stands in the customer's
   * favour and is **not** taken off `outstanding`: show both.
   */
  overpaid: Totals;
  invoices_outstanding: number;
  invoices_overpaid: number;
  oldest_due_at: number | null;
  note: string;
}

// -------------------------------------------------------------------- tariffs

export interface Tariff {
  id: string;
  name: string;
  description: string;
  /** What the plan sells, in Mbit/s. */
  mbit: number;
  /** The speed from the customer, where it is another one. Null: the same. */
  upload_mbit: number | null;
  unit: Unit;
  /** Per megabit for `per_mbit`, the whole plan for `flat`. */
  price: Money;
  period: Period;
  created_at: number;
  updated_at: number;
}

/** A row of `isp.tariffs`: the tariff, flattened, plus what it comes to. */
export interface TariffRow extends Tariff {
  /** `price × mbit` for `per_mbit`, `price` for `flat`. */
  period_price: Money;
  /** How many subscriptions were agreed on these terms, ever. */
  subscriptions: number;
  active_subscriptions: number;
}

/** `isp.tariff.save` params. */
export interface TariffInput {
  /** Omit to create. */
  id?: string;
  name?: string;
  description?: string;
  /** Required, and greater than zero. */
  mbit?: number;
  /** `0` is the same both ways. */
  upload_mbit?: number;
  unit?: Unit;
  price?: MoneyInput;
  period?: Period;
}

export interface SavedTariff {
  tariff: Tariff;
  period_price: Money;
  created: boolean;
  /**
   * Running subscriptions that keep their own copy of the old figures and are
   * therefore untouched by this save. Worth showing: raising a tariff does
   * not raise what anybody already on it pays.
   */
  subscriptions_unaffected: number;
}

export interface Deleted {
  deleted: boolean;
  name: string;
}

// --------------------------------------------------------------- subscriptions

/**
 * A customer on a tariff from a date, holding **its own copy** of the agreed
 * megabits and price. `tariff_id` is provenance only — nothing reads the
 * tariff to work these figures out again, and the tariff may since have
 * changed or gone.
 */
export interface Subscription {
  id: string;
  customer_id: string;
  tariff_id: string;
  /** The tariff's name *as it was* when this was agreed. */
  tariff_name: string;
  mbit: number;
  /** The agreed speed from the customer, where it is another one. */
  upload_mbit: number | null;
  unit: Unit;
  /** The agreed unit price (per megabit, or the flat figure). */
  unit_price: Money;
  /** The agreed figure for one whole period, worked out once. */
  price: Money;
  period: Period;
  started_at: number;
  /**
   * Where it stops. It may be in the future: the plan is `active`, and is
   * billed, until then. {@link SubscriptionRow.last_day} says which day it is.
   */
  ended_at: number | null;
  /** Why it ended, in the words of whoever ended it. */
  end_reason: string;
  state: SubscriptionState;
  /**
   * The calendar its first and last day are days of: the business's offset
   * from UTC, in minutes, when it was agreed. Null on a plan from before this
   * was written down.
   */
  utc_offset_minutes: number | null;
  /** The subscription this one replaced, when terms were amended. */
  amends: string | null;
  note: string;
  created_at: number;
  updated_at: number;
}

/** A row of `isp.subscriptions`. */
export interface SubscriptionRow extends Subscription {
  /** Its first day, in the calendar it was agreed in. */
  first_day: Day;
  /**
   * The last day it is charged for. Null while no end was named — and for
   * terms that never had a day, which read `ended` with no last day.
   */
  last_day: Day | null;
  /** The agreed figure as a monthly one, for comparing plans. Derived. */
  monthly_price: Money;
  /** False when that division rounded. */
  monthly_exact: boolean;
}

/** `isp.subscription.create` params. */
export interface SubscriptionInput {
  customer_id: string;
  tariff_id: string;
  /** Override the tariff's megabits for this customer. */
  mbit?: number;
  /** Override its upload speed; `0` is the same both ways. */
  upload_mbit?: number;
  /** Override the tariff's unit price. Must be in the customer's currency. */
  price?: MoneyInput;
  unit?: Unit;
  period?: Period;
  /** Its first day, charged whole; today by default. */
  first_day?: Day;
  /** The same as a moment, for a caller that has one. One or the other. */
  started_at?: number;
  note?: string;
  /** What is charged once with it, on their next bill. */
  charges?: { description: string; amount: MoneyInput }[];
}

export interface SavedSubscription {
  subscription: Subscription;
  /** The subscription this one replaced, when terms were amended. */
  ended: Subscription | null;
  /** What was agreed with it and waits for the next bill. */
  charges: NextCharge[];
  note: string;
  /**
   * Worth showing, not errors: the first day is also the last day of another
   * plan and is charged on both, or days that are already on a bill were
   * charged at the old terms.
   */
  warnings: string[];
}

/**
 * `isp.subscription.amend` params: change what a customer has and pays from a
 * day. The old terms end the day before and new ones start, so invoices
 * already issued on the old terms stay as they were.
 *
 * `tariff_id` moves them to another tariff: its name, megabits, price, unit
 * and period become theirs, except for what is given here as well. Without
 * it, at least one of `mbit`, `upload_mbit` and `price`. Changing how a price is quoted
 * (`unit`, `period`) needs the price said again, and terms equal to the ones
 * they are on are refused (`invalid`).
 */
export interface AmendParams {
  id: string;
  tariff_id?: string;
  mbit?: number;
  /** `0` is the same both ways. */
  upload_mbit?: number;
  price?: MoneyInput;
  unit?: Unit;
  period?: Period;
  /** The first day of the new terms; today by default. */
  first_day?: Day;
  /** The same as a moment, for a caller that has one. */
  from_at?: number;
  note?: string;
}

/** `isp.subscription.end` params. */
export interface EndSubscriptionParams {
  id: string;
  /**
   * The last day it is charged for; today by default. It may be a day still
   * to come, and the plan goes on until then.
   */
  last_day?: Day;
  /**
   * The same as a moment, for a caller that has one. The moment the plan
   * began (`started_at`) takes back a plan that never ran.
   */
  ended_at?: number;
  /** Kept on the plan and in the audit entry's detail, never in its line. */
  reason?: string;
  /** Take its end back: the plan goes on as if none had been recorded. */
  undo?: boolean;
}

/** What is left to settle of a plan that has ended, or will on a day named. */
export interface Closing {
  /** The terms it was on last. */
  subscription_id: string;
  tariff_name: string;
  /** Null, both of them, for a plan that never had a day. */
  first_day: Day | null;
  last_day: Day | null;
  /**
   * The latest day of it that is on a bill. Null with nothing in `unbilled`
   * is a plan that is on no bill at all and that nothing proposes one for:
   * all of it lies before the month it was entered in, so it may have been
   * billed on paper — and must not be called billed.
   */
  billed_to: Day | null;
  /** The days of it that are on no bill yet: what a final bill is for. */
  unbilled: Stretch | null;
  /** The bills that charge for days after its last one. */
  beyond: Beyond[];
}

/**
 * Days after a plan's last one that a bill charged for. Worked out, and not
 * written anywhere: a refund is a credit note somebody decides on.
 */
export interface Beyond extends Stretch {
  invoice: InvoiceRef;
  /** What the bill charged for them. */
  amount: Money;
}

/** Result of `isp.subscription.end`: the plan, flattened, and what is left. */
export interface EndedSubscription extends Subscription {
  closing: Closing;
  /** Terms that were to follow these and now never will. */
  taken_back: Subscription[];
  /** Days on no terms, between these and the ones before them: after `undo` only. */
  between: BetweenTerms | null;
  warnings: string[];
}

/** Days of a plan that are on none of its terms. */
export interface BetweenTerms {
  /** The earlier terms: taking back their end too gives them these days. */
  subscription_id: string;
  tariff_name: string;
  first_day: string;
  last_day: string;
  days: number;
}

// ----------------------------------------------------------------------- links

/** An upstream link or a tower's feed. */
export interface Link {
  id: string;
  name: string;
  description: string;
  /** The device and interface it is, when Nocturne can see it. */
  device_id: string | null;
  interface: string | null;
  /** The label the customers behind it carry in `service.tower`. */
  tower: string | null;
  /** What it can carry, as somebody wrote it down. */
  capacity_mbit: number;
  /** The wholesale cost of one megabit for one `cost_period`. */
  cost_per_mbit: Money | null;
  cost_period: Period;
  created_at: number;
  updated_at: number;
}

/** `isp.link.save` params. */
export interface LinkInput {
  id?: string;
  name?: string;
  description?: string;
  device_id?: string;
  interface?: string;
  tower?: string;
  /** `0` takes the capacity off again: there is then no ratio to show. */
  capacity_mbit?: number;
  cost_per_mbit?: MoneyInput;
  /**
   * Take the wholesale cost off the link, which leaves no margin to work out
   * (not a cost of nothing). Leaving `cost_per_mbit` out only keeps what is
   * stored; sending both is refused (`invalid`).
   */
  clear_cost?: boolean;
  cost_period?: Period;
}

export interface SavedLink {
  link: Link;
  created: boolean;
}

// -------------------------------------------------------------------- invoices

/** Why a line is not the whole period's price, and the arithmetic. */
export interface Proration {
  covered_ms: number;
  period_ms: number;
  covered_days: number;
  period_days: number;
  /** False when minor units were rounded away. */
  exact: boolean;
  basis: string;
  /**
   * The line charges `covered_days` of `period_days` and nothing else, so the
   * price times the one over the other is the amount. False on a line from
   * before plans were counted in whole days: that one charges `covered_ms` of
   * `period_ms`, and to show its days alone would be a sum that does not come
   * out.
   */
  whole_days: boolean;
}

export interface InvoiceLine {
  id: string;
  kind: LineKind;
  description: string;
  subscription_id: string | null;
  tariff_name: string | null;
  mbit: number | null;
  upload_mbit: number | null;
  /** Which of the customer's single charges this is, when it is one. */
  charge_id: string | null;
  unit: Unit | null;
  unit_price: Money | null;
  /** What one whole period at these terms would have cost. */
  full_period_price: Money | null;
  period_start: number | null;
  period_end: number | null;
  prorated: Proration | null;
  /** Always in the invoice's currency. */
  amount: Money;
}

/**
 * What stretch of time an invoice is for. Written down, because its length
 * does not say: 1 to 28 December is as long as a February and is no month.
 * `charge` is no stretch at all: one thing, dated the day it was written.
 */
export type Span = Period | 'days' | 'charge';

/** Another invoice, as much of it as a link needs. */
export interface InvoiceRef {
  id: string;
  /** Null while it is a draft. */
  number: string | null;
  state: InvoiceState;
}

export interface Invoice {
  id: string;
  /** Allocated when it is issued, never before, never reused. */
  number: string | null;
  customer_id: string;
  /** The customer's name as it was when the invoice was issued. */
  customer_name: string;
  currency: CurrencyCode;
  state: InvoiceState;
  period_start: number;
  period_end: number;
  /** Null on an invoice from before this was written down. */
  span: Span | null;
  /**
   * The one plan this invoice was made for, when it was: the days of the
   * customer's other plans in the same period are still to be billed.
   */
  for_subscription: string | null;
  /** What its total is rounded to, in minor units. Null when it is not. */
  rounding: number | null;
  /**
   * The calendar this invoice was written in: the business's offset from UTC
   * when it was drafted. Its period, its lines' periods, its issue date and
   * its due date are days of *that* calendar for as long as it exists, so
   * show them with this and not with the setting as it is now.
   */
  utc_offset_minutes: number;
  lines: InvoiceLine[];
  total: Money;
  issued_at: number | null;
  due_at: number | null;
  voided_at: number | null;
  void_reason: string;
  /** The invoice issued in this one's place. */
  replaced_by: string | null;
  /** The invoice this one replaces. */
  replaces: string | null;
  note: string;
  created_at: number;
  updated_at: number;
}

/**
 * An invoice with what the payments and the credit notes say about it. The
 * invoice's own fields are flattened in and are untouched; everything derived
 * is beside them. `total − paid − credited = outstanding`.
 */
export interface InvoiceView extends Invoice {
  status: InvoiceStatus;
  /** Recorded against it, in its own currency. */
  paid: Money;
  /**
   * Written off against it by issued credit notes. Kept apart from `paid`:
   * the two answer different questions, and a figure that adds them cannot
   * say how much money came in.
   */
  credited: Money;
  /** Negative when it is settled beyond its total: in the customer's favour. */
  outstanding: Money;
  /**
   * Whole days past its due day, only while `status` is `overdue`: `1`
   * throughout the day after it fell due. Null for every other status — a
   * paid invoice long past its date included — so it says nothing about
   * whether the date has passed.
   */
  days_overdue: number | null;
  /** Newest first. Void payments are here too, with `state: "void"`. */
  payments: Payment[];
  /** Newest first. Void credit notes are here too, with `state: "void"`. */
  credits: CreditNote[];
  /**
   * The invoice it replaces and the one that replaced it, to link to by their
   * numbers: the ids in `replaces` and `replaced_by` are nothing a person can
   * read, and are never shown.
   */
  replaces_invoice: InvoiceRef | null;
  replaced_by_invoice: InvoiceRef | null;
}

/** `isp.invoices` params. */
export interface InvoicesParams {
  customer_id?: string;
  state?: InvoiceState;
  currency?: CurrencyCode | string;
  /**
   * Invoices whose period ends **after** this moment. With `until`, the two
   * select periods that overlap `[since, until)`: a period is half-open, so
   * one month's bounds list that month and not the one before, which ends
   * exactly where it begins.
   */
  since?: number;
  /** Invoices whose period starts before this moment. */
  until?: number;
  /** Default 100, at most 2,000. */
  limit?: number;
  /**
   * The `id` of the last invoice of the page before: this page begins after
   * it, so drafts written in between (they sort first) are not repeated.
   */
  cursor?: string;
}

/**
 * How a billing period is named, in exactly one of three ways — several of
 * them, none or half of one is `invalid`. A month or two days are the ways
 * that cannot go wrong: the engine knows where the business's midnight is, and
 * a browser does not.
 */
export type PeriodParams =
  | {
      /** `"2025-10"`: the days of October. */
      month: string;
      first_day?: undefined;
      last_day?: undefined;
      period_start?: undefined;
      period_end?: undefined;
    }
  | {
      month?: undefined;
      /** Both are part of the period. */
      first_day: Day;
      last_day: Day;
      period_start?: undefined;
      period_end?: undefined;
    }
  | {
      month?: undefined;
      first_day?: undefined;
      last_day?: undefined;
      /**
       * Read as days: the day the first falls on, up to and not including the
       * day the second falls on.
       */
      period_start: number;
      period_end: number;
    };

/** No period named at all: what a plan's own next one, or a single charge, is. */
export interface NoPeriod {
  month?: undefined;
  first_day?: undefined;
  last_day?: undefined;
  period_start?: undefined;
  period_end?: undefined;
}

/** One thing to charge for on a bill that is for no period. */
export interface ChargeInput {
  description: string;
  /** More than nothing, and in the customer's own currency. */
  amount: MoneyInput;
}

/**
 * `isp.invoice.draft` params: one bill for one customer.
 *
 * With a period, whatever of their plans in it is on no bill yet. With a
 * `subscription_id` as well, that plan alone; and with that and no period, the
 * next period of its own (its quarter, its year). With no period and no plan,
 * `charge` or `allow_empty` makes a bill that is for no stretch of time and
 * stands in the way of none.
 */
export type DraftParams = (PeriodParams | NoPeriod) & {
  customer_id: string;
  subscription_id?: string;
  charge?: ChargeInput;
  /** Make a draft with no lines, to add them by hand. */
  allow_empty?: boolean;
  /** Say what the draft would be and write nothing. */
  dry_run?: boolean;
};

/**
 * Why a plan that was in force in a period is not on the bill for it:
 * its days are on a bill already, it is sold by the quarter or the year and
 * this is no such period of it, or it is in another currency.
 */
export type SkipCode = 'billed' | 'own_period' | 'currency';

/** A subscription this invoice deliberately does not charge for. */
export interface Skipped {
  subscription_id: string;
  tariff_name: string;
  code: SkipCode;
  /** The same in a sentence, to be shown. */
  reason: string;
  /**
   * The quarter or year of its own that is on no bill yet and would charge
   * it, when that is what is missing.
   */
  own_period: Stretch | null;
  /** The bill its days are on, when they are on one. */
  on: InvoiceRef | null;
}

export interface DraftedInvoice {
  /** In a dry run, what it would say: its `id` is empty. */
  invoice: Invoice;
  /** Not zeroes: nothing was billed for these, and each says why. */
  skipped: Skipped[];
  warnings: string[];
  /**
   * Days before this period that are on no bill either: what this bill would
   * leave behind it.
   */
  earlier: Stretch | null;
  dry_run: boolean;
}

/**
 * The `details` of a refused `isp.invoice.draft`, so that a screen can lead on
 * from the refusal instead of only repeating it.
 */
export interface DraftRefusal {
  reason: 'billed' | 'nothing' | 'own_period' | 'currency';
  /** The bill that stands in the way, when one does. */
  invoice_id?: string;
  number?: string | null;
  skipped?: Skipped[];
  /** Plans of theirs with days in the period that are on no bill. */
  unbilled?: UnbilledDays[];
}

/** Days of one plan that are on no bill, to be drafted for that plan alone. */
export interface UnbilledDays {
  subscription_id: string;
  tariff_name: string;
  first_day: Day;
  last_day: Day;
}

/**
 * `isp.invoice.issue` params, for one invoice. With `dry_run` it answers what
 * the invoice would be and writes nothing.
 */
export interface IssueParams {
  id: string;
  dry_run?: boolean;
  /**
   * Default: issued + `payment_terms_days` whole days. Read as a **day** of
   * the invoice's own calendar: any instant of the day meant, which may be
   * the day of issue and may not be a day before it. The invoice is overdue
   * once that day is over, not at this instant.
   */
  due_at?: number;
  /**
   * For entering an invoice that already exists on paper (a migration). It
   * may not be in the future.
   */
  issued_at?: number;
  /** Somebody looked at the date and it is right ({@link ClockRefusal}). */
  date_confirmed?: boolean;
}

/**
 * The `details` of a `conflict` whose `reason` is `clock`: a paper would carry
 * today's date as this computer has it, and that is more than 31 days from
 * the last entry in the books. Nothing was written. Show both dates, ask, and
 * send the same call again with `date_confirmed: true`. What writes paper can
 * answer it: a payment, a credit note, a deposit and the end of one, and
 * invoices that are issued. A date somebody typed that is not today is never
 * asked about.
 */
export interface ClockRefusal {
  reason: 'clock';
  now: number;
  last_entry: number;
  /** The calendar both are days of. */
  utc_offset_minutes: number;
}

/**
 * `isp.invoice.issue` params, for several drafts in one go: a preview unless
 * `dry_run` is explicitly `false`. An id that is no invoice stops it before
 * anything is written; a draft that cannot be issued does not stop the others
 * and is in {@link IssueResult.not_issued} with its reason.
 */
export interface IssueManyParams {
  ids: string[];
  dry_run?: boolean;
  due_at?: number;
  issued_at?: number;
  /** As for one ({@link ClockRefusal}); asked once, before any is issued. */
  date_confirmed?: boolean;
}

export interface IssueRow {
  invoice_id: string;
  /** Null in a preview: a number is given when the invoice is issued. */
  number: string | null;
  customer_id: string;
  customer_name: string;
  period_start: number;
  period_end: number;
  /** What stretch that is; `charge` is for none. Null on an older draft. */
  span: Span | null;
  /** The calendar those moments, and `due_at`, are days of. */
  utc_offset_minutes: number;
  total: Money;
  issued_at: number | null;
  due_at: number | null;
}

export interface IssueRefusal {
  invoice_id: string;
  /** Its number, when it is one that was issued already. */
  number: string | null;
  customer_id: string;
  customer_name: string;
  total: Money;
  reason: string;
}

export interface IssueResult {
  dry_run: boolean;
  /**
   * How many were looked at. Every one is in `invoices` or in `not_issued`.
   */
  considered: number;
  /** Not looked at, because the engine began shutting down: drafts still. */
  not_reached: number;
  issued: number;
  /** The invoices that were issued, or in a preview would be. */
  invoices: IssueRow[];
  not_issued: IssueRefusal[];
  /** What the issued ones come to, per currency. Never one number. */
  totals: Totals;
  warnings: string[];
  note: string;
}

/**
 * `isp.invoice.void` and `isp.invoice.reissue` params. The reason is
 * required. Both are refused (`conflict`) while a payment or an issued credit
 * note stands against the invoice. The payment is taken off it first
 * (`isp.payment.take_back`), and can be set against the one that replaces it;
 * the credit note is voided.
 */
export interface VoidParams {
  id: string;
  reason: string;
}

export interface Reissued {
  /** The original, now void and still readable, with its number kept. */
  voided: Invoice;
  /** Its replacement: a draft, so the correction can be made first. */
  draft: Invoice;
  note: string;
}

/**
 * `isp.invoice.line.add` params. Drafts only: a line somebody writes, or the
 * one that rounds the bill, which has no words and no amount of its own.
 */
export type LineInput = { invoice_id: string } & (
  | {
      description: string;
      /** Must be in the invoice's currency. */
      amount: MoneyInput;
    }
  | {
      /**
       * Round this draft's total to this many minor units, now and as often as
       * its lines change ({@link Invoice.rounding}), whatever the setting is.
       * Taking the rounding line off again undoes it.
       */
      round_to: number;
    }
);

/** `isp.invoice.line.remove` params. Drafts only. */
export interface LineRemoveParams {
  invoice_id: string;
  line_id: string;
}

/** `isp.invoice.run` params: bill a period. Previews unless `dry_run: false`. */
export type RunParams = PeriodParams & {
  /**
   * Only these customers. By default every active account, and whoever else
   * had a plan in the period.
   */
  customer_ids?: string[];
  /**
   * The suspended accounts somebody ticked to be billed. The others are left
   * out, by name (`skipped`, code `suspended`).
   */
  suspended_ids?: string[];
  /** Nothing is written unless this is explicitly `false`. Default true. */
  dry_run?: boolean;
  /** Issue each draft as it is made instead of leaving it to be checked. */
  issue?: boolean;
  /** With `issue`: as for one invoice ({@link ClockRefusal}). */
  date_confirmed?: boolean;
};

/** One plan's days on an invoice of a run, and what they come to. */
export interface RunCharge extends Stretch {
  tariff_name: string;
  /** How many days the price is for. Null when it was charged whole. */
  period_days: number | null;
  amount: Money;
}

export interface RunRow {
  customer_id: string;
  customer_name: string;
  /**
   * Not always `active`: somebody who left in the period is billed to their
   * last day, and a suspended account that was ticked is billed as it is.
   */
  state: CustomerState;
  /** Null in a dry run. */
  invoice_id: string | null;
  number: string | null;
  total: Money;
  lines: number;
  charges: RunCharge[];
  /** Single charges that waited for this bill ({@link NextCharge}). */
  once: { description: string; amount: Money }[];
  skipped_subscriptions: Skipped[];
  /** Days before this period that are on no bill either. */
  earlier: Stretch | null;
  /** What the draft says about itself. */
  warnings: string[];
  /**
   * Why a draft the run was asked to issue is still a draft, when it is.
   * The invoice exists; it was not issued, and this is the reason.
   */
  not_issued: string | null;
}

/**
 * Why a run billed nobody for a customer: they are suspended and not ticked;
 * their account is cancelled and a plan of theirs was never given a last day;
 * the period is on a bill already; their plans are sold by the quarter or the
 * year; a plan is in another currency; nothing was in force; or what `reason`
 * says.
 */
export type RunSkipCode =
  | 'suspended'
  | 'open_plan'
  | 'billed'
  | 'own_period'
  | 'currency'
  | 'nothing'
  | 'refused';

export interface RunSkip {
  customer_id: string;
  customer_name: string;
  state: CustomerState;
  code: RunSkipCode;
  /** The same in a sentence, to be shown. */
  reason: string;
  /** When the account came into the state it is left out for. */
  since: number | null;
  /** What a suspended customer's invoice would be, were they ticked. */
  would_be: Money | null;
  /** The bill the period is on already. */
  invoice_id: string | null;
  /** Null while that bill is a draft. */
  number: string | null;
  /**
   * The subscriptions that were in force and could not be charged, each with
   * its own reason. Empty when nothing of theirs was in force. With `billed`
   * it can hold a quarterly or a yearly plan, which the month's bill left out.
   */
  skipped_subscriptions: Skipped[];
  /**
   * With `billed`: the days of their plans in the period that are on no bill
   * all the same, because a plan was sold after that bill was made.
   */
  unbilled: UnbilledDays[];
}

export interface RunResult {
  period_start: number;
  period_end: number;
  /** The same as days, both of them part of it. */
  first_day: Day;
  last_day: Day;
  /** The calendar the period was read in. */
  utc_offset_minutes: number;
  dry_run: boolean;
  /**
   * How many customers the run looked at: every active account, and whoever
   * else had a plan in the period. Every one of them is in `invoices` or in
   * `skipped`: the two always add up to this.
   */
  considered: number;
  /**
   * Customers the run would have looked at and did not, because the engine
   * began shutting down part way; nothing was written for them, and
   * `warnings` says so. Zero otherwise.
   */
  not_reached: number;
  /** How many invoices the run made (or would make), issued ones included. */
  drafted: number;
  issued: number;
  invoices: RunRow[];
  /** Customers deliberately not billed, each by name and with a reason. */
  skipped: RunSkip[];
  /** What the run comes to, per currency. Never one number. */
  totals: Totals;
  /** Anything about the run as a whole that did not go as asked. */
  warnings: string[];
  note: string;
}

// -------------------------------------------------------------------- payments

/**
 * One act of paying: one receipt with one number, whatever it settles. What it
 * settles is a {@link Settlement} for each bill, made when the money came or
 * any time after; what none of them uses is on account. So a list of payments
 * counts money once, on the day it came.
 */
export interface Payment {
  id: string;
  /**
   * The receipt's number, `R-2026-0004`; a kept deposit has the deposit's.
   * Null on a payment from before receipts were numbered.
   */
  number: string | null;
  customer_id: string;
  /** What was handed over. */
  amount: Money;
  method: string;
  reference: string;
  note: string;
  /** Who took it, as it was typed; `''` when nobody said. */
  taken_by: string;
  /** When the money changed hands. */
  at: number;
  state: PaymentState;
  void_reason: string;
  voided_at: number | null;
  /** The deposit this was until it was kept: nothing was handed over then. */
  deposit_id: string | null;
  recorded_at: number;
  /** The bills it was set against, those it was taken off again included. */
  settles: Settlement[];
  /** What no bill has used. Nothing once it is void. */
  on_account: Money;
  /**
   * The bill, the rate and what it settles there, when **all** of it stands
   * against one. Null otherwise: read `settles`.
   */
  invoice_id: string | null;
  conversion: Conversion | null;
  settled: Money | null;
  /** False when that conversion rounded minor units away. */
  settled_exact: boolean;
}

/** So much of one payment, against one bill. */
export interface Settlement {
  id: string;
  payment_id: string;
  customer_id: string;
  invoice_id: string;
  invoice_number: string | null;
  /** How much of what was handed over it uses, in that currency. */
  amount: Money;
  /** The rate it was set at, when the currencies differ. Never recomputed. */
  conversion: Conversion | null;
  /** What it settles, in the invoice's currency. */
  settled: Money;
  settled_exact: boolean;
  /** When it was set against the bill, which can be long after it came. */
  at: number;
  state: 'standing' | 'taken_back';
  /** Why it was taken back. */
  reason: string;
  taken_back_at: number | null;
}

/** `isp.payments` params, and those of `isp.payments.totals`. */
export interface PaymentsParams {
  customer_id?: string;
  /** Payments that settle any of this invoice. */
  invoice_id?: string;
  since?: number;
  until?: number;
  state?: PaymentState;
  /** One way of paying, whatever its capitals. */
  method?: string;
  /** Who took it; `''` is the payments nobody put a name to. */
  taken_by?: string;
  /** Default 100, at most 2,000. */
  limit?: number;
  /** The `id` of the last payment of the page before: this page begins after it. */
  cursor?: string;
}

/** What came in one way, or what one person took. */
export interface Taken {
  /** `''` for the payments that do not say. */
  name: string;
  received: Totals;
  payments: number;
}

/**
 * Result of `isp.payments.totals`: what **all** the payments a list is
 * filtered to come to, and not the page of them on screen.
 */
export interface PaymentTotals {
  /** Void payments and kept deposits are not in it. */
  received: Totals;
  payments: number;
  /** With every filter but the one on the way of paying. */
  by_method: Taken[];
  /** With every filter but the one on the person. */
  by_person: Taken[];
  /** Deposits that became ours: money that was in the drawer before. */
  kept_deposits: Totals;
  /** Customers' money that went into the drawer and out of it again. */
  deposits_taken: Totals;
  deposits_given_back: Totals;
  /** What is held in deposits now, whenever it was left. */
  deposits_held: Totals;
}

/** Which bills money is for. */
export type Settles =
  /** Every unpaid bill, the longest due first, as far as the money goes. */
  | 'oldest_first'
  /** These, each as far as is owed on it or up to `amount` of its currency. */
  | { invoice_id: string; amount?: MoneyInput }[];

/**
 * `isp.payment.record` params.
 *
 * `amount` is what was actually received, once. Leave `settles` out for a
 * payment on account; what is more than the bills ask for stands on account
 * as well. `conversion` is **required** when the money is in a currency other
 * than the bills', and refused when it is not: there is no rate feed, so
 * whoever takes the payment enters what they got.
 */
export interface PaymentInput {
  customer_id: string;
  /** The same as naming this one bill alone in `settles`. */
  invoice_id?: string;
  settles?: Settles;
  /** May be left out with `dry_run`, to be told what the bills come to. */
  amount?: MoneyInput;
  /** With no `amount`: the currency to be told it in. */
  currency?: CurrencyCode | string;
  /** Cash, bank transfer, a wallet — the ISP's own words. Required. */
  method?: string;
  reference?: string;
  note?: string;
  /** Who took it. */
  taken_by?: string;
  /** When the money changed hands; now by default. */
  at?: number;
  conversion?: ConversionInput;
  /** Somebody looked at the date and it is right ({@link ClockRefusal}). */
  date_confirmed?: boolean;
  /** Work out the split and write nothing. */
  dry_run?: boolean;
}

/** One unpaid bill, before and after some money is set against it. */
export interface SplitRow {
  invoice_id: string;
  number: string | null;
  period_start: number;
  period_end: number;
  span: Span | null;
  due_at: number | null;
  days_overdue: number | null;
  utc_offset_minutes: number;
  /** What was owed on it before. */
  outstanding: Money;
  /** What this pays of it; nothing when it is not reached. */
  settles: Money;
  /** What of the money that takes. */
  uses: Money;
  leaves: Money;
}

export interface RecordedPayment {
  dry_run: boolean;
  /** With `dry_run`, as it would be: no id and no number. */
  payment: Payment;
  /** Every bill of theirs that was not paid, the longest due first. */
  split: SplitRow[];
  /** What no bill takes: it is on account. */
  left: Money;
  /**
   * What would pay all the bills asked about, in the payment's currency. Null
   * when none was asked about or none is owed.
   */
  pays_all: Money | null;
  /** The invoice as it now reads, when the payment settles one and no more. */
  invoice: InvoiceView | null;
  /** e.g. the conversion rounded, or some of it stands on account. */
  warnings: string[];
}

/**
 * `isp.payment.settle` params: set money on account against bills. No money
 * comes in by it, so no day's takings change. One of `id` (one receipt) and
 * `customer_id` (all they have on account, the receipt that came first before
 * the next).
 */
export interface SettleParams {
  id?: string;
  customer_id?: string;
  /** Which money, when there are several currencies on account. */
  currency?: CurrencyCode | string;
  /** The longest due first, when it is left out. */
  settles?: Settles;
  /** No more of the money than this. */
  amount?: MoneyInput;
  conversion?: ConversionInput;
  dry_run?: boolean;
}

export interface SettledPayments {
  dry_run: boolean;
  customer_id: string;
  /** The receipts the money came from, as they now read. */
  payments: Payment[];
  split: SplitRow[];
  /** What there was on account in this currency, and what is left there. */
  on_account: Money;
  left: Money;
  pays_all: Money | null;
  warnings: string[];
}

/**
 * `isp.payment.take_back` params: take money off a bill again. It stays
 * received and stands on account. The reason is required.
 */
export interface TakeBackParams {
  /** The payment. */
  id: string;
  /** One {@link Settlement}; all that stand, when it is left out. */
  settlement_id?: string;
  reason: string;
}

export interface TakenBack {
  payment: Payment;
  settlements: Settlement[];
  /** The bills it was taken from, as they now read. */
  invoices: InvoiceView[];
}

/**
 * `isp.payment.void` params. The reason is required. Everything the payment
 * settled is owed again, and one that was a deposit is a deposit again.
 */
export interface VoidPaymentParams {
  id: string;
  reason: string;
}

// ------------------------------------------------------------------- deposits

/** In the drawer and the customer's; given back; ours now; or a mistake. */
export type DepositState = 'held' | 'given_back' | 'kept' | 'void';

/**
 * A customer's money that we hold for something: no payment, in no balance
 * and no revenue. It ends given back, or kept — and then it becomes a payment
 * on account on that day.
 */
export interface Deposit {
  id: string;
  /** `D-2026-0004`. */
  number: string;
  customer_id: string;
  /** In whatever currency was left. */
  amount: Money;
  /** A router, a dish. */
  held_for: string;
  method: string;
  reference: string;
  note: string;
  taken_by: string;
  at: number;
  state: DepositState;
  /** When it was given back, kept or withdrawn. */
  ended_at: number | null;
  /** Who gave it back. */
  ended_by: string;
  /** Why it was kept or withdrawn, or the note it was given back with. */
  ended_note: string;
  /** The payment it became, when it was kept. */
  payment_id: string | null;
  /** Ends that were taken back, oldest first. */
  undone: {
    state: DepositState;
    ended_at: number;
    ended_by: string;
    ended_note: string;
    undone_at: number;
    reason: string;
  }[];
  recorded_at: number;
}

/** `isp.deposits` params. */
export interface DepositsParams {
  customer_id?: string;
  state?: DepositState;
  since?: number;
  until?: number;
  limit?: number;
  cursor?: string;
}

/** `isp.deposit.take` params. */
export interface DepositInput {
  customer_id: string;
  amount: MoneyInput;
  held_for?: string;
  /** Required: it goes back out of the same drawer. */
  method: string;
  reference?: string;
  note?: string;
  taken_by?: string;
  at?: number;
  date_confirmed?: boolean;
}

/** `isp.deposit.give_back` params. Answers the {@link Deposit}. */
export interface GiveBackParams {
  id: string;
  /** Not before the day it was left. */
  at?: number;
  /** Who gave it back. */
  by?: string;
  note?: string;
  date_confirmed?: boolean;
}

/** `isp.deposit.keep` params. The reason is required. */
export interface KeepDepositParams {
  id: string;
  reason: string;
  at?: number;
  date_confirmed?: boolean;
}

export interface KeptDeposit {
  deposit: Deposit;
  /** Money on account, received that day, to set against a bill. */
  payment: Payment;
}

/** Result of `isp.deposit.reopen` (`{id, reason}`): it is held again. */
export interface ReopenedDeposit {
  deposit: Deposit;
  /** The payment it had become, which is void now. */
  voided: Payment | null;
}

// --------------------------------------------------------------- credit notes

/**
 * An amount a customer no longer owes, as a document: a service that was not
 * delivered, a goodwill gesture, an invoice wrong in a way nobody wants to
 * void. It stands beside the invoice's figures and never rewrites them. It is
 * **not money** — `isp.revenue` and `isp.payments` do not see it — and it is
 * not a refund: nothing here says money went back out.
 */
export interface CreditNote {
  id: string;
  /** Its own sequence, visibly not an invoice number: `CN-2026-0001`. */
  number: string;
  customer_id: string;
  /**
   * The invoice it stands against. Null credits the account, and reduces
   * nothing until it is set against an invoice (`isp.credit.allocate`).
   */
  invoice_id: string | null;
  /** Always in the currency the customer is billed in. */
  amount: Money;
  /** Required: why this stopped being owed. */
  reason: string;
  note: string;
  /** When the credit was agreed. */
  at: number;
  /**
   * When a note issued on the account was set against `invoice_id`. Null for
   * one issued against its invoice in the first place, and for one still on
   * the account.
   */
  allocated_at: number | null;
  state: CreditState;
  void_reason: string;
  voided_at: number | null;
  recorded_at: number;
}

/** `isp.credits` params. Newest first. */
export interface CreditsParams {
  customer_id?: string;
  invoice_id?: string;
  /** Agreed at or after this moment. */
  since?: number;
  /** Agreed before this moment. */
  until?: number;
  state?: CreditState;
  /** Default 100, at most 2,000. */
  limit?: number;
  /** The `id` of the last credit note of the page before: this page begins after it. */
  cursor?: string;
}

/**
 * `isp.credit.issue` params.
 *
 * `amount` is more than nothing and in the customer's own currency — no
 * money moves, so there is no rate and no conversion. Against an invoice
 * (issued, theirs) the notes may not come to more than its **total**; that
 * cap is not what is left outstanding, so an invoice already paid can still
 * be credited, which leaves the customer in credit and says so in
 * `warnings`. Leave `invoice_id` out to credit the account.
 */
export interface CreditInput {
  customer_id: string;
  invoice_id?: string;
  amount: MoneyInput;
  /** Required. */
  reason: string;
  note?: string;
  /** When it was agreed; now by default. */
  at?: number;
  /** Somebody looked at the date and it is right ({@link ClockRefusal}). */
  date_confirmed?: boolean;
}

/** Result of `isp.credit.issue` and `isp.credit.allocate`. */
export interface IssuedCredit {
  credit: CreditNote;
  /** The invoice as it now reads, when the note stands against one. */
  invoice: InvoiceView | null;
  /** e.g. the invoice is now settled beyond its total, or the note is on the account. */
  warnings: string[];
}

/**
 * `isp.credit.allocate` params: set a note that is on the account against
 * one issued invoice of the same customer, under the same cap as a note
 * issued against it. Once only — moving a note is a void, with its reason,
 * and a new note. Whole notes only.
 */
export interface AllocateCreditParams {
  /** The credit note. */
  id: string;
  invoice_id: string;
}

/** `isp.credit.void` params. The reason is required; the debt comes back. */
export interface VoidCreditParams {
  id: string;
  reason: string;
}

// -------------------------------------------------------------------- arrears

/** One age band of what is owed, in one currency. */
export interface Bucket {
  /** `not yet due`, `1–30 days`, …, `over 90 days`. */
  label: string;
  /** Days overdue this band starts at; `-1` for "not yet due". */
  from_days: number;
  /** Null on the last band. */
  to_days: number | null;
  amount: Money;
  invoices: number;
}

/** What is owed in one currency, aged. Never a row in a bigger sum. */
export interface CurrencyArrears {
  currency: CurrencyCode;
  total: Money;
  /** Owed but not yet due, kept out of `overdue`. */
  not_yet_due: Money;
  overdue: Money;
  buckets: Bucket[];
  customers: number;
  invoices: number;
}

/** What one customer owes, in one currency, and what ringing them takes. */
export interface CustomerArrears {
  customer_id: string;
  /** `(deleted customer)` when the ledger outlived the record. */
  customer_name: string;
  code: string;
  state: CustomerState;
  phone: string;
  address: string;
  tower: string | null;
  outstanding: Money;
  /** The part of it whose day is over. */
  overdue: Money;
  /**
   * Days overdue of their oldest unpaid invoice, counted exactly as an
   * invoice's own `days_overdue`; null when nothing of theirs is overdue
   * (which includes an invoice that falls due today).
   */
  oldest_days: number | null;
  invoices: number;
  /**
   * The day they said they would pay, while a bill it was about is unpaid.
   * `in_days` is 0 on the day and negative once it is over.
   */
  promise: (PaymentPromise & { in_days: number }) | null;
  /**
   * Their money on account and in deposits. Beside what they owe and never
   * taken off it.
   */
  on_account: Totals;
  deposits: Totals;
}

/** What stands in one customer's favour, in one currency. */
export interface CustomerOverpaid {
  customer_id: string;
  /** `(deleted customer)` when the ledger outlived the record. */
  customer_name: string;
  state: CustomerState;
  overpaid: Money;
  /** How many of their invoices are settled beyond their total. */
  invoices: number;
}

export interface Arrears {
  as_of: number;
  /**
   * One aged report per currency. **There is no total across them** and
   * nowhere to put one: render them side by side.
   */
  by_currency: CurrencyArrears[];
  /**
   * In the order to work through: a promise whose day has come, then the
   * longest overdue, then what is not due yet, and last a promise for a day
   * to come. One row per customer per currency.
   */
  customers: CustomerArrears[];
  /**
   * Settled beyond the total of an issued invoice, per currency: it stands
   * in customers' favour and is **not** taken off any figure above.
   */
  overpaid: Totals;
  /** Who is in credit, largest first within each currency. */
  customers_overpaid: CustomerOverpaid[];
  note: string;
}

/** `isp.arrears` params. */
export interface ArrearsParams {
  customer_id?: string;
}

// -------------------------------------------------------------------- revenue

/** Ask for one figure instead of several, at rates you supply. */
export interface ConvertRequest {
  to: CurrencyCode | string;
  /** A rate for every currency in the total, or the call is refused. */
  rates: ConversionInput[];
  /** When these rates are from; now by default. */
  at?: number;
}

export interface ConvertedRevenue {
  issued: Converted;
  received: Converted;
}

/** `isp.revenue` params. */
export interface RevenueParams {
  since: number;
  /** Default: just after now, so an invoice issued this instant is included. */
  until?: number;
  convert?: ConvertRequest;
}

export interface Revenue {
  since: number;
  until: number;
  /** Invoiced in the window, per currency. */
  issued: Totals;
  /** Received in the window, in the currency it was received in. */
  received: Totals;
  /** Owed right now, per currency. */
  outstanding: Totals;
  invoices_issued: number;
  /** Only when the caller supplied the rates. Labelled a conversion. */
  converted: ConvertedRevenue | null;
  note: string;
}

// ----------------------------------------------------------- used against sold

/** The window a figure covers, and which resolution it came from. */
export interface UsageWindow {
  since: number;
  until: number;
  /** `raw`, `5m` or `1h`, as the monitor answered. */
  rollup: string;
}

/** What is actually passing, in Mbit/s. */
export interface UsageFigure {
  in_mbit: number | null;
  out_mbit: number | null;
  /** The figure a plan is compared against, per the `usage_basis` setting. */
  used_mbit: number;
  /** Which direction that is, in words. Show it. */
  basis: string;
  /**
   * The moment the figure is from, for a latest reading — always within the
   * usage window, or there would be no figure. Show it: a latest reading is
   * only as current as this.
   */
  at: number | null;
  /** The window it averages, for a windowed reading. */
  window: UsageWindow | null;
  peak_mbit: number | null;
  samples: number | null;
  /** What the interface itself says it can carry. */
  speed_mbit: number | null;
}

/** What one customer was sold, and what they are using. */
export interface UsedAgainstSold {
  customer_id: string;
  customer_name: string;
  state: CustomerState;
  /**
   * The sum of their active subscriptions. **Null means they have none** —
   * not a plan of zero megabits.
   */
  sold_mbit: number | null;
  subscriptions: number;
  device_id: string | null;
  interface: string | null;
  /** Null whenever `coverage` is not `measured`. */
  used: UsageFigure | null;
  coverage: Coverage;
  /** Why, in a sentence fit to show somebody. */
  coverage_note: string;
  /** Only when both numbers exist. 140 and 4 are both worth knowing. */
  of_plan_pct: number | null;
}

export interface CoverageCount {
  coverage: Coverage;
  customers: number;
  note: string;
}

export interface UsageReport {
  rows: UsedAgainstSold[];
  /** How many customers this report is of: the page that was asked for. */
  customers: number;
  /**
   * How many customers match the filter in all. More than `customers` when
   * this is one page of them — and then every count here is of this page.
   */
  matching: number;
  /** Pass back as `cursor` for the next page; null on the last one. */
  next_cursor: string | null;
  /** How many have a usage figure at all. */
  measured: number;
  without_usage: number;
  /** The reasons the rest have none, counted. Put this on the screen. */
  coverage: CoverageCount[];
  window: UsageWindow | null;
  note: string;
}

/** `isp.usage` params: one customer, or the page the filters describe. */
export interface UsageParams {
  customer_id?: string;
  query?: string;
  state?: CustomerState;
  currency?: CurrencyCode | string;
  tower?: string;
  device_id?: string;
  /** Default 200, at most 2,000: the page of customers the report covers. */
  limit?: number;
  /** The `next_cursor` of the page before, as for `isp.customers`. */
  cursor?: string;
  /** Average over a window instead of taking the latest reading. */
  since?: number;
  until?: number;
}

// ------------------------------------------------------------------- capacity

export interface LinkCapacity {
  link_id: string;
  link_name: string;
  tower: string | null;
  device_id: string | null;
  interface: string | null;
  capacity_mbit: number;
  /** `declared` or `interface_speed` — say which on screen. */
  capacity_basis: 'declared' | 'interface_speed';
  /** The active plans of the active customers behind it. */
  sold_mbit: number;
  /** Sold to suspended accounts: still sold, counted apart. */
  suspended_mbit: number;
  customers: number;
  suspended_customers: number;
  /** Sold ÷ capacity. Null when no capacity is recorded. */
  ratio: number | null;
  /** `3.0:1`, or a sentence when there is no ratio to show. */
  ratio_text: string;
  /** What it is actually carrying, when that can be measured. */
  measured: UsageFigure | null;
  coverage: Coverage;
  coverage_note: string;
  note: string;
}

/** `isp.capacity` params. */
export interface CapacityParams {
  link_id?: string;
  tower?: string;
  /** Average over a window instead of taking the latest reading. */
  since?: number;
  until?: number;
}

// --------------------------------------------------------------------- margin

export interface Margin {
  of: 'link' | 'tower' | 'customer';
  id: string;
  name: string;
  /** Revenue for one month, per currency — never summed across them. */
  revenue: Totals;
  /** What the bandwidth costs for one month. Null when no cost is recorded. */
  cost: Money | null;
  /** Revenue minus cost, **in the cost's currency only**. */
  margin: Money | null;
  /** Revenue in currencies the cost is not in: left exactly as it is. */
  unconverted: Totals;
  cost_mbit: number | null;
  /** False when a figure here came out of a division that rounded. */
  exact: boolean;
  note: string;
}

/** `isp.margin` params: a link, a tower, or one customer. */
export interface MarginParams {
  link_id?: string;
  tower?: string;
  customer_id?: string;
}

// -------------------------------------------------------------------- summary

export interface StateCount {
  state: CustomerState | string;
  customers: number;
}

export interface CurrencyCount {
  currency: CurrencyCode;
  customers: number;
}

export interface InvoiceCounts {
  draft: number;
  issued: number;
  void: number;
  /** Issued, due and still short. */
  overdue: number;
}

export interface UsageCoverage {
  with_device_and_interface: number;
  with_device_only: number;
  without_device: number;
  /** Without monitoring, no customer has a usage figure. */
  monitoring_present: boolean;
  note: string;
}

/**
 * Result of `isp.summary` (no params): counts, states and per-currency money.
 *
 * This is the only result in the feature with **no personal detail in it** —
 * no name, no phone number, no email, no address — and it is therefore the
 * only one that may be put in front of a model.
 */
export interface Summary {
  customers: number;
  by_state: StateCount[];
  by_currency: CurrencyCount[];
  subscriptions_active: number;
  /** The megabits of every active subscription. */
  sold_mbit: number;
  tariffs: number;
  links: number;
  invoices: InvoiceCounts;
  /** Per currency, with no total across them. */
  arrears: CurrencyArrears[];
  /** The last 30 days, per currency as received. */
  received_30d: Totals;
  usage_coverage: UsageCoverage;
  note: string;
}

// --------------------------------------------------------------------- events

/** `isp.changed`: records a screen should refetch. */
export interface IspChanged {
  /**
   * Some of `customers`, `tariffs`, `charges` (the price list), `subscriptions`,
   * `links` — and `credits`
   * when a credit note on the account was issued or voided, which moves a
   * balance and no invoice.
   */
  kinds: string[];
}

/** `isp.invoices.changed`. The `issued` event carries the figure too. */
export interface IspInvoicesChanged {
  change: 'drafted' | 'issued' | 'voided' | 'updated';
  ids: string[];
  customer_ids: string[];
  /** Only on `issued`. */
  currency?: CurrencyCode;
  /** Only on `issued`. Whole minor units of `currency`. */
  total_minor?: number;
  /** Only on `issued`. */
  due_at?: number | null;
}

/** `isp.payments.changed`. */
export interface IspPaymentsChanged {
  /** `settled` and `taken_back`: set against bills, or off them again. */
  change: 'recorded' | 'settled' | 'taken_back' | 'voided';
  ids: string[];
  customer_ids: string[];
  /** Every bill that reads differently for it. */
  invoice_ids: string[];
}

/** `isp.deposits.changed`. */
export interface IspDepositsChanged {
  change: 'taken' | 'given_back' | 'kept' | 'reopened' | 'voided';
  ids: string[];
  customer_ids: string[];
}

/**
 * `isp.credits.changed`. Each of these is also followed by an
 * `isp.invoices.changed {change: "updated"}` naming the invoice the note
 * stands against, or by `isp.changed {kinds: ["credits"]}` for a note on the
 * account.
 */
export interface IspCreditsChanged {
  change: 'issued' | 'allocated' | 'voided';
  ids: string[];
  customer_ids: string[];
  /** Empty for a note on the account. */
  invoice_ids: string[];
}

// -------------------------------------------------------------------- methods

/**
 * Every method of this feature, with its parameter and result types.
 *
 * | Method | Params | Result |
 * |---|---|---|
 * | `isp.currencies` | — | {@link CurrencyRow}[] |
 * | `isp.summary` | — | {@link Summary} |
 * | `isp.customers` | {@link CustomersParams} | {@link CustomerPage} |
 * | `isp.customer.get` | {@link CustomerGetParams} | {@link CustomerDetail} |
 * | `isp.customer.save` | {@link CustomerInput} | {@link SavedCustomer} |
 * | `isp.customer.state` | {@link CustomerStateParams} | {@link StateChange} |
 * | `isp.customer.promise` | {@link PromiseParams} | {@link Customer} |
 * | `isp.customer.delete` | `{id: string}` | {@link DeletedCustomer} |
 * | `isp.next_bill.add` | {@link NextBillInput} | {@link NextBill} |
 * | `isp.next_bill.remove` | {@link NextBillRemoveParams} | {@link NextBill} |
 * | `isp.tariffs` | — | {@link TariffRow}[] |
 * | `isp.tariff.save` | {@link TariffInput} | {@link SavedTariff} |
 * | `isp.tariff.delete` | `{id: string}` | {@link Deleted} |
 * | `isp.charges` | — | {@link PricedCharge}[] |
 * | `isp.charge.save` | {@link PricedChargeInput} | {@link SavedCharge} |
 * | `isp.charge.delete` | `{id: string}` | {@link Deleted} |
 * | `isp.subscriptions` | `{customer_id?, tariff_id?, state?}` | {@link SubscriptionRow}[] |
 * | `isp.subscription.create` | {@link SubscriptionInput} | {@link SavedSubscription} |
 * | `isp.subscription.amend` | {@link AmendParams} | {@link SavedSubscription} |
 * | `isp.subscription.end` | {@link EndSubscriptionParams} | {@link EndedSubscription} |
 * | `isp.links` | — | {@link Link}[] |
 * | `isp.link.save` | {@link LinkInput} | {@link SavedLink} |
 * | `isp.link.delete` | `{id: string}` | {@link Deleted} |
 * | `isp.invoices` | {@link InvoicesParams} | {@link InvoiceView}[] |
 * | `isp.invoice.get` | `{id: string}` | {@link InvoiceView} |
 * | `isp.invoice.draft` | {@link DraftParams} | {@link DraftedInvoice} |
 * | `isp.invoice.run` | {@link RunParams} | {@link RunResult} |
 * | `isp.invoice.line.add` | {@link LineInput} | {@link Invoice} |
 * | `isp.invoice.line.remove` | {@link LineRemoveParams} | {@link Invoice} |
 * | `isp.invoice.issue` | {@link IssueParams} | {@link Invoice} |
 * | `isp.invoice.issue` | {@link IssueManyParams} | {@link IssueResult} |
 * | `isp.invoice.void` | {@link VoidParams} | {@link Invoice} |
 * | `isp.invoice.reissue` | {@link VoidParams} | {@link Reissued} |
 * | `isp.payments` | {@link PaymentsParams} | {@link Payment}[] |
 * | `isp.payments.totals` | {@link PaymentsParams} | {@link PaymentTotals} |
 * | `isp.payment.record` | {@link PaymentInput} | {@link RecordedPayment} |
 * | `isp.payment.settle` | {@link SettleParams} | {@link SettledPayments} |
 * | `isp.payment.take_back` | {@link TakeBackParams} | {@link TakenBack} |
 * | `isp.payment.void` | {@link VoidPaymentParams} | {@link Payment} |
 * | `isp.deposits` | {@link DepositsParams} | {@link Deposit}[] |
 * | `isp.deposit.take` | {@link DepositInput} | {@link Deposit} |
 * | `isp.deposit.give_back` | {@link GiveBackParams} | {@link Deposit} |
 * | `isp.deposit.keep` | {@link KeepDepositParams} | {@link KeptDeposit} |
 * | `isp.deposit.reopen` | `{id: string, reason: string}` | {@link ReopenedDeposit} |
 * | `isp.deposit.void` | `{id: string, reason: string}` | {@link Deposit} |
 * | `isp.credits` | {@link CreditsParams} | {@link CreditNote}[] |
 * | `isp.credit.issue` | {@link CreditInput} | {@link IssuedCredit} |
 * | `isp.credit.allocate` | {@link AllocateCreditParams} | {@link IssuedCredit} |
 * | `isp.credit.void` | {@link VoidCreditParams} | {@link CreditNote} |
 * | `isp.arrears` | {@link ArrearsParams} | {@link Arrears} |
 * | `isp.revenue` | {@link RevenueParams} | {@link Revenue} |
 * | `isp.usage` | {@link UsageParams} | {@link UsageReport} |
 * | `isp.capacity` | {@link CapacityParams} | {@link LinkCapacity}[] |
 * | `isp.margin` | {@link MarginParams} | {@link Margin}[] |
 *
 * The events: `isp.changed` ({@link IspChanged}), `isp.invoices.changed`
 * ({@link IspInvoicesChanged}), `isp.payments.changed`
 * ({@link IspPaymentsChanged}), `isp.deposits.changed`
 * ({@link IspDepositsChanged}) and `isp.credits.changed`
 * ({@link IspCreditsChanged}). The settings (section `isp`,
 * {@link IspSettings}) are read and saved with the core's `settings.get` and
 * `settings.set`, which publishes `settings.changed {section, value}`.
 *
 * Error codes worth handling by name: `invalid` (the request is wrong — a
 * float amount, an unknown currency, a missing rate), `conflict` (it clashes
 * with what exists — an issued invoice, a period already billed, a customer
 * with a ledger) and `not_found`. Every message is written to be shown, and
 * names a bill by its number; what a screen needs to link to it is in the
 * error's `details` ({@link DraftRefusal}).
 */
export type IspMethod =
  | 'isp.currencies'
  | 'isp.summary'
  | 'isp.customers'
  | 'isp.customer.get'
  | 'isp.customer.save'
  | 'isp.customer.state'
  | 'isp.customer.promise'
  | 'isp.customer.delete'
  | 'isp.next_bill.add'
  | 'isp.next_bill.remove'
  | 'isp.tariffs'
  | 'isp.tariff.save'
  | 'isp.tariff.delete'
  | 'isp.charges'
  | 'isp.charge.save'
  | 'isp.charge.delete'
  | 'isp.subscriptions'
  | 'isp.subscription.create'
  | 'isp.subscription.amend'
  | 'isp.subscription.end'
  | 'isp.links'
  | 'isp.link.save'
  | 'isp.link.delete'
  | 'isp.invoices'
  | 'isp.invoice.get'
  | 'isp.invoice.draft'
  | 'isp.invoice.run'
  | 'isp.invoice.line.add'
  | 'isp.invoice.line.remove'
  | 'isp.invoice.issue'
  | 'isp.invoice.void'
  | 'isp.invoice.reissue'
  | 'isp.payments'
  | 'isp.payments.totals'
  | 'isp.payment.record'
  | 'isp.payment.settle'
  | 'isp.payment.take_back'
  | 'isp.payment.void'
  | 'isp.deposits'
  | 'isp.deposit.take'
  | 'isp.deposit.give_back'
  | 'isp.deposit.keep'
  | 'isp.deposit.reopen'
  | 'isp.deposit.void'
  | 'isp.credits'
  | 'isp.credit.issue'
  | 'isp.credit.allocate'
  | 'isp.credit.void'
  | 'isp.arrears'
  | 'isp.revenue'
  | 'isp.usage'
  | 'isp.capacity'
  | 'isp.margin';
