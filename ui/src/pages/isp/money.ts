/**
 * Money, and the four things a screen is allowed to do with it. No React in
 * here.
 *
 * The backend's `Money` is a whole number of minor units with the currency
 * beside it (`api/types/isp.ts`), and the minor unit is **not** always a
 * hundredth: `{minor: 1000}` is ten dollars in `USD` (2 digits), a thousand
 * dinars in `IQD` (0 digits) and one dinar in `JOD` (3). So:
 *
 * * **Nothing here divides by a hundred, and nothing calls `toFixed`.**
 *   {@link amountText} places the decimal point by moving along the digits of
 *   `minor` as a string, using the `digits` the backend sent with it. A
 *   float never enters the arithmetic, so there is nothing to round.
 * * **An amount somebody types never becomes a float either.**
 *   {@link parseAmount} reads what people write, `50,000` and `٥٠٬٠٠٠`, and
 *   returns whole minor units, worked out by padding the fraction and
 *   concatenating the digits. `25.5` in USD is `2550`, and `1.5` in IQD is a
 *   refusal rather than `1`, because a dinar has no halves. The backend
 *   refuses a JSON float as firmly, and its message says so — this exists so
 *   the person is told before the round trip, not instead of it.
 * * **Several currencies are several figures.** {@link formatTotals} returns
 *   one string per currency and there is deliberately no function here that
 *   adds them: the API returns `Totals` with no scalar on purpose, and a
 *   single mixed figure would be invented. A converted figure comes from the
 *   backend as {@link Converted}, which carries its rates and its date, and
 *   is labelled a conversion wherever it is shown.
 * * **A division is reported as one.** {@link divide} does integer division
 *   in `BigInt` and says whether it was exact, so "margin per megabit" can
 *   be shown without quietly losing minor units.
 * * **"Minor units" is a word for this file and not for a sentence.** Whoever
 *   takes the money thinks in dinars and dollars, so an amount is echoed as an
 *   amount, and a rate is typed the way it was quoted — `1.08` dollars to the
 *   euro, `1320` dinars to the dollar — and only {@link parseRate} knows that
 *   the first of those goes on the wire as 108 (`words.test.ts`).
 * * **A column of money is ordered within a currency, never across them.**
 *   `3000` minor units of `IQD` is about two dollars and `2500` of `USD` is
 *   twenty-five, so comparing the bare numbers ranks every dinar invoice
 *   above every dollar one. {@link moneySortKey} orders by currency first
 *   and by amount inside it; the specification's rule that nothing converts
 *   silently names a sort alongside a total and a chart.
 */

import type {
  Conversion,
  Converted,
  CurrencyRow,
  Money,
  MoneyInput,
  Totals,
} from '@/api/types/isp';

/** Groups digits in threes, as `lib/format` does: no line breaks inside a figure. */
const GROUP = '\u202f';
/** No-break space between a figure and its currency code. */
const NBSP = ' ';
/** A real minus sign, not a hyphen. */
const MINUS = '−';

/** What is shown where an amount exists but is nothing at all. */
export const NOTHING = 'nothing';

function groupDigits(whole: string): string {
  return whole.replace(/\B(?=(\d{3})+(?!\d))/g, GROUP);
}

/**
 * The amount as the backend writes it: `25.00`, `1000`, `-1.07`. Derived from
 * `minor` and `digits` alone, by string arithmetic.
 */
export function plainAmount(minor: number, digits: number): string {
  const places = Number.isFinite(digits) ? Math.max(0, Math.trunc(digits)) : 0;
  const magnitude = Math.abs(Math.trunc(minor)).toString().padStart(places + 1, '0');
  const whole = magnitude.slice(0, magnitude.length - places);
  const fraction = places === 0 ? '' : magnitude.slice(magnitude.length - places);
  const body = fraction === '' ? whole : `${whole}.${fraction}`;
  return minor < 0 ? `-${body}` : body;
}

/** The amount with its digits grouped and a real minus sign: `1 250.00`. */
export function amountText(money: Money): string {
  const plain = plainAmount(money.minor, money.digits);
  const negative = plain.startsWith('-');
  const [whole = '', fraction] = (negative ? plain.slice(1) : plain).split('.');
  const body = fraction === undefined ? groupDigits(whole) : `${groupDigits(whole)}.${fraction}`;
  return negative ? MINUS + body : body;
}

