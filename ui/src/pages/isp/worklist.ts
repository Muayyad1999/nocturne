/**
 * The arrears as a list to work through: who to ring, in which order, and
 * what they said last time. No React in here.
 *
 * The order is the engine's (`isp.arrears`): a promise whose day has come,
 * then the longest overdue, then what is not due yet, and last a promise for
 * a day to come, which is nobody to ring today. What is chosen here only
 * leaves rows out.
 */

import type { CustomerArrears, Money, Totals } from '@/api/types/isp';
import type { StatusTone } from '@/design/tone';
import { plural } from '@/lib/format';
import { weekday } from './calendar';
import { csvText } from './csv';
import { STATE_WORDS } from './records';

export type WorkChoice = 'all' | 'overdue' | 'promised';

export interface WorkFilter {
  choice: WorkChoice;
  /** Empty for all of them; {@link NO_TOWER} for the ones without one. */
  tower: string;
  /** Empty for all of them. */
  currency: string;
  /** Part of a name, a number, a phone or an address. */
  search: string;
}

export const EVERYBODY: WorkFilter = { choice: 'all', tower: '', currency: '', search: '' };
export const NO_TOWER = '\u0000';

export function worked(rows: readonly CustomerArrears[], filter: WorkFilter): CustomerArrears[] {
  const wanted = filter.search.trim().toLowerCase();
  // A phone is typed with spaces and without, so its digits are compared too.
  const digits = /^[+\d\s()-]+$/.test(wanted) ? wanted.replaceAll(/\D/g, '') : '';
  return rows.filter((row) => {
    if (filter.choice === 'overdue' && row.oldest_days === null) return false;
    if (filter.choice === 'promised' && row.promise === null) return false;
    if (filter.tower !== '' && (row.tower ?? NO_TOWER) !== filter.tower) return false;
    if (filter.currency !== '' && row.outstanding.currency !== filter.currency) return false;
    if (wanted === '') return true;
    return (
      [row.customer_name, row.code, row.phone, row.address].some((text) =>
        text.toLowerCase().includes(wanted),
      ) ||
      (digits !== '' && row.phone.replaceAll(/\D/g, '').includes(digits))
    );
  });
}

/** The towers among them, and whether somebody has none. */
export function towersOf(rows: readonly CustomerArrears[]): { value: string; label: string }[] {
  const named = [...new Set(rows.flatMap((row) => (row.tower === null ? [] : [row.tower])))].sort(
    (a, b) => a.localeCompare(b),
  );
  return [
    ...named.map((tower) => ({ value: tower, label: tower })),
    ...(rows.some((row) => row.tower === null) ? [{ value: NO_TOWER, label: 'No tower' }] : []),
  ];
}

/** What they said, as it stands today: `for Thursday, 2026-12-24`. */
export function promiseWords(
  promise: NonNullable<CustomerArrears['promise']>,
): { label: string; tone: StatusTone } {
  const { day, in_days } = promise;
  if (in_days === 0) return { label: `for today, ${day}`, tone: 'warn' };
  if (in_days < 0) return { label: `for ${day}, ${plural(-in_days, 'day')} ago`, tone: 'crit' };
  if (in_days === 1) return { label: `for tomorrow, ${day}`, tone: 'info' };
  return { label: `for ${weekday(day)}, ${day}`, tone: 'info' };
}

/** Money of theirs we hold in a currency, to be set against bills of any. */
export const holdsOnAccount = (row: Pick<CustomerArrears, 'on_account'>): boolean =>
  row.on_account.some((money) => money.minor > 0);

/**
 * Several currencies in one cell of a file: `3000 IQD; 2.50 USD`. Never one
 * figure, as on the screen.
 */
const figures = (totals: Totals): string => totals.map(figure).join('; ');
const figure = (money: Money): string => `${money.text} ${money.currency}`;

/**
 * A telephone number in a cell of a file. A spreadsheet takes `07701234567` for
 * a figure and drops the nought, and works `+964-770-123` out. Set apart by
 * blanks it is words to all of them, and is dialled and searched for as before.
 * What has letters in it is a remark and stays as it is.
 */
export function phoneCell(phone: string): string {
  const typed = phone.trim();
  if (!/^\+?[\d\s()./-]*\d[\d\s()./-]*$/.test(typed)) return phone;
  const plus = typed.startsWith('+') ? '+' : '';
  const digits = typed.replace('+', '');
  return (
    plus +
    (/^\d+$/.test(digits)
      ? // From the end, 4 and then threes: 0770 123 4567, +964 770 123 4567.
        digits.replaceAll(/(\d\d)(?=(?:\d{3})*\d{4}$)/g, '$1 ')
      : digits.replaceAll(/[\s()./-]+/g, ' ').trim())
  );
}

/** The list on screen as a file, in its order and with its columns. */
export function workCsv(rows: readonly CustomerArrears[]): string {
  return csvText(
    [
      'Customer',
      'Account number',
      'Account',
      'Phone',
      'Address',
      'Tower',
      'Currency',
      'Owed',
      'Overdue',
      'Days overdue',
      'Unpaid invoices',
      'Promised for',
      'What they said',
      'On account',
      'Deposits',
    ],
    rows.map((row) => [
      row.customer_name,
      row.code,
      STATE_WORDS[row.state].label,
      phoneCell(row.phone),
      row.address,
      row.tower,
      row.outstanding.currency,
      row.outstanding.text,
      row.overdue.text,
      row.oldest_days,
      row.invoices,
      row.promise?.day ?? null,
      row.promise?.note ?? null,
      figures(row.on_account),
      figures(row.deposits),
    ]),
  );
}

/** A number a phone can dial from what somebody wrote down, or null. */
export function dialled(phone: string): string | null {
  const digits = phone.replaceAll(/[^\d+]/g, '');
  return digits.replaceAll('+', '').length >= 5 ? `tel:${digits}` : null;
}
