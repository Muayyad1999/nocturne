/**
 * What the records are called on screen: account states, pricing units,
 * billing periods, and what a subscription says. No React in here.
 *
 * The account states are the part worth being careful about. `suspended` is a
 * decision about an account, and `isp.customer.state` records it and answers
 * `device_changed: false` — nothing in the feature can reach a device
 * (`docs/dev/features/isp.md`: "a billing bug that disconnects a paying
 * customer is a worse failure than a late suspension"). So the words here say
 * what marking an account does, and none of them promises that a service will
 * stop: {@link STATE_WORDS} is the only place those sentences exist, and
 * `records.test.ts` reads every one of them for a promise to cut somebody
 * off.
 */

import type {
  CurrencyCode,
  CurrencyRow,
  CustomerState,
  Link,
  LinkInput,
  Money,
  MoneyInput,
  Period,
  SubscriptionRow,
  Unit,
} from '@/api/types/isp';
import type { StatusTone } from '@/design/tone';
import { formatCount } from '@/lib/format';
import { formatMoney, plainAmount } from './money';

export interface StateWords {
  label: string;
  tone: StatusTone;
  /** What this state means for the ledger. */
  meaning: string;
  /** What marking it does — and does not do. Shown before it is done. */
  consequence: string;
}

export const STATE_WORDS: Record<CustomerState, StateWords> = {
  active: {
    label: 'Active',
    tone: 'ok',
    meaning: 'Billed as normal. Their plans are counted as sold on the links they are behind.',
    consequence:
      'The account is marked active, and a billing run bills it again. Nothing is sent to a device: if their port was shut on the router it is still shut, and opening it is a change somebody makes there.',
  },
  suspended: {
    label: 'Suspended',
    tone: 'warn',
    meaning:
      'A decision about the account: a billing run leaves it out by name until somebody ticks it, and what it was sold is still counted against the link, apart.',
    consequence:
      'This records a decision about the account and nothing else: Nocturne does not configure anything here, so the service keeps running until somebody changes the router. Their plans go on as well, until each is ended.',
  },
  cancelled: {
    label: 'Cancelled',
    tone: 'idle',
    meaning:
      'Closed. Their invoices and payments stay, because somebody will ask about them, and no new plan can be sold on the account.',
    consequence:
      'The account is closed, and the plans still running on it end on the last day given here. Its invoices and payments are kept. Nothing is sent to a device: their port may still be open, and shutting it is a change somebody makes on the router.',
  },
};

export const UNIT_WORDS: Record<Unit, string> = {
  per_mbit: 'per megabit',
  flat: 'flat',
};

export const PERIOD_WORDS: Record<Period, string> = {
  monthly: 'a month',
  quarterly: 'a quarter',
  yearly: 'a year',
};

/** One period of each kind, for a sentence: "its next quarter". */
export const PERIOD_NOUNS: Record<Period, string> = {
  monthly: 'month',
  quarterly: 'quarter',
  yearly: 'year',
};

/** How the price is quoted, for the field it is typed in. */
export const UNIT_PRICE_WORDS: Record<Unit, string> = {
  per_mbit: 'Price per megabit',
  flat: 'Price of the plan',
};

/** A plan's speed: `10 Mbit/s`, and `10/2 Mbit/s` where it is slower from the customer. */
export function speedText(row: { mbit: number; upload_mbit?: number | null }): string {
  const up = row.upload_mbit == null ? '' : `/${formatCount(row.upload_mbit)}`;
  return `${formatCount(row.mbit)}${up} Mbit/s`;
}

/**
 * What the upload field holds, as the engine is told it: empty is the same
 * both ways, which is said as `0`. Null for what is no whole number.
 */
export function uploadOf(text: string): number | null {
  const typed = text.trim();
  if (typed === '') return 0;
  return /^[1-9]\d*$/.test(typed) ? Number(typed) : null;
}

/**
 * What a subscription sells, in words: the megabits and how the price was
 * quoted. The figures are the subscription's **own copy** of what was agreed,
 * never today's tariff.
 */
export function termsText(
  row: Pick<SubscriptionRow, 'mbit' | 'unit' | 'period'> & { upload_mbit?: number | null },
): string {
  return `${speedText(row)}, ${UNIT_WORDS[row.unit]}, ${PERIOD_WORDS[row.period]}`;
}

/**
 * Terms with their price, for the line that says what they were and what they
 * become. The price is said the way it was quoted: a figure for each megabit
 * is not multiplied out here, because what the whole plan comes to is the
 * engine's to work out.
 */
export function agreedText(
  terms: Pick<SubscriptionRow, 'mbit' | 'unit' | 'period'> & { upload_mbit?: number | null },
  price: string,
): string {
  return `${speedText(terms)} ${
    terms.unit === 'flat' ? `for ${price}` : `at ${price} per megabit`
  } ${PERIOD_WORDS[terms.period]}`;
}

/** So many minor units of a currency, written out: "250 IQD", "0.05 USD". */
export function minorText(row: Pick<CurrencyRow, 'code' | 'digits'>, minor: number): string {
  return formatMoney({
    currency: row.code,
    minor,
    digits: row.digits,
    text: plainAmount(minor, row.digits),
  });
}

/**
 * The notes of a currency that has no coins, the smallest first, in its minor
 * units. Only where that is known: elsewhere there is small change, or nobody
 * has said, and then nothing is claimed about what can be paid.
 */
const NOTES: Readonly<Record<string, readonly number[]>> = { IQD: [250, 500, 1000] };

/**
 * What a bill in a currency can be rounded to, in its minor units: what
 * people have in their pockets. For the dinar that is its notes; elsewhere
 * the small coins, and round sums above them. A step some script stored is in
 * the list too, or it could not be shown.
 */
