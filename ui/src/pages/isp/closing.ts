/**
 * A plan's last day: how the days a plan runs are written, what ending one
 * leaves to settle, and which days its final bill is for. No React in here.
 *
 * A plan that ends in the middle of a month leaves money on one side or the
 * other: days that are on no bill, or days somebody was charged for that will
 * never come. Which of the two, and how much, is the engine's answer
 * (`Closing`); what is worked out here is only a sentence before the plan has
 * ended, from the dates the engine gave — never an amount.
 */

import type { Closing, Day, PlanStanding, Standing, SubscriptionRow } from '@/api/types/isp';
import type { StatusTone } from '@/design/tone';
import { isolated } from './bidi';
import { stretchText } from './billing-rows';
import { dayAfter, dayBefore } from './calendar';

export interface RunningWords {
  label: string;
  tone: StatusTone;
  /** What belongs under it: where it came from, or why it ended. */
  note: string | null;
}

/**
 * From when to when a plan runs, as its row says it.
 *
 * Its last day is said as a last day (`until`, `ended`), because the day
 * itself is charged; and a plan that was taken back before it began is not
 * "ended" on any day.
 */
export function runningWords(
  row: Pick<SubscriptionRow, 'first_day' | 'last_day' | 'state' | 'end_reason'>,
  today: Day | null,
): RunningWords {
  const join = (...parts: string[]) => parts.filter((part) => part !== '').join(' · ') || null;
  if (row.last_day === null && row.state === 'ended') {
    return {
      label: 'never ran',
      tone: 'idle',
      note: join(`it was to begin ${row.first_day}`, row.end_reason),
    };
  }
  if (row.last_day !== null && row.state === 'ended') {
    return {
      label: `ended ${row.last_day}`,
      tone: 'idle',
      note: join(`since ${row.first_day}`, row.end_reason),
    };
  }
  if (today !== null && row.first_day > today) {
    return {
      label: `from ${row.first_day}`,
      tone: 'info',
      note: join('not begun yet', row.last_day === null ? '' : `until ${row.last_day}`),
    };
  }
  return row.last_day === null
    ? { label: `since ${row.first_day}`, tone: 'ok', note: null }
    : {
        label: `until ${row.last_day}`,
        tone: 'warn',
        note: join(`since ${row.first_day}`, row.end_reason),
      };
}

/**
 * What a plan is called on a day: the name of the terms that count on it.
 *
 * A plan goes by its latest terms, and those may be agreed for a day still to
 * come. Whoever leaves before that day leaves the plan they had, and not the
 * one they never got.
 */
export function nameOn(
  plan: Pick<PlanStanding, 'subscription_id' | 'tariff_name'>,
  rows: readonly Pick<
    SubscriptionRow,
    'id' | 'tariff_name' | 'first_day' | 'last_day' | 'state' | 'amends'
  >[],
  day: Day,
): string {
  const seen = new Set<string>();
  let id: string | null = plan.subscription_id;
  while (id !== null && !seen.has(id)) {
    seen.add(id);
    const row = rows.find((known) => known.id === id);
    if (!row) break;
    const neverRan = row.state === 'ended' && row.last_day === null;
    if (!neverRan && row.first_day <= day) return row.tariff_name;
    id = row.amends;
  }
  return plan.tariff_name;
}

/**
 * Can the end of these terms be taken back although they are not the ones the
 * plan is on, and up to which day would they count?
 *
 * An account that was closed from before an amendment leaves days between the
 * old terms and the new: the old ones end on the day that was named, and the
 * new ones never ran. When that was a mistake, both are still to be brought
 * back: the new ones from the day they were to begin (`until` is then null),
 * and the old ones up to it. Anything else that has ended stays ended, and is
 * `null` here.
 */
export function comesBack(
  row: GapRow,
  rows: readonly GapRow[],
): { until: Day | null } | null {
  if (row.state !== 'ended') return null;
  if (row.last_day === null) {
    const before = rows.find((known) => known.id === row.amends);
    return before && before.last_day !== null && dayAfter(before.last_day) < row.first_day
      ? { until: null }
      : null;
  }
  const open = dayAfter(row.last_day);
  const next = rows.find(
    (known) =>
      known.amends === row.id &&
      (known.state !== 'ended' || known.last_day !== null) &&
      open < known.first_day,
  );
  return next ? { until: dayBefore(next.first_day) } : null;
}

type GapRow = Pick<SubscriptionRow, 'id' | 'first_day' | 'last_day' | 'state' | 'amends'>;