/** An amount and its currency: `1 250.00 USD`. The code always travels with it. */
export function formatMoney(money: Money): string {
  return `${amountText(money)}${NBSP}${money.currency}`;
}

/** Is this amount exactly nothing? Not the same question as "is there a figure". */
export function isZero(money: Money): boolean {
  return money.minor === 0;
}

/**
 * One string per currency, in the order the backend sent them. An empty
 * `Totals` is an empty list, not a zero: the caller decides what to write,
 * because "no invoices in this window" and "a total of zero" are different
 * facts.
 */
export function formatTotals(totals: Totals): string[] {
  return totals.map(formatMoney);
}

/**
 * The per-currency figures on one line, for a cell that has no room for a
 * column each. Still several figures: they are separated, never summed.
 */
export function totalsLine(totals: Totals, empty = NOTHING): string {
  return totals.length === 0 ? empty : formatTotals(totals).join(' · ');
}

/** The currencies in a `Totals`, for deciding whether a figure is mixed. */
export function totalsCurrencies(totals: Totals): string[] {
  return totals.map((money) => money.currency);
}

/** An amount derived from another: the currency and its minor digits are kept. */
export function moneyLike(like: Money, minor: number): Money {
  return {
    currency: like.currency,
    minor,
    digits: like.digits,
    text: plainAmount(minor, like.digits),
  };
}

export interface Divided {
  amount: Money;
  /** False when the division lost minor units: the figure is rounded down. */
  exact: boolean;
}

/**
 * `money ÷ by`, in whole minor units, truncated towards zero — and whether
 * anything was lost. `BigInt`, so a large ledger cannot drift. `null` when
 * there is nothing to divide by, which is not a division by zero to be shown
 * as `0`.
 */
export function divide(money: Money, by: number): Divided | null {
  if (!Number.isFinite(by) || Math.trunc(by) === 0) return null;
  const divisor = BigInt(Math.trunc(by));
  const quotient = BigInt(money.minor) / divisor;
  return {
    amount: moneyLike(money, Number(quotient)),
    exact: quotient * divisor === BigInt(money.minor),
  };
}

// ------------------------------------------------------------ entering money

export interface Amount {
  /** Whole minor units: an integer, and what goes on the wire. */
  minor: number;
  /** The parameter to send. Never a JSON number with a point in it. */
  input: MoneyInput;
  /** The amount written back out, for a confirmation line. */
  text: string;
}

export type AmountResult = { ok: true; amount: Amount } | { ok: false; error: string };

/** Everything between two thousands that is a blank, ours among them. */
const BLANKS = /[ \u00a0\u2009\u202f]/g;
/** What decides the order of a line on screen and is no part of a figure. */
const DIRECTION = /[\u200e\u200f\u202a-\u202e\u2066-\u2069]/g;

/**
 * The same figure in the characters a computer counts with: the digits of an
 * Arabic or a Persian keyboard, their comma and their decimal point, and every
 * kind of blank. What is none of these stays, and is refused further on.
 */
export function plainFigure(typed: string): string {
  return typed
    .replace(DIRECTION, '')
    .replace(/[\u0660-\u0669]/g, (digit) => String(digit.charCodeAt(0) - 0x0660))
    .replace(/[\u06f0-\u06f9]/g, (digit) => String(digit.charCodeAt(0) - 0x06f0))
    .replace(/\u066b/g, '.')
    .replace(/[\u066c\u060c]/g, ',')
    .replace(/[\u2212\u2013]/g, '-')
    .replace(BLANKS, ' ')
    .trim();
}

/** Thousands, set apart the same way from the first to the last: `1,250,000`. */
const GROUPED = /^[1-9]\d{0,2}(?:([ ,.])\d{3})(?:\1\d{3})*$/;

