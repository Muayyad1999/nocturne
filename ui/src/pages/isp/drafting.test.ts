import { describe, expect, it } from 'vitest';
import { RpcError } from '@/api/errors';
import type { PlanStanding, Standing } from '@/api/types/isp';
import {
  CHARGE,
  choiceFor,
  DAYS,
  daysProblem,
  draftChoices,
  draftParams,
  draftRefusal,
  EMPTY_DRAFT,
  firstChoice,
  LAST_MONTH,
  MONTH_SO_FAR,
  NEXT_MONTH,
  planChoice,
  takesPlans,
  THIS_MONTH,
  UNBILLED,
  type DraftForm,
} from './drafting';

const stretch = (first_day: string, last_day: string) => ({ first_day, last_day, days: 1 });

/** A monthly plan billed to the end of November, on 25 December. */
function plan(over: Partial<PlanStanding> = {}): PlanStanding {
  return {
    subscription_id: 's1',
    tariff_name: 'Home 50',
    period: 'monthly',
    first_day: '2026-03-01',
    last_day: null,
    billed_to: '2026-11-30',
    next: { ...stretch('2026-12-01', '2026-12-31'), whole: true },
    unbilled: stretch('2026-12-01', '2026-12-25'),
    ...over,
  };
}

/** A year sold on 25 December and on no bill yet. */
const year = (over: Partial<PlanStanding> = {}) =>
  plan({
    subscription_id: 'y1',
    tariff_name: 'Year 30',
    period: 'yearly',
    first_day: '2026-12-25',
    billed_to: null,
    next: { ...stretch('2026-12-25', '2027-12-24'), whole: true },
    unbilled: stretch('2026-12-25', '2026-12-25'),
    ...over,
  });

function billing(plans: PlanStanding[], over: Partial<Standing> = {}): Standing {
  const unbilled = plans.flatMap((row) => (row.unbilled ? [row.unbilled] : []));
  const firsts = unbilled.map((row) => row.first_day).sort();
  const lasts = unbilled.map((row) => row.last_day).sort();
  return {
    today: '2026-12-25',
    plans,
    unbilled:
      unbilled.length === 0 ? null : stretch(firsts[0] ?? '', lasts[lasts.length - 1] ?? ''),
    ...over,
  };
}

const values = (standing: Standing) => draftChoices(standing).map((choice) => choice.value);
const choice = (standing: Standing, value: string) =>
  draftChoices(standing).find((entry) => entry.value === value);

const form = (over: Partial<DraftForm> = {}): DraftForm => ({
  choice: LAST_MONTH,
  firstDay: '',
  lastDay: '',
  plan: '',
  description: '',
  amount: null,
  ...over,
});

