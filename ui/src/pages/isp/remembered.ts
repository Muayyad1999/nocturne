/**
 * What does not have to be typed again for the next payment: the way the last
 * one came in, and the rate that was typed today.
 *
 * In this browser and not in the books: it is a habit of whoever sits here,
 * and the payment itself carries what was really used. A rate is offered only
 * on the day it was typed, a day of the business's calendar. Yesterday's is
 * somebody's guess by now, and a wrong rate in the field is worse than none:
 * it is not read, it is pressed.
 */

import { readStored, storageKey, writeStored } from '@/lib/storage';

const KEY = storageKey('isp.payment');

export interface TypedRate {
  /** One of the first currency is worth so much of the second. */
  from: string;
  to: string;
  /** As it was typed. */
  text: string;
  /** The day it was typed, `2026-12-24`. */
  day: string;
}

interface Remembered {
  method: string;
  rates: TypedRate[];
}

const text = (value: unknown): value is string => typeof value === 'string' && value.length < 200;

function isRemembered(value: unknown): value is Remembered {
  const { method, rates } = (value ?? {}) as Partial<Remembered>;
  return (
    text(method) &&
    Array.isArray(rates) &&
    rates.every((rate) => text(rate?.from) && text(rate.to) && text(rate.text) && text(rate.day))
  );
}

const read = (): Remembered => readStored(KEY, isRemembered) ?? { method: '', rates: [] };

/** The way the last payment came in, or nothing. */
export function lastMethod(): string {
  return read().method;
}

/** The rate typed between two currencies today, whichever way round it was quoted. */
export function rateOfToday(one: string, other: string, today: string): TypedRate | null {
  return (
    read().rates.find(
      (rate) =>
        rate.day === today &&
        ((rate.from === one && rate.to === other) || (rate.from === other && rate.to === one)),
    ) ?? null
  );
}

/** After a payment is in the books. Rates of other days are forgotten with it. */
export function remember(method: string, rate: TypedRate | null, today: string): void {
  const before = read();
  const same = (one: TypedRate) =>
    rate !== null && [one.from, one.to].sort().join() === [rate.from, rate.to].sort().join();
  writeStored(KEY, {
    method: method === '' ? before.method : method,
    rates: [...before.rates.filter((one) => one.day === today && !same(one)), ...(rate ? [rate] : [])],
  } satisfies Remembered);
}