export function roundingChoices(
  row: Pick<CurrencyRow, 'code' | 'digits'>,
  stored = 0,
): { value: number; label: string }[] {
  const notes = NOTES[row.code];
  const steps =
    notes ??
    (row.digits === 0
      ? [10, 50, 100, 500, 1000]
      : row.digits >= 3
        ? [5, 10, 50, 100, 250, 500, 1000]
        : [5, 10, 25, 50, 100]);
  const all = stored > 0 && !steps.includes(stored) ? [...steps, stored] : [...steps];
  return [
    { value: 0, label: 'Off: the exact sum' },
    ...all
      .sort((one, other) => one - other)
      .map((step) => ({
        value: step,
        label: `To the nearest ${minorText(row, step)}${
          step === notes?.[0] ? ', the smallest note' : ''
        }`,
      })),
  ];
}

/** Bills whose sums no notes add up to. */
export interface NotPaidInNotes {
  currency: CurrencyCode;
  digits: number;
  /** The smallest note there is, in minor units. */
  note: number;
  /** What the first of them comes to. */
  total: Money;
  /** How many of them there are, and among how many bills. */
  bills: number;
  among: number;
}

/**
 * Which of these sums cannot be paid with the notes there are: 27 097 dinars,
 * where the smallest is 250. `null` when they all can, and for a currency
 * with small change.
 */
export function notPaidInNotes(totals: readonly Money[]): NotPaidInNotes | null {
  const smallest = (total: Money) => NOTES[total.currency]?.[0];
  const over = totals.filter((total) => {
    const note = smallest(total);
    return note !== undefined && total.minor > 0 && total.minor % note !== 0;
  });
  const [first] = over;
  const note = first && smallest(first);
  if (!first || note === undefined) return null;
  return {
    currency: first.currency,
    digits: first.digits,
    note,
    total: first,
    bills: over.filter((total) => total.currency === first.currency).length,
    among: totals.length,
  };
}

/** The same, said under the bill or above a run's. */
export function notPaidText(bills: NotPaidInNotes): string {
  const note = minorText({ code: bills.currency, digits: bills.digits }, bills.note);
  const what =
    bills.among === 1
      ? formatMoney(bills.total)
      : `${formatCount(bills.bills)} of these bills in ${bills.currency}`;
  return `${what} cannot be paid in notes: the smallest is ${note}.`;
}

/** Why a subscription's figures do not move when the tariff does. */
export const AGREED_NOTE =
  'A subscription keeps its own copy of the megabits and the price that were agreed. ' +
  'Changing the tariff does not change what anybody already on it pays.';

/** What amending does, which is not editing: the old terms end, the new ones start. */
export const AMEND_NOTE =
  'Move them to another tariff, or change the megabits and the price they agreed to. The old ' +
  'terms count up to the day before, and the new ones from their first day. Invoices already ' +
  'issued on the old terms are untouched and still say what they said.';

/** What the link dialog holds when it is saved. */
export interface LinkForm {
  name: string;
  description: string;
  tower: string;
  deviceId: string;
  iface: string;
  /** The capacity field as typed: a whole number, or empty for none. */
  capacity: string;
  /** The cost as parsed, or `null` when the field is empty. */
  cost: MoneyInput | null;
  costPeriod: Period;
}

/**
 * The parameters of `isp.link.save` for a form.
 *
 * `isp.link.save` keeps whatever a save leaves out — that is how a save of
 * the name alone leaves the capacity alone — so an emptied field cannot be
 * sent as an absent one: the dialog would say "updated", reopen with the old
 * figure, and the margin would go on subtracting a cost that somebody had
 * removed. Taking a figure off a link that has one is therefore said
 * outright: `capacity_mbit: 0`, and `clear_cost: true`. A new link, or one
 * that never had the figure, sends neither.
 */
export function linkInput(form: LinkForm, existing: Link | null): LinkInput {
  const capacity = form.capacity.trim();
  return {
    ...(existing ? { id: existing.id } : {}),
    name: form.name.trim(),
    description: form.description.trim(),
    tower: form.tower.trim(),
    device_id: form.deviceId.trim(),
    interface: form.iface.trim(),
    ...(capacity !== ''
      ? { capacity_mbit: Number(capacity) }
      : existing && existing.capacity_mbit !== 0
        ? { capacity_mbit: 0 }
        : {}),
    cost_period: form.costPeriod,
    ...(form.cost !== null
      ? { cost_per_mbit: form.cost }
      : existing?.cost_per_mbit
        ? { clear_cost: true }
        : {}),
  };
}

/**
 * A whole number between `min` and `max` from a settings field, or `null`.
 * Digits only: no sign, no point and no thousands separator, so nothing is
 * read as a different number than the one that was typed.
 */
export function parseWholeNumber(text: string, min: number, max: number): number | null {
  if (!/^\d+$/.test(text.trim())) return null;
  const value = Number(text.trim());
  return Number.isSafeInteger(value) && value >= min && value <= max ? value : null;
}

/**
 * The arrears report's band edges, `30, 60, 90`, or `null` when the text is
 * not a list of whole days greater than zero, each larger than the one
 * before. The engine would sort and de-duplicate a list that was not; it is
 * refused here instead, so that what is saved is what was typed.
 */
export function parseBands(text: string): number[] | null {
  const parts = text
    .split(',')
    .map((part) => part.trim())
    .filter((part) => part !== '');
  if (parts.length === 0) return null;
  const bands: number[] = [];
  for (const part of parts) {
    const days = parseWholeNumber(part, 1, 36_500);
    const last = bands[bands.length - 1];
    if (days === null || (last !== undefined && days <= last)) return null;
    bands.push(days);
  }
  return bands;
}
