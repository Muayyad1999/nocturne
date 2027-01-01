import { describe, expect, it } from 'vitest';
import type { Closing, PlanStanding, Standing } from '@/api/types/isp';
import {
  billedText,
  comesBack,
  endingNote,
  finalBill,
  leftToSettle,
  nameOn,
  neverBilled,
  othersGoOn,
  runningWords,
  sentence,
  sentences,
} from './closing';

const stretch = (first_day: string, last_day: string) => ({ first_day, last_day, days: 1 });

const row = {
  first_day: '2026-03-01',
  last_day: null,
  state: 'active',
  end_reason: '',
} as const;

const closing = (over: Partial<Closing> = {}): Closing => ({
  subscription_id: 's1',
  tariff_name: 'Home 50',
  first_day: '2026-03-01',
  last_day: '2026-12-25',
  billed_to: '2026-12-25',
  unbilled: null,
  beyond: [],
  ...over,
});

const standing = (over: Partial<PlanStanding> = {}): PlanStanding => ({
  subscription_id: 's1',
  tariff_name: 'Home 50',
  period: 'monthly',
  first_day: '2026-03-01',
  last_day: null,
  billed_to: '2026-11-30',
  next: { ...stretch('2026-12-01', '2026-12-31'), whole: true },
  unbilled: stretch('2026-12-01', '2026-12-25'),
  ...over,
});

const billing = (plans: PlanStanding[]): Standing => ({
  today: '2026-12-25',
  plans,
  unbilled: null,
});

describe('terms whose end can be taken back beside the ones the plan is on', () => {
  const terms = (
    id: string,
    amends: string | null,
    first_day: string,
    last_day: string | null,
    state: 'active' | 'ended',
  ) => ({ id, amends, first_day, last_day, state });
  const old = terms('old', null, '2026-12-01', '2026-12-12', 'ended');
  const dropped = terms('new', 'old', '2026-12-20', null, 'ended');

  it('are the ones an account was closed before, from the day they were to begin', () => {
    expect(comesBack(dropped, [dropped, old])).toEqual({ until: null });
    // Nothing follows the old ones yet: the plan is on those.
    expect(comesBack(old, [dropped, old])).toBeNull();
  });

  it('are the old ones up to the new, once the new ones go on', () => {
    const back = { ...dropped, state: 'active' as const };
    expect(comesBack(old, [back, old])).toEqual({ until: '2026-12-19' });
    expect(comesBack(back, [back, old])).toBeNull();
    // With no day between them there is nothing to give back.
    expect(comesBack({ ...old, last_day: '2026-12-19' }, [back, old])).toBeNull();
  });

  it('are not a change that was taken back while the plan went on', () => {
    const goesOn = { ...old, last_day: null, state: 'active' as const };
    expect(comesBack(dropped, [dropped, goesOn])).toBeNull();
    expect(comesBack(dropped, [dropped, { ...old, last_day: '2026-12-19' }])).toBeNull();
  });
});

describe('what a plan is called on the day somebody leaves', () => {
  const terms = (id: string, tariff_name: string, first_day: string, amends: string | null) => ({
    id,
    tariff_name,
    first_day,
    last_day: null as string | null,
    state: 'active' as 'active' | 'ended',
    amends,
  });
  const plan = { subscription_id: 'c', tariff_name: 'Home 50' };
  const rows = [
    terms('c', 'Home 50', '2027-02-01', 'b'),
    // Agreed for the 15th and taken back before it came.
    { ...terms('b', 'Home 30', '2027-01-15', 'a'), state: 'ended' as const },
    { ...terms('a', 'Home 10', '2026-05-01', null), last_day: '2027-01-31' },
  ];

  it('is the terms they had, and not the ones agreed for a day after it', () => {
    expect(nameOn(plan, rows, '2027-01-20')).toBe('Home 10');
    expect(nameOn(plan, rows, '2027-01-31')).toBe('Home 10');
    expect(nameOn(plan, rows, '2027-02-01')).toBe('Home 50');
  });

  it('is the latest terms when none of them had begun, or nothing more is known', () => {
    expect(nameOn(plan, rows, '2026-04-30')).toBe('Home 50');
    expect(nameOn(plan, [], '2027-01-20')).toBe('Home 50');
    const round = [terms('c', 'Home 50', '2027-02-01', 'd'), terms('d', 'Odd', '2027-02-01', 'c')];
    expect(nameOn(plan, round, '2027-01-20')).toBe('Home 50');
  });
});