describe('what a bill for one customer can be for', () => {
  it('names the months and says which days they are', () => {
    const standing = billing([plan()]);
    expect(choice(standing, LAST_MONTH)).toMatchObject({
      label: 'Last month, November 2026',
      description: '2026-11-01 → 2026-11-30',
      period: { month: '2026-11' },
    });
    expect(choice(standing, MONTH_SO_FAR)).toMatchObject({
      description: '2026-12-01 → 2026-12-25, today included',
      period: { first_day: '2026-12-01', last_day: '2026-12-25' },
    });
    expect(choice(standing, THIS_MONTH)).toMatchObject({
      label: 'The whole of this month, December 2026',
      period: { month: '2026-12' },
    });
  });

  it('counts the months over a new year', () => {
    const standing = billing([plan()], { today: '2027-01-01' });
    expect(choice(standing, LAST_MONTH)?.label).toBe('Last month, December 2026');
    expect(choice(standing, MONTH_SO_FAR)?.description).toBe('2027-01-01, today included');
    // On the last day of a month the month so far is the month.
    expect(values(billing([plan()], { today: '2026-12-31' }))).not.toContain(THIS_MONTH);
  });

  it('offers a plan sold by the year its own year, by name', () => {
    // The finding: nothing on any screen could bill a yearly plan at all.
    const standing = billing([plan(), year()]);
    expect(choice(standing, planChoice('y1'))).toEqual({
      value: 'plan:y1',
      label: 'Year 30, its year',
      description: '2026-12-25 → 2027-12-24',
      period: { subscription_id: 'y1' },
    });
    // A monthly plan has the months above and needs no line of its own.
    expect(values(standing)).not.toContain(planChoice('s1'));
  });

  it('says when a quarter is charged by its days, or has not begun', () => {
    const quarter = year({
      period: 'quarterly',
      last_day: '2027-01-31',
      next: { ...stretch('2027-01-10', '2027-01-31'), whole: false },
    });
    expect(choice(billing([quarter]), planChoice('y1'))).toMatchObject({
      label: 'Year 30, its quarter',
      description: '2027-01-10 → 2027-01-31, charged by the days, not begun yet',
    });
    // One that is billed to its last day has nothing left to offer.
    expect(values(billing([year({ next: null })]))).not.toContain(planChoice('y1'));
  });

  it('offers what several months left behind as one bill, and not under two names', () => {
    const behind = plan({ unbilled: stretch('2026-10-16', '2026-12-25') });
    expect(choice(billing([behind]), UNBILLED)).toMatchObject({
      description: '2026-10-16 → 2026-12-25',
      period: { first_day: '2026-10-16', last_day: '2026-12-25' },
    });
    // This month's days are the month so far; last month's are last month.
    expect(values(billing([plan()]))).not.toContain(UNBILLED);
    expect(
      values(billing([plan({ unbilled: stretch('2026-11-10', '2026-11-20') })])),
    ).not.toContain(UNBILLED);
  });

  it('offers the month after once this one is billed', () => {
    const ahead = plan({
      billed_to: '2026-12-31',
      next: { ...stretch('2027-01-01', '2027-01-31'), whole: true },
      unbilled: null,
    });
    expect(choice(billing([ahead]), NEXT_MONTH)).toMatchObject({
      label: 'Next month, January 2027',
      period: { month: '2027-01' },
    });
    expect(values(billing([plan()]))).not.toContain(NEXT_MONTH);
  });

  it('always has a way to name the days, charge one thing or start empty', () => {
    for (const standing of [billing([]), billing([plan()]), billing([year()])]) {
      expect(values(standing).slice(-3)).toEqual([DAYS, CHARGE, EMPTY_DRAFT]);
    }
  });

  it('does not call a draft empty that takes what waits for the next bill', () => {
    const last = (waiting: number) => draftChoices(billing([]), waiting).at(-1);
    expect(last(0)?.label).toBe('An empty draft');
    expect(last(2)).toMatchObject({
      value: EMPTY_DRAFT,
      label: 'What waits for their next bill',
      description: expect.stringContaining('2 single charges') as string,
    });
  });
});

describe('what is chosen when the dialog opens', () => {
  it('is last month while a day of it is on no bill', () => {
    expect(firstChoice(billing([plan({ unbilled: stretch('2026-11-30', '2026-12-25') })]))).toBe(
      LAST_MONTH,
    );
    // Even when older months are open too: they are offered, and the preview
    // says that this bill leaves them behind.
    expect(firstChoice(billing([plan({ unbilled: stretch('2026-08-01', '2026-12-25') })]))).toBe(
      LAST_MONTH,
    );
  });

  it('is a quarter or a year that has begun, before the month so far', () => {
    expect(firstChoice(billing([plan(), year()]))).toBe(planChoice('y1'));
    const next = year({ next: { ...stretch('2027-02-01', '2028-01-31'), whole: true } });
    expect(firstChoice(billing([plan(), next]))).toBe(MONTH_SO_FAR);
  });

  it('is one charge when nothing is left to bill, because the rest would be refused', () => {
    expect(firstChoice(billing([]))).toBe(CHARGE);
    expect(firstChoice(billing([plan({ unbilled: null })]))).toBe(CHARGE);
  });

  it('is a plan’s own year by its name when the dialog is opened for just those days', () => {
    const standing = billing([plan(), year()]);
    const days = { firstDay: '2026-12-25', lastDay: '2027-12-24' };
    expect(choiceFor({ ...days, plan: 'y1' }, standing)).toBe(planChoice('y1'));
    // Other days, no plan named, or a plan sold by the month: the two days.
    expect(choiceFor({ ...days, lastDay: '2027-06-30', plan: 'y1' }, standing)).toBe(DAYS);
    expect(choiceFor(days, standing)).toBe(DAYS);
    expect(
      choiceFor({ firstDay: '2026-12-01', lastDay: '2026-12-31', plan: 's1' }, standing),
    ).toBe(DAYS);
    expect(choiceFor({ ...days, plan: 'gone' }, standing)).toBe(DAYS);
  });

  it('is always one of the choices', () => {
    for (const plans of [[], [plan()], [year()], [plan({ unbilled: null })], [plan(), year()]]) {
      const standing = billing(plans);
      expect(values(standing)).toContain(firstChoice(standing));
    }
  });
});

