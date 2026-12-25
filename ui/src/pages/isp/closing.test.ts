import { describe, expect, it } from 'vitest';
import type { Closing, PlanStanding, Standing } from '@/api/types/isp';
import {
  billedText,
  endingNote,
  finalBill,
  leftToSettle,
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