describe('how the days of a plan are written', () => {
  it('says since when it runs, and until when once a last day was named', () => {
    expect(runningWords(row, '2026-12-25')).toEqual({
      label: 'since 2026-03-01',
      tone: 'ok',
      note: null,
    });
    // A last day still to come is no reason to call it ended: it is charged
    // until then.
    expect(
      runningWords({ ...row, last_day: '2026-12-31', end_reason: 'moving away' }, '2026-12-25'),
    ).toEqual({ label: 'until 2026-12-31', tone: 'warn', note: 'since 2026-03-01 · moving away' });
  });

  it('says why it ended, beside its last day', () => {
    expect(
      runningWords(
        { ...row, state: 'ended', last_day: '2026-12-20', end_reason: 'gone to another' },
        '2026-12-25',
      ),
    ).toEqual({
      label: 'ended 2026-12-20',
      tone: 'idle',
      note: 'since 2026-03-01 · gone to another',
    });
  });

  it('gives a plan that was taken back no last day', () => {
    // It read "ended —", which looks like a date somebody forgot.
    const words = runningWords({ ...row, first_day: '2027-01-01', state: 'ended' }, '2026-12-25');
    expect(words.label).toBe('never ran');
    expect(words.note).toBe('it was to begin 2027-01-01');
  });

  it('says of one that has not begun that it has not', () => {
    expect(runningWords({ ...row, first_day: '2027-01-01' }, '2026-12-25')).toEqual({
      label: 'from 2027-01-01',
      tone: 'info',
      note: 'not begun yet',
    });
    // Its first day is a day of it.
    expect(runningWords({ ...row, first_day: '2026-12-25' }, '2026-12-25').label).toBe(
      'since 2026-12-25',
    );
  });

  it('says how far it is billed, and nothing where nobody worked it out', () => {
    expect(billedText(standing())).toBe('billed to 2026-11-30');
    expect(billedText(standing({ billed_to: null }))).toBe('on no bill yet');
    expect(billedText(undefined)).toBeNull();
  });
});

describe('what a last day leaves to settle', () => {
  it('is said before the plan is ended', () => {
    expect(endingNote(standing(), '2026-12-25')).toBe(
      '2026-12-01 → 2026-12-25 is on no bill yet: the final bill is offered next.',
    );
    expect(endingNote(standing(), '2026-11-30')).toContain('nothing is left to settle');
    const paidAhead = standing({
      billed_to: '2026-12-31',
      next: { ...stretch('2027-01-01', '2027-01-31'), whole: true },
    });
    expect(endingNote(paidAhead, '2026-12-25')).toBe(
      'It is billed to 2026-12-31 already: what was charged for the days after 2026-12-25 can be credited next.',
    );
  });

  it('is the days between, when a last day is moved to a later one', () => {
    // Billed to the last day it had, so there was nothing next to bill.
    const moved = standing({
      last_day: '2026-12-20',
      billed_to: '2026-12-20',
      next: null,
      unbilled: null,
    });
    expect(endingNote(moved, '2026-12-31')).toBe(
      '2026-12-21 → 2026-12-31 is on no bill yet: the final bill is offered next.',
    );
    expect(endingNote(moved, '2026-12-20')).toContain('nothing is left to settle');
  });

  it('names both sides when an earlier month was forgotten and a later one billed', () => {
    const hole = standing({
      billed_to: '2026-12-31',
      next: { ...stretch('2026-11-01', '2026-11-30'), whole: true },
    });
    const note = endingNote(hole, '2026-12-25');
    expect(note).toContain('on no bill yet');
    expect(note).toContain('can be credited');
  });
});

