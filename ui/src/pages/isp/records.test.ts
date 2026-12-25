import { describe, expect, it } from 'vitest';
import type { Link, Money } from '@/api/types/isp';
import {
  AGREED_NOTE,
  agreedText,
  AMEND_NOTE,
  linkInput,
  minorText,
  notPaidInNotes,
  notPaidText,
  parseBands,
  parseWholeNumber,
  PERIOD_NOUNS,
  PERIOD_WORDS,
  roundingChoices,
  STATE_WORDS,
  termsText,
  UNIT_PRICE_WORDS,
  UNIT_WORDS,
  type LinkForm,
} from './records';

describe('what an account state is called', () => {
  it('has a word, a meaning and a consequence for each of the three', () => {
    for (const state of ['active', 'suspended', 'cancelled'] as const) {
      expect(STATE_WORDS[state].label.length, state).toBeGreaterThan(3);
      expect(STATE_WORDS[state].meaning.length, state).toBeGreaterThan(20);
      expect(STATE_WORDS[state].consequence.length, state).toBeGreaterThan(20);
    }
  });

  it('never says that marking an account will stop the service', () => {
    // `nocturne-isp` has no write path to a device at all, and the interface
    // must not imply one: `tests/boundaries.rs` holds the backend to this and
    // this test holds the words to it.
    const sentences = Object.values(STATE_WORDS).flatMap((words) => [
      words.meaning,
      words.consequence,
    ]);
    for (const sentence of sentences) {
      expect(sentence.toLowerCase(), sentence).not.toMatch(
        /disconnect|cut off|cuts them off|will stop the service|shuts? (them|it) (off|down)|block(s|ed)? (their|the) (traffic|service)/,
      );
    }
  });

  it('says what suspending really does, which is to write it down', () => {
    expect(STATE_WORDS.suspended.consequence).toContain('records a decision');
    expect(STATE_WORDS.suspended.consequence).toContain('somebody changes the router');
    expect(STATE_WORDS.active.consequence).toContain('Nothing is sent to a device');
    expect(STATE_WORDS.cancelled.meaning).toContain('invoices and payments stay');
  });

  it('says of each state what the port may still be doing, and not the same of all three', () => {
    // "Mark active" used to end with the sentence for suspending: the
    // service keeps running until somebody changes the router. For somebody
    // whose port was shut it is the other way round.
    expect(STATE_WORDS.active.consequence).toContain('still shut');
    expect(STATE_WORDS.active.consequence).not.toContain('keeps running');
    expect(STATE_WORDS.cancelled.consequence).toContain('may still be open');
    expect(STATE_WORDS.cancelled.consequence).toContain('on the router');
    // And what becomes of what they were sold.
    expect(STATE_WORDS.cancelled.consequence).toContain('plans still running on it end');
    expect(STATE_WORDS.suspended.consequence).toContain('Their plans go on');
    expect(STATE_WORDS.suspended.meaning).toContain('by name');
  });
});

describe('what a plan says', () => {
  it('writes the terms the subscription itself holds', () => {
    expect(termsText({ mbit: 20, unit: 'per_mbit', period: 'monthly' })).toBe(
      '20 Mbit/s, per megabit, a month',
    );
    expect(termsText({ mbit: 50, unit: 'flat', period: 'yearly' })).toBe('50 Mbit/s, flat, a year');
  });

  it('has a word for every period and every way a price is quoted', () => {
    const periods = ['monthly', 'quarterly', 'yearly'];
    expect(Object.keys(PERIOD_WORDS)).toEqual(periods);
    expect(Object.keys(PERIOD_NOUNS)).toEqual(periods);
    expect(Object.keys(UNIT_WORDS)).toEqual(['per_mbit', 'flat']);
    // "Agreed unit price" over a flat 35 000 asked for a price per megabit.
    expect(UNIT_PRICE_WORDS.per_mbit).toContain('per megabit');
    expect(UNIT_PRICE_WORDS.flat).not.toContain('megabit');
  });

  it('says why a tariff change does not move what somebody pays', () => {
    expect(AGREED_NOTE).toContain('own copy');
    expect(AMEND_NOTE).toContain('already issued');
    // A day belongs to one agreement, and which one is said.
    expect(AMEND_NOTE).toContain('up to the day before');
  });
});

