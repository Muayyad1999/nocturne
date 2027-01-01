import { describe, expect, it } from 'vitest';
import { isolated, named } from './bidi';

const set = (text: string) => `\u2068${text}\u2069`;

describe('a name written from right to left', () => {
  it('is set apart, so that the dates and amounts after it keep their order', () => {
    expect(`${named('أحمد حسن')} · 2026-11-01 → 2026-11-30`).toBe(
      `${set('أحمد حسن')} · 2026-11-01 → 2026-11-30`,
    );
    // Kurdish is written with letters of its own.
    expect(named('هەوار کەریم')).toBe(set('هەوار کەریم'));
    // The digits of a name are part of it, on whichever side they stand.
    expect(named('صيدلية النور 24')).toBe(set('صيدلية النور 24'));
  });

  it('is found in a sentence of the engine, and nothing else in it is touched', () => {
    expect(isolated('باقة المنزل — 10 Mbit/s (part period)')).toBe(
      `${set('باقة المنزل')} — 10 Mbit/s (part period)`,
    );
    expect(isolated('the totals stop before صيدلية النور ٢٤ ساعة: 1 of 2')).toBe(
      `the totals stop before ${set('صيدلية النور ٢٤ ساعة')}: 1 of 2`,
    );
    expect(isolated('صيدلية ٢٤: 45 000 IQD')).toBe(`${set('صيدلية ٢٤')}: 45 000 IQD`);
  });

  it('is set apart once, however many hands the sentence goes through', () => {
    const sentence = `${named('أحمد')}: 45 000 IQD`;
    expect(isolated(sentence)).toBe(sentence);
    expect(isolated(isolated('أحمد: 1'))).toBe(isolated('أحمد: 1'));
  });
});

describe('any other name', () => {
  it('is left as it is, down to the last character', () => {
    for (const name of ['Tigris Trading', 'Café Žižkov 24', 'Ωmega', '', '2026-0035']) {
      expect(named(name)).toBe(name);
      expect(isolated(name)).toBe(name);
    }
  });
});