describe('a plan that was entered after it was over', () => {
  // Entered in December, for a line that ran in November only.
  const late = standing({
    first_day: '2026-11-01',
    billed_to: null,
    next: { ...stretch('2026-12-01', '2026-12-31'), whole: true },
  });

  it('is never said to be billed when no bill has a day of it', () => {
    const note = endingNote(late, '2026-11-30');
    expect(note).not.toContain('It is billed');
    expect(note).toBe(
      '2026-11-01 → 2026-11-30 is on no bill here. The plan was entered after that, so those days are taken to have been billed already. A bill for them can be made next, if they were not.',
    );
    // Its end named already, and named again: there is no next period then.
    expect(endingNote({ ...late, next: null }, '2026-11-30')).toBe(note);
  });

  it('is asked about once it has ended, though nothing proposes a bill for it', () => {
    const over = closing({
      first_day: '2026-11-01',
      last_day: '2026-11-30',
      billed_to: null,
    });
    expect(neverBilled(over)).toEqual({ first_day: '2026-11-01', last_day: '2026-11-30' });
    expect(leftToSettle([over])).toBe(true);
    // The bill nobody proposes is not the one the big button is for.
    expect(finalBill([over], false)).toBeNull();
    // With a bill, or a bill on offer, or no day at all, there is no question.
    expect(neverBilled({ ...over, billed_to: '2026-11-30' })).toBeNull();
    expect(neverBilled({ ...over, unbilled: stretch('2026-11-01', '2026-11-30') })).toBeNull();
    expect(neverBilled({ ...over, first_day: null, last_day: null })).toBeNull();
  });
});

describe('the final bill', () => {
  it('is for the days of the plan that ended', () => {
    const ended = [closing({ unbilled: stretch('2026-12-01', '2026-12-25') })];
    expect(finalBill(ended, false)).toEqual({ firstDay: '2026-12-01', lastDay: '2026-12-25' });
  });

  it('is for that plan alone while another of theirs goes on', () => {
    // Otherwise the other plan would be charged 25 days of its month as well.
    const ended = [closing({ unbilled: stretch('2026-12-01', '2026-12-25') })];
    expect(finalBill(ended, true)).toEqual({
      firstDay: '2026-12-01',
      lastDay: '2026-12-25',
      plan: 's1',
    });
  });

  it('is one bill for all of a closed account', () => {
    const ended = [
      closing({ unbilled: stretch('2026-12-10', '2026-12-25') }),
      closing({ subscription_id: 's2', unbilled: stretch('2026-11-01', '2026-12-20') }),
      closing({ subscription_id: 's3' }),
    ];
    expect(finalBill(ended, false)).toEqual({ firstDay: '2026-11-01', lastDay: '2026-12-25' });
  });

  it('is none when everything is billed, or was billed beyond', () => {
    expect(finalBill([closing()], false)).toBeNull();
    expect(finalBill([], false)).toBeNull();
    expect(leftToSettle([closing()])).toBe(false);
    expect(leftToSettle([closing({ unbilled: stretch('2026-12-01', '2026-12-25') })])).toBe(true);
    expect(
      leftToSettle([
        closing({
          beyond: [
            {
              ...stretch('2026-12-26', '2026-12-31'),
              invoice: { id: 'i1', number: '2026-0012', state: 'issued' },
              amount: { currency: 'IQD', minor: 6774, digits: 0, text: '6774' },
            },
          ],
        }),
      ]),
    ).toBe(true);
  });

  it('knows whether another plan goes on', () => {
    const other = standing({ subscription_id: 's2' });
    expect(othersGoOn(billing([standing(), other]), ['s1'])).toBe(true);
    expect(othersGoOn(billing([standing()]), ['s1'])).toBe(false);
    // One that ended before, or ends today, does not go on.
    expect(othersGoOn(billing([standing(), { ...other, last_day: '2026-12-25' }]), ['s1'])).toBe(
      false,
    );
    expect(othersGoOn(billing([standing(), { ...other, last_day: '2026-12-31' }]), ['s1'])).toBe(
      true,
    );
  });
});

describe('a sentence of the engine on its own', () => {
  it('begins with a capital and ends', () => {
    expect(sentence('this records a decision')).toBe('This records a decision.');
    // One that ends already is left as it ends.
    expect(sentence('nothing was sent to a device. Their port may be open.')).toBe(
      'Nothing was sent to a device. Their port may be open.',
    );
    expect(sentence('are you sure?')).toBe('Are you sure?');
    expect(sentence('')).toBe('');
    expect(sentences(['the first thing', 'and the second'])).toBe(
      'The first thing. And the second.',
    );
  });
});