/** A figure's whole part and its decimals, or why there is no telling. */
function partsOf(
  body: string,
  currency: string,
  places: number,
): { whole: string; fraction: string } | { error: string } {
  const points = body.split('.').length - 1;
  // Two points cannot both be a decimal point, and where there are no decimals
  // one cannot be it either: `50.000` dinars is fifty thousand.
  if ((points > 1 || (points === 1 && places === 0)) && GROUPED.test(body)) {
    return { whole: body.replaceAll('.', ''), fraction: '' };
  }
  if (points > 1) return { error: SEPARATORS };
  const [front = '', fraction = ''] = body.split('.');
  if (!/^\d*$/.test(fraction)) return { error: SEPARATORS };
  if (/^\d*$/.test(front)) return { whole: front, fraction };
  const digits = front.replace(/[ ,]/g, '');
  const decimals = /^(\d+),(\d+)$/.exec(front);
  if (points === 0 && decimals && decimals[2]?.length === 3 && places === 3) {
    // One dinar of Jordan and a quarter, or twelve hundred and fifty.
    return {
      error: `That can be read in two ways. Write ${digits}, or ${decimals[1]}.${decimals[2]}.`,
    };
  }
  if (GROUPED.test(front)) return { whole: digits, fraction };
  if (points === 0 && decimals && (decimals[2]?.length ?? 0) <= places) {
    return { error: `${currency} is written with a point: ${decimals[1]}.${decimals[2]}.` };
  }
  return { error: SEPARATORS };
}

const SEPARATORS =
  'A comma or a space stands only between thousands, like 50,000, and a point before the decimals.';

/**
 * What somebody typed, as whole minor units of `currency` — or why it is not
 * an amount.
 *
 * People write `50,000`, `50 000` and `٥٠٬٠٠٠`, and copy `50 000 IQD` from
 * these very pages. All of it is taken, on one condition: a separator counts
 * as one only where it can be nothing else. `1,5` is refused and not read as
 * fifteen, and `1,250` in a currency with three decimals is asked about. What
 * was understood stands beside the field (`AmountField.tsx`), so that a
 * nought too many is seen before it is in the books.
 *
 * What is left is the backend's rule (`money::Money::parse`): digits, at most
 * one decimal point, an optional leading minus, and never more decimals than
 * the currency has.
 */
export function parseAmount(raw: string, currency: string, digits: number): AmountResult {
  const places = Number.isFinite(digits) ? Math.max(0, Math.trunc(digits)) : 0;
  let text = plainFigure(raw);
  // As our own pages write it, with the currency behind it.
  const code = / ?([A-Z]{3})$/i.exec(text);
  if (code?.[1] && /\d/.test(text)) {
    if (code[1].toUpperCase() !== currency) {
      return {
        ok: false,
        error: `That says ${code[1].toUpperCase()}, and this is an amount in ${currency}.`,
      };
    }
    text = text.slice(0, code.index);
  }
  if (text === '') return { ok: false, error: 'Enter an amount.' };

  const negative = text.startsWith('-');
  const body = negative ? text.slice(1).trim() : text;
  if (!/^[\d., ]*$/.test(body)) {
    return { ok: false, error: 'Only a figure: no letters and no sign of a currency.' };
  }
  if (body === '' || body === '.') return { ok: false, error: 'Enter an amount.' };
  const parts = partsOf(body, currency, places);
  if ('error' in parts) return { ok: false, error: parts.error };
  const { whole, fraction } = parts;
  if (fraction.length > places) {
    return {
      ok: false,
      error:
        places === 0
          ? `${currency} is written in whole units, without decimals: 1500, not 1.5.`
          : `${currency} has ${places} decimal place${places === 1 ? '' : 's'}, and this has ${
              fraction.length
            }. Nothing is rounded here: write the amount that was meant.`,
    };
  }

  const padded = (whole === '' ? '0' : whole) + fraction.padEnd(places, '0');
  // Concatenated digits, so nothing is ever divided or multiplied by a scale.
  const magnitude = Number(padded);
  if (!Number.isSafeInteger(magnitude)) {
    return { ok: false, error: 'That amount is too large to record.' };
  }
  const minor = negative ? -magnitude : magnitude;
  return {
    ok: true,
    amount: { minor, input: { currency, minor }, text: plainAmount(minor, places) },
  };
}

/** The currencies with the ones in use first, as they were named, and the rest as they were. */
export function inUseFirst(
  currencies: readonly CurrencyRow[],
  used: readonly string[],
): CurrencyRow[] {
  const first = [...new Set(used)].flatMap(
    (code) => currencies.find((row) => row.code === code) ?? [],
  );
  return [...first, ...currencies.filter((row) => !first.includes(row))];
}