describe('what is asked of the engine', () => {
  const choices = draftChoices(billing([plan(), year()]));

  it('names the month, so that no browser works out where it begins', () => {
    expect(draftParams('c1', form(), choices)).toEqual({ customer_id: 'c1', month: '2026-11' });
  });

  it('asks for one plan alone when one is chosen, and for its own period by the plan', () => {
    expect(draftParams('c1', form({ plan: 's1' }), choices)).toEqual({
      customer_id: 'c1',
      month: '2026-11',
      subscription_id: 's1',
    });
    // What was chosen for the months does not follow into the year of another plan.
    expect(draftParams('c1', form({ choice: 'plan:y1', plan: 's1' }), choices)).toEqual({
      customer_id: 'c1',
      subscription_id: 'y1',
    });
    expect(takesPlans(DAYS)).toBe(true);
    expect(takesPlans('plan:y1')).toBe(false);
    expect(takesPlans(CHARGE)).toBe(false);
  });

  it('asks nothing until two days are there and in order', () => {
    const days = (firstDay: string, lastDay: string) =>
      form({ choice: DAYS, firstDay, lastDay });
    expect(draftParams('c1', days('2026-12-01', ''), choices)).toBeNull();
    expect(draftParams('c1', days('2026-12-08', '2026-12-07'), choices)).toBeNull();
    expect(draftParams('c1', days('2026-02-30', '2026-12-07'), choices)).toBeNull();
    expect(draftParams('c1', days('2026-12-01', '2026-12-07'), choices)).toEqual({
      customer_id: 'c1',
      first_day: '2026-12-01',
      last_day: '2026-12-07',
    });
    expect(daysProblem(days('2026-12-08', '2026-12-07'))).toContain('before the first');
    expect(daysProblem(days('2026-02-30', ''))).toContain('not a date');
    // Half typed is not wrong, only not finished.
    expect(daysProblem(days('2026-12-01', ''))).toBeNull();
  });

  it('charges one thing for no period, once it has a name and an amount', () => {
    const amount = { currency: 'IQD', minor: 50_000 };
    expect(
      draftParams('c1', form({ choice: CHARGE, description: 'Router', amount }), choices),
    ).toEqual({ customer_id: 'c1', charge: { description: 'Router', amount } });
    expect(draftParams('c1', form({ choice: CHARGE, description: ' ', amount }), choices)).toBeNull();
    expect(draftParams('c1', form({ choice: CHARGE, description: 'Router' }), choices)).toBeNull();
    expect(draftParams('c1', form({ choice: EMPTY_DRAFT }), choices)).toEqual({
      customer_id: 'c1',
      allow_empty: true,
    });
  });

  it('asks nothing for a choice that is not there any more', () => {
    expect(draftParams('c1', form({ choice: 'plan:gone' }), choices)).toBeNull();
  });
});

describe('a draft that was refused', () => {
  it('hands on the bill in the way, so that it can be opened beside the sentence', () => {
    const details = { reason: 'billed', invoice_id: 'i1', number: '2026-0034' };
    expect(draftRefusal(new RpcError('conflict', 'already has 2026-0034', details))).toEqual(details);
  });

  it('hands on the days that are on no bill, by plan', () => {
    const unbilled = [
      {
        subscription_id: 's1',
        tariff_name: 'Home 50',
        first_day: '2026-12-01',
        last_day: '2026-12-25',
      },
    ];
    const details = { reason: 'nothing', skipped: [], unbilled };
    expect(draftRefusal(new RpcError('conflict', 'nothing to bill', details))?.unbilled).toEqual(
      unbilled,
    );
  });

  it('has nothing to hand on for a refusal of another kind', () => {
    expect(draftRefusal(new RpcError('internal', 'the database is locked'))).toBeNull();
    expect(draftRefusal(new RpcError('not_found', 'that customer', { id: 'c9' }))).toBeNull();
  });
});