describe('saving a link', () => {
  const stored: Link = {
    id: 'l1',
    name: 'Uplink A',
    description: 'The feed to Tower A',
    device_id: null,
    interface: null,
    tower: 'Tower A',
    capacity_mbit: 100,
    cost_per_mbit: { currency: 'USD', minor: 400, digits: 2, text: '4.00' },
    cost_period: 'monthly',
    created_at: 1,
    updated_at: 1,
  };
  const form = (over: Partial<LinkForm> = {}): LinkForm => ({
    name: 'Uplink A',
    description: 'The feed to Tower A',
    tower: 'Tower A',
    deviceId: '',
    iface: '',
    capacity: '100',
    cost: { currency: 'USD', minor: 400 },
    costPeriod: 'monthly',
    ...over,
  });

  it('says outright that an emptied cost is to be taken off the link', () => {
    // Leaving `cost_per_mbit` out keeps the stored 4.00 — the dialog said
    // "updated", reopened with the old figure, and the margin went on
    // subtracting a cost that had been removed.
    const input = linkInput(form({ cost: null }), stored);
    expect(input.clear_cost).toBe(true);
    expect('cost_per_mbit' in input).toBe(false);
  });

  it('says outright that an emptied capacity is to be taken off the link', () => {
    const input = linkInput(form({ capacity: '  ' }), stored);
    expect(input.capacity_mbit).toBe(0);
  });

  it('sends a figure that is still there as that figure, and never both a cost and its removal', () => {
    const input = linkInput(form({ capacity: '250', cost: { currency: 'USD', minor: 350 } }), stored);
    expect(input.capacity_mbit).toBe(250);
    expect(input.cost_per_mbit).toEqual({ currency: 'USD', minor: 350 });
    expect('clear_cost' in input).toBe(false);
    expect(input.id).toBe('l1');
  });

  it('clears nothing on a new link, or on one that never had the figure', () => {
    const fresh = linkInput(form({ capacity: '', cost: null }), null);
    expect('clear_cost' in fresh).toBe(false);
    expect('capacity_mbit' in fresh).toBe(false);
    expect('id' in fresh).toBe(false);
    const bare = linkInput(form({ capacity: '', cost: null }), {
      ...stored,
      capacity_mbit: 0,
      cost_per_mbit: null,
    });
    expect('clear_cost' in bare).toBe(false);
    expect('capacity_mbit' in bare).toBe(false);
  });
});

describe('a setting typed as text', () => {
  it('is a whole number in range, or it is not saved as something else', () => {
    expect(parseWholeNumber('14', 0, 3650)).toBe(14);
    expect(parseWholeNumber(' 0 ', 0, 3650)).toBe(0);
    for (const bad of ['', '-1', '1.5', '14 days', '1,000', '3651', '1e3']) {
      expect(parseWholeNumber(bad, 0, 3650), bad).toBeNull();
    }
  });

  it('reads the arrears bands as rising whole days, and refuses a list the engine would rearrange', () => {
    expect(parseBands('30, 60, 90')).toEqual([30, 60, 90]);
    expect(parseBands('7,14')).toEqual([7, 14]);
    expect(parseBands('45')).toEqual([45]);
    for (const bad of ['', '0, 30', '60, 30', '30, 30', '30, x', '30; 60', '1.5']) {
      expect(parseBands(bad), bad).toBeNull();
    }
  });
});