/** How far a plan is billed, for the line under it. */
export function billedText(plan: Pick<PlanStanding, 'billed_to'> | undefined): string | null {
  if (!plan) return null;
  return plan.billed_to === null ? 'on no bill yet' : `billed to ${plan.billed_to}`;
}

/** What ending a plan on this day leaves to settle, said before it is ended. */
export function endingNote(
  plan: Pick<PlanStanding, 'first_day' | 'billed_to' | 'next'>,
  lastDay: Day,
): string {
  const parts: string[] = [];
  // A plan that is billed up to a last day it has already has nothing next.
  // Given a later one, the days between the two are what is open.
  const open =
    plan.next?.first_day ?? (plan.billed_to === null ? null : dayAfter(plan.billed_to));
  if (open !== null && open <= lastDay) {
    parts.push(
      `${stretchText({ first_day: open, last_day: lastDay })} is on no bill yet: the final bill is offered next.`,
    );
  }
  if (plan.billed_to !== null && plan.billed_to > lastDay) {
    parts.push(
      `It is billed to ${plan.billed_to} already: what was charged for the days after ${lastDay} can be credited next.`,
    );
  }
  if (parts.length > 0) return parts.join(' ');
  return plan.billed_to === null
    ? `${notBilledHere({ first_day: plan.first_day, last_day: lastDay })} A bill for them can be made next, if they were not.`
    : 'It is billed to that day, so nothing is left to settle.';
}

/**
 * All of a plan that was entered after it was over.
 *
 * Whoever comes over from a paper book is entered with a first day of long
 * ago, and is not proposed bills for the years somebody was paid in. For a
 * plan that ended before the month it was entered in, that leaves nothing to
 * propose — which is not the same as having been billed, and only a person
 * knows which it was.
 */
export function neverBilled(closing: Closing): { first_day: Day; last_day: Day } | null {
  const { first_day, last_day, billed_to, unbilled, beyond } = closing;
  return first_day !== null &&
    last_day !== null &&
    billed_to === null &&
    unbilled === null &&
    beyond.length === 0
    ? { first_day, last_day }
    : null;
}

/** What is said of those days: that no bill has them, and why none is proposed. */
export function notBilledHere(days: { first_day: Day; last_day: Day }): string {
  return `${stretchText(days)} is on no bill here. The plan was entered after that, so those days are taken to have been billed already.`;
}

/** The days of a final bill, and the plan it is for when it is for one alone. */
export interface FinalBill {
  firstDay: Day;
  lastDay: Day;
  plan?: string;
}

/**
 * What is still to be billed of the plans that ended, as one bill: from the
 * first day of any of them that is on none to the last.
 *
 * When another plan of theirs goes on, the bill is for the ended one alone.
 * A bill for the days would otherwise charge the other plan for part of a
 * month too, and leave the rest of that month for a second bill.
 */
export function finalBill(closings: readonly Closing[], othersGoOn: boolean): FinalBill | null {
  const open = closings.flatMap(({ subscription_id, unbilled }) =>
    unbilled ? [{ plan: subscription_id, ...unbilled }] : [],
  );
  const [first] = open;
  if (!first) return null;
  return {
    firstDay: open.reduce((day, row) => (row.first_day < day ? row.first_day : day), first.first_day),
    lastDay: open.reduce((day, row) => (row.last_day > day ? row.last_day : day), first.last_day),
    ...(othersGoOn && open.length === 1 ? { plan: first.plan } : {}),
  };
}

/** Does another plan of theirs go on once these have ended? */
export function othersGoOn(billing: Standing, ended: readonly string[]): boolean {
  return billing.plans.some(
    (plan) =>
      !ended.includes(plan.subscription_id) &&
      (plan.last_day === null || plan.last_day > billing.today),
  );
}

/** Is there anything left to do about plans that ended, or to decide? */
export function leftToSettle(closings: readonly Closing[]): boolean {
  return closings.some(
    (closing) =>
      closing.unbilled !== null || closing.beyond.length > 0 || neverBilled(closing) !== null,
  );
}

/**
 * The engine's sentences are made to stand inside a line, so they begin small
 * and end open. On their own they are sentences — with the Arabic names in
 * them kept from turning the figures around.
 */
export function sentence(text: string): string {
  if (text === '') return text;
  const whole = `${text.charAt(0).toUpperCase()}${text.slice(1)}`;
  return isolated(/[.!?…:]$/.test(whole) ? whole : `${whole}.`);
}

/** Several of them, one after the other. */
export function sentences(texts: readonly string[]): string {
  return texts.map(sentence).join(' ');
}
