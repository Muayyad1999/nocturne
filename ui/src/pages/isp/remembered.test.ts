// @vitest-environment happy-dom
import { beforeEach, describe, expect, it } from 'vitest';
import { lastMethod, rateOfToday, remember } from './remembered';

const rate = (text: string, day = '2026-12-24') => ({ from: 'USD', to: 'IQD', text, day });

beforeEach(() => localStorage.clear());

describe('what does not have to be typed again', () => {
  it('keeps the way the last payment came in, and a payment that names none does not forget it', () => {
    expect(lastMethod()).toBe('');
    remember('FastPay', null, '2026-12-24');
    remember('', null, '2026-12-24');
    expect(lastMethod()).toBe('FastPay');
  });

  it('offers a rate on the day it was typed and never on the next', () => {
    remember('cash', rate('1480'), '2026-12-24');
    expect(rateOfToday('IQD', 'USD', '2026-12-24')?.text).toBe('1480');
    expect(rateOfToday('USD', 'IQD', '2026-12-25')).toBeNull();
    expect(rateOfToday('USD', 'EUR', '2026-12-24')).toBeNull();
  });

  it('keeps one rate for a pair, the last one', () => {
    remember('cash', rate('1480'), '2026-12-24');
    remember('cash', rate('1490'), '2026-12-24');
    expect(rateOfToday('USD', 'IQD', '2026-12-24')?.text).toBe('1490');
  });

  it('reads what some other version wrote as nothing', () => {
    for (const key of ['', 'x']) remember(key, null, '');
    const stored = Object.keys(localStorage)[0] ?? '';
    localStorage.setItem(stored, '{"method":7,"rates":"no"}');
    expect(lastMethod()).toBe('');
    expect(rateOfToday('USD', 'IQD', '2026-12-24')).toBeNull();
  });
});