/** How many minor digits a currency has, from `isp.currencies`. */
export function digitsOf(currencies: readonly CurrencyRow[], code: string): number | undefined {
  return currencies.find((row) => row.code === code)?.digits;
}

/**
 * What to tell somebody about the currency they are typing in, in its own
 * terms rather than in hundredths: how many decimals it takes, and what a
 * figure of it looks like.
 */
export function currencyHint(row: CurrencyRow | undefined): string {
  if (!row) return '';
  return row.digits === 0
    ? `${row.name}: whole units, no decimals.`
    : `${row.name}: up to ${row.digits} decimal place${row.digits === 1 ? '' : 's'}, like ${
        row.thousand_minor_units
      }.`;
}

/**
 * A rate as a person quotes it. `rate` is minor units of `to` for one major
 * unit of `from`, so it is only an amount once the decimals of `to` are
 * known. Until the table of currencies has answered, the figure is left out:
 * 108 written beside "USD" would state a rate of 1.08 a hundredfold.
 */
export function rateText(
  rate: Pick<Conversion, 'from' | 'to' | 'rate'>,
  currencies: readonly CurrencyRow[] = [],
): string {
  const digits = digitsOf(currencies, rate.to);
  return digits === undefined
    ? `1 ${rate.from} = …${NBSP}${rate.to}`
    : `1 ${rate.from} = ${amountText({
        currency: rate.to,
        minor: rate.rate,
        digits,
        text: plainAmount(rate.rate, digits),
      })}${NBSP}${rate.to}`;
}

export interface Rate {
  /** What goes on the wire: minor units of the second currency for one of the first. */
  rate: number;
  /** The rate written back out, for the line under the field. */
  text: string;
}

export type RateResult = { ok: true; rate: Rate } | { ok: false; error: string };

/**
 * A rate somebody typed, as an amount of the second currency for one of the
 * first — or why it is not a rate. `null` while the field is empty or the
 * table of currencies has not answered, when there is nothing to say yet.
 *
 * It is typed the way it was quoted, `1320` or `1.08`, and by the rules of
 * any other amount. The field used to take minor units, so that a rate of
 * 1.08 had to be typed as 108 under a label that said so in a programmer's
 * words.
 */
export function parseRate(
  from: string,
  to: string,
  typed: string,
  currencies: readonly CurrencyRow[],
): RateResult | null {
  const digits = digitsOf(currencies, to);
  if (typed.trim() === '' || digits === undefined) return null;
  const parsed = parseAmount(typed, to, digits);
  if (!parsed.ok) return parsed;
  const rate = parsed.amount.minor;
  if (rate <= 0) {
    return { ok: false, error: `A rate is more than nothing: how many ${to} one ${from} is worth.` };
  }
  return {
    ok: true,
    rate: {
      rate,
      text: rateText({ from: from as Conversion['from'], to: to as Conversion['to'], rate }, currencies),
    },
  };
}

/** Wide enough for any amount a JavaScript number can hold exactly. */
const SORT_WIDTH = 17;
const SORT_OFFSET = 10n ** 16n;

/**
 * What a money column sorts by: the currency, then the amount within it.
 *
 * A string, so that the table's own rule for a missing value still applies
 * (a link with no cost recorded goes last in both directions). The amount is
 * shifted to be positive and padded to one width, so that the order of the
 * strings is the order of the amounts, negatives included; amounts in
 * different currencies are never compared with each other at all, because
 * the code in front of them already differs.
 */
export function moneySortKey(money: Money | null | undefined): string | null {
  if (money == null) return null;
  const shifted = BigInt(Math.trunc(money.minor)) + SORT_OFFSET;
  return `${money.currency} ${shifted.toString().padStart(SORT_WIDTH, '0')}`;
}

/**
 * The sentence that goes beside a converted figure: that it is a conversion,
 * at which rates, and that the ledger is the per-currency figures beside it.
 * A reader must never be able to take this for the books.
 */
export function conversionCaption(
  converted: Converted,
  currencies: readonly CurrencyRow[] = [],
): string {
  const rates = converted.rates.map((rate) => rateText(rate, currencies)).join(', ');
  return rates === ''
    ? 'A conversion, not the ledger.'
    : `A conversion at rates you supplied (${rates}), not the ledger.`;
}
