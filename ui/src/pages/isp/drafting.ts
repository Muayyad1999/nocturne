/**
 * Billing one customer: what there is to choose from, which of it is offered
 * first, and what is sent for it. No React in here.
 *
 * What a customer has to be billed for is worked out by the engine
 * (`isp.customer.get: billing`): which days of which plan are on no bill, and
 * which quarter or year of its own a plan is due for. This module only turns
 * that into choices with names a person uses — last month, this month so far,
 * the plan's own year — and never works a day out of a price.
 *
 * Two things it is careful about:
 *
 * * **A plan sold by the quarter or the year is offered by name.** A month's
 *   bill cannot charge it, and nobody can be expected to know which day its
 *   year began; before this, no screen could bill one at all.
 * * **Something is chosen from the start, and it is what is most likely
 *   wanted** ({@link firstChoice}): last month while it is on no bill, then a
 *   quarter or a year that has begun, then this month so far. With nothing
 *   left to bill it is a single charge, because that is the only thing that
 *   would not be refused.
 */

import type {
  DraftParams,
  DraftRefusal,
  MoneyInput,
  NoPeriod,
  PeriodParams,
  PlanStanding,
  Standing,
} from '@/api/types/isp';
import { plural } from '@/lib/format';
import { stretchText } from './billing-rows';
import { dayStart, monthDays, monthLabel, nextMonth, previousMonth } from './calendar';
import { PERIOD_NOUNS } from './records';

export interface DraftChoice {
  value: string;
  label: string;
  /** Which days that is, or what it is for. */
  description: string;
  /**
   * What is asked for. Null for a choice that has to be filled in first: two
   * days, or what a single charge is for.
   */
  period: PeriodParams | (NoPeriod & { subscription_id: string }) | null;
}

export const LAST_MONTH = 'last-month';
export const MONTH_SO_FAR = 'month-so-far';
export const THIS_MONTH = 'this-month';
export const NEXT_MONTH = 'next-month';
export const UNBILLED = 'unbilled';
export const DAYS = 'days';
export const CHARGE = 'charge';
export const EMPTY_DRAFT = 'empty';

/** The choice that bills one plan for the next period of its own. */
export function planChoice(subscriptionId: string): string {
  return `plan:${subscriptionId}`;
}

/** Is this choice for days all of the customer's plans can be asked about? */
export function takesPlans(choice: string): boolean {
  return choice !== CHARGE && choice !== EMPTY_DRAFT && !choice.startsWith('plan:');
}

const monthOfDay = (day: string): string => day.slice(0, 7);

/** The next quarter or year of a plan that is sold that way. */
function ownPeriod(plan: PlanStanding, today: string): DraftChoice | null {
  if (!plan.next || plan.period === 'monthly') return null;
  const notes = [
    ...(plan.next.whole ? [] : ['charged by the days']),
    ...(plan.next.first_day > today ? ['not begun yet'] : []),
  ];
  return {
    value: planChoice(plan.subscription_id),
    label: `${plan.tariff_name}, its ${PERIOD_NOUNS[plan.period]}`,
    description: [stretchText(plan.next), ...notes].join(', '),
    period: { subscription_id: plan.subscription_id },
  };
}

/**
 * What an invoice for this customer can be for, in the order it is offered.
 *
 * Nothing here is refused in advance: whether a period is on a bill already
 * is the engine's to say, with the bill's number, when it is asked.
 *
 * `waiting` is how many single charges wait for their next bill. A draft that
 * names nothing takes them, so it is not called empty while there are any.
 */
export function draftChoices(billing: Standing, waiting = 0): DraftChoice[] {
  const { today, plans, unbilled } = billing;
  const month = monthOfDay(today);
  const last = previousMonth(month);
  const lastDays = last === null ? null : monthDays(last);
  const days = monthDays(month);
  const after = nextMonth(month);
  const afterDays = after === null ? null : monthDays(after);
  const monthly = plans.filter((plan) => plan.period === 'monthly');
  const choices: DraftChoice[] = [];

  if (last !== null && lastDays) {
    choices.push({
      value: LAST_MONTH,
      label: `Last month, ${monthLabel(last)}`,
      description: stretchText(lastDays),
      period: { month: last },
    });
  }
  if (days) {
    choices.push({
      value: MONTH_SO_FAR,
      label: 'This month so far',
      description: `${stretchText({ first_day: days.first_day, last_day: today })}, today included`,
      period: { first_day: days.first_day, last_day: today },
    });
    if (days.last_day !== today) {
      choices.push({
        value: THIS_MONTH,
        label: `The whole of this month, ${monthLabel(month)}`,
        description: `${stretchText(days)}, for somebody who pays ahead`,
        period: { month },
      });
    }
    // Worth its place only once this month is on a bill: whoever pays ahead
    // has December and asks for January.
    if (
      after !== null &&
      afterDays &&
      monthly.some((plan) => plan.next !== null && plan.next.first_day > days.last_day)
    ) {
      choices.push({
        value: NEXT_MONTH,
        label: `Next month, ${monthLabel(after)}`,
        description: `${stretchText(afterDays)}, not begun yet`,
        period: { month: after },
      });
    }
    // More than one month's worth, on one bill. Left out when it is the days
    // of a choice above under another name.
    if (
      unbilled &&
      unbilled.first_day < days.first_day &&
      !(
        lastDays &&
        unbilled.first_day >= lastDays.first_day &&
        unbilled.last_day <= lastDays.last_day
      )
    ) {
      choices.push({
        value: UNBILLED,
        label: 'Everything that is on no bill yet',
        description: stretchText(unbilled),
        period: { first_day: unbilled.first_day, last_day: unbilled.last_day },
      });
    }
  }
  for (const plan of plans) {
    const own = ownPeriod(plan, today);
    if (own) choices.push(own);
  }
  choices.push(
    {
      value: DAYS,
      label: 'From one day to another',
      description: 'Both days are charged whole.',
      period: null,
    },
    {
      value: CHARGE,
      label: 'One charge, for no period',
      description: 'An installation, a router, a visit.',
      period: null,
    },
    waiting > 0
      ? {
          value: EMPTY_DRAFT,
          label: 'What waits for their next bill',
          description: `${plural(waiting, 'single charge')} and no plan. More lines are added by hand, on the invoice.`,
          period: null,
        }
      : {
          value: EMPTY_DRAFT,
          label: 'An empty draft',
          description: 'Its lines are added by hand, on the invoice.',
          period: null,
        },
  );
  return choices;
}

