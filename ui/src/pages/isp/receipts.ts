/**
 * What one act of paying did, in words. No React in here.
 *
 * A receipt is one piece of paper with one number, whatever it settles:
 * three bills, a part of a fourth, and what is left stands on account
 * (`docs/dev/features/isp.md`, decision 28). Which bill gets how much is the
 * engine's to work out, before the payment is written and while it is
 * (`isp.payment.record` with `dry_run`), so there is no sum in this file that
 * the engine did not send.
 */

import type {
  ConversionInput,
  CurrencyRow,
  Money,
  Payment,
  Settlement,
  Settles,
  SplitRow,
} from '@/api/types/isp';
import type { StatusTone } from '@/design/tone';
import { plural } from '@/lib/format';
import { digitsOf, formatMoney, isZero, parseRate, type RateResult } from './money';
import type { TypedRate } from './remembered';

/** Which bills money is for: all that are unpaid, or these. */
export type Chosen = 'all' | readonly string[];

/** The ones of them that are still unpaid, in the order they are paid in. */
export function chosenBills(chosen: Chosen, bills: readonly SplitRow[]): SplitRow[] {
  return chosen === 'all' ? [...bills] : bills.filter((row) => chosen.includes(row.invoice_id));
}

/** The same choice with one bill put in or taken out. */
export function toggled(chosen: Chosen, bills: readonly SplitRow[], id: string): Chosen {
  const now = chosenBills(chosen, bills).map((row) => row.invoice_id);
  const next = now.includes(id) ? now.filter((one) => one !== id) : [...now, id];
  return next.length === bills.length ? 'all' : next;
}

/** As the engine is told it. Nothing at all is money on account. */
export function settlesOf(chosen: Chosen, bills: readonly SplitRow[]): Settles | undefined {
  const these = chosenBills(chosen, bills);
  if (these.length === 0) return undefined;
  return chosen === 'all' ? 'oldest_first' : these.map((row) => ({ invoice_id: row.invoice_id }));
}

/** `3 bills in full and 10 000 IQD of 2026-0007`, or nothing when it pays none. */
export function paysText(split: readonly SplitRow[]): string {
  const paid = split.filter((row) => !isZero(row.settles));
  const whole = paid.filter((row) => isZero(row.leaves));
  const parts = paid
    .filter((row) => !isZero(row.leaves))
    .map((row) => `${formatMoney(row.settles)} of ${row.number ?? 'a bill'}`);
  if (whole.length === 1) parts.unshift(`${whole[0]?.number ?? 'a bill'} in full`);
  if (whole.length > 1) parts.unshift(`${plural(whole.length, 'bill')} in full`);
  return parts.length < 2
    ? (parts[0] ?? '')
    : `${parts.slice(0, -1).join(', ')} and ${parts.at(-1)}`;
}

/** What a receipt is called: its number, or its day when it is from before they had one. */
export function receiptName(payment: Pick<Payment, 'number'>, day: string): string {
  return payment.number ?? `the payment of ${day}`;
}

/** What still stands of it, against which bills. */
export function standing(payment: Pick<Payment, 'settles' | 'state'>): Settlement[] {
  return payment.state === 'void' ? [] : payment.settles.filter((one) => one.state === 'standing');
}

export interface ReceiptActions {
  /** Some of it is on account, and can be set against a bill. */
  settle: boolean;
  /** Some of it stands against a bill, and can be taken off again. */
  takeBack: boolean;
  void: boolean;
}

export function receiptActions(payment: Payment): ReceiptActions {
  const there = payment.state === 'recorded';
  return {
    settle: there && !isZero(payment.on_account),
    takeBack: standing(payment).length > 0,
    void: there,
  };
}

/** What a receipt is now. A deposit that was kept says so: nobody handed it over that day. */
export function receiptState(payment: Payment): { label: string; tone: StatusTone } {
  if (payment.state === 'void') return { label: 'Void', tone: 'maint' };
  if (payment.deposit_id !== null) return { label: 'Kept deposit', tone: 'info' };
  return { label: 'Recorded', tone: 'ok' };
}

/** A rate between the currency of the bills and that of the money, as it is being typed. */
export interface RateDraft {
  /** One of the first is worth so much of the second. */
  from: string;
  to: string;
  text: string;
  result: RateResult | null;
  /** It is the one typed earlier today and nobody has touched it. */
  fromToday: boolean;
}

/**
 * Which way round a rate is asked for. The one somebody typed today decides;
 * without it, one of the currency that is counted in small coins: a dollar is
 * 1 480 dinars, and a dinar is no amount of dollars at all. Either can be
 * turned round by hand.
 */
export function rateDraft(
  bills: string,
  money: string,
  typed: { text: string | null; turned: boolean },
  today: TypedRate | null,
  currencies: readonly CurrencyRow[],
): RateDraft {
  const coins = (code: string) => digitsOf(currencies, code) ?? 0;
  const usual = today ? today.from : coins(money) > coins(bills) ? money : bills;
  const from = typed.turned ? (usual === bills ? money : bills) : usual;
  const to = from === bills ? money : bills;
  const fromToday = typed.text === null && !typed.turned && today !== null;
  const text = typed.text ?? (fromToday ? today.text : '');
  return { from, to, text, fromToday, result: parseRate(from, to, text, currencies) };
}

/** As the engine is told it, once it is a rate. */
export function conversionOf(rate: RateDraft | null): ConversionInput | undefined {
  return rate?.result?.ok
    ? ({ from: rate.from, to: rate.to, rate: rate.result.rate.rate } as ConversionInput)
    : undefined;
}

/** What is on account in one currency, or nothing. */
export function amountIn(totals: readonly Money[], currency: string): Money | null {
  return totals.find((money) => money.currency === currency && money.minor > 0) ?? null;
}