describe('what a bill can be rounded to', () => {
  const dinar = { code: 'IQD', digits: 0 } as const;

  it('is off first, and for the dinar begins with the smallest note there is', () => {
    expect(roundingChoices(dinar)).toEqual([
      { value: 0, label: 'Off: the exact sum' },
      { value: 250, label: 'To the nearest 250\u00a0IQD, the smallest note' },
      { value: 500, label: 'To the nearest 500\u00a0IQD' },
      { value: 1000, label: 'To the nearest 1\u202f000\u00a0IQD' },
    ]);
  });

  it('is said in the currency, and never in a count of its smallest unit', () => {
    // 25 is a quarter of a dollar and a fortieth of a Kuwaiti dinar: the
    // same number, which is why the number is not what is shown.
    const dollar = { code: 'USD', digits: 2 } as const;
    const kuwaiti = { code: 'KWD', digits: 3 } as const;
    expect(minorText(dollar, 25)).toBe('0.25\u00a0USD');
    expect(minorText(kuwaiti, 50)).toBe('0.050\u00a0KWD');
    expect(roundingChoices(dollar).map((choice) => choice.label)).toContain(
      'To the nearest 0.25\u00a0USD',
    );
    // What the engine takes: whole minor units, ten thousand at the most.
    for (const row of [dinar, dollar, kuwaiti, { code: 'JPY', digits: 0 } as const]) {
      for (const { value, label } of roundingChoices(row)) {
        expect(value, label).toBeLessThanOrEqual(10_000);
        expect(Number.isInteger(value), label).toBe(true);
      }
    }
  });

  it('keeps a step that something else stored, in its place among the others', () => {
    expect(roundingChoices(dinar, 750).map((choice) => choice.value)).toEqual([
      0, 250, 500, 750, 1000,
    ]);
    // Asking twice does not leave it behind in the list of everybody else.
    expect(roundingChoices(dinar).map((choice) => choice.value)).toEqual([0, 250, 500, 1000]);
  });
});

describe('a sum there are no notes for', () => {
  const dinars = (minor: number): Money => ({
    currency: 'IQD',
    minor,
    digits: 0,
    text: String(minor),
  });
  const dollars: Money = { currency: 'USD', minor: 4_645, digits: 2, text: '46.45' };
  const said = (...totals: Money[]) => {
    const found = notPaidInNotes(totals);
    return found && notPaidText(found);
  };

  it('is named, with the smallest note there is', () => {
    expect(said(dinars(27_097))).toBe(
      '27\u202f097\u00a0IQD cannot be paid in notes: the smallest is 250\u00a0IQD.',
    );
    expect(notPaidInNotes([dinars(27_097)])?.note).toBe(250);
  });

  it('is counted among the bills of a run, whatever else is in it', () => {
    expect(said(dinars(35_000), dinars(27_097), dollars, dinars(7_903))).toBe(
      '2 of these bills in IQD cannot be paid in notes: the smallest is 250\u00a0IQD.',
    );
    expect(said(dinars(35_000), dollars)).toBeNull();
  });

  it('is not claimed of a sum that can be paid, nor of nothing, nor where nobody has said', () => {
    // 250 itself, and what somebody is owed, are no bill that is over or short.
    for (const minor of [250, 27_000, 0, -97]) expect(said(dinars(minor)), String(minor)).toBeNull();
    expect(said(dollars)).toBeNull();
    expect(said()).toBeNull();
  });
});

describe('the line that says what terms were and what they become', () => {
  it('says a flat price whole and a price per megabit as it was quoted', () => {
    expect(agreedText({ mbit: 50, unit: 'flat', period: 'monthly' }, '45 000 IQD')).toBe(
      '50 Mbit/s for 45 000 IQD a month',
    );
    // Not multiplied out: what it comes to is the engine's to say.
    expect(agreedText({ mbit: 50, unit: 'per_mbit', period: 'yearly' }, '3.00 USD')).toBe(
      '50 Mbit/s at 3.00 USD per megabit a year',
    );
  });
});