/** What is chosen when the dialog opens: see the head of this file. */
export function firstChoice(billing: Standing): string {
  const last = previousMonth(monthOfDay(billing.today));
  const lastDays = last === null ? null : monthDays(last);
  const monthly = billing.plans.filter((plan) => plan.period === 'monthly' && plan.unbilled);
  if (
    lastDays &&
    monthly.some(
      ({ unbilled }) =>
        unbilled !== null &&
        unbilled.first_day <= lastDays.last_day &&
        unbilled.last_day >= lastDays.first_day,
    )
  ) {
    return LAST_MONTH;
  }
  const own = billing.plans.find(
    (plan) =>
      plan.period !== 'monthly' && plan.next !== null && plan.next.first_day <= billing.today,
  );
  if (own) return planChoice(own.subscription_id);
  return monthly.length > 0 ? MONTH_SO_FAR : CHARGE;
}

/** The days a bill is wanted for, when whoever opens the dialog knows them. */
export interface DraftStart {
  firstDay: string;
  lastDay: string;
  /** Bill this plan alone, by the terms it is on. */
  plan?: string;
}

/**
 * What is chosen when the dialog is opened for certain days: a plan's own
 * quarter or year by its name, when that is what they are, and otherwise the
 * two days.
 */
export function choiceFor(start: DraftStart, billing: Standing): string {
  const own = billing.plans.find(
    ({ subscription_id, period, next }) =>
      subscription_id === start.plan &&
      period !== 'monthly' &&
      next?.first_day === start.firstDay &&
      next.last_day === start.lastDay,
  );
  return own ? planChoice(own.subscription_id) : DAYS;
}

/** What the dialog holds. */
export interface DraftForm {
  choice: string;
  /** For {@link DAYS}, as typed. */
  firstDay: string;
  lastDay: string;
  /** Bill this plan alone, by the terms it is on; empty for all of them. */
  plan: string;
  /** For {@link CHARGE}: what it is for, and the amount once it can be read. */
  description: string;
  amount: MoneyInput | null;
}

/**
 * What a refused draft said besides its sentence, so that the way on can be
 * offered beside it: the bill that is in the way, or the plans and periods
 * that are on none. Null for a refusal of another kind.
 */
export function draftRefusal(error: { details?: unknown }): DraftRefusal | null {
  const details = error.details;
  return typeof details === 'object' && details !== null && 'reason' in details
    ? (details as DraftRefusal)
    : null;
}

/** Is this a day that exists? A date's calendar does not decide that. */
const isDay = (text: string): boolean => dayStart(text, 0) !== null;

/** What is wrong with the two days, in a sentence, or null. */
export function daysProblem(form: Pick<DraftForm, 'firstDay' | 'lastDay'>): string | null {
  const [first, last] = [form.firstDay.trim(), form.lastDay.trim()];
  if (first !== '' && !isDay(first)) return 'The first day is not a date.';
  if (last !== '' && !isDay(last)) return 'The last day is not a date.';
  if (first !== '' && last !== '' && last < first) return 'The last day is before the first.';
  return null;
}

/** The request for what is chosen, or null while something of it is missing. */
export function draftParams(
  customerId: string,
  form: DraftForm,
  choices: readonly DraftChoice[],
): DraftParams | null {
  const base = { customer_id: customerId };
  const only = takesPlans(form.choice) && form.plan !== '' ? { subscription_id: form.plan } : {};
  switch (form.choice) {
    case DAYS: {
      const [first_day, last_day] = [form.firstDay.trim(), form.lastDay.trim()];
      if (first_day === '' || last_day === '' || daysProblem(form) !== null) return null;
      return { ...base, first_day, last_day, ...only };
    }
    case CHARGE:
      return form.description.trim() === '' || form.amount === null
        ? null
        : { ...base, charge: { description: form.description.trim(), amount: form.amount } };
    case EMPTY_DRAFT:
      return { ...base, allow_empty: true };
    default: {
      const chosen = choices.find((choice) => choice.value === form.choice);
      return chosen?.period ? { ...base, ...only, ...chosen.period } : null;
    }
  }
}
