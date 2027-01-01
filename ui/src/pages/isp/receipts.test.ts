import { describe, expect, it } from 'vitest';
import type { CurrencyRow, Payment, Settlement, SplitRow } from '@/api/types/isp';
import {
  amountIn,
  chosenBills,
  conversionOf,
  paysText,
  rateDraft,
  receiptActions,
  receiptState,
  settlesOf,
  toggled,
} from './receipts';

const iqd = (minor: number) => ({ currency: 'IQD' as const, minor, digits: 0, text: `${minor}` });

const bill = (id: string, owed: number, settles: number): SplitRow => ({
  invoice_id: id,
  number: `INV-${id}`,
  period_start: 1,
  period_end: 2,
  span: 'monthly',
  due_at: null,
  days_overdue: null,
  utc_offset_minutes: 180,
  outstanding: iqd(owed),
  settles: iqd(settles),
  uses: iqd(settles),
  leaves: iqd(owed - settles),
});

const BILLS = [bill('1', 25_000, 25_000), bill('2', 25_000, 25_000), bill('3', 25_000, 10_000)];

const stands = (over: Partial<Settlement> = {}): Settlement => ({
  id: 's1',
  payment_id: 'p1',
  customer_id: 'c1',
  invoice_id: '1',
  invoice_number: 'INV-1',
  amount: iqd(25_000),
  conversion: null,
  settled: iqd(25_000),
  settled_exact: true,
  at: 1,
  state: 'standing',
  reason: '',
  taken_back_at: null,
  ...over,
});

const receipt = (over: Partial<Payment> = {}): Payment => ({
  id: 'p1',
  number: 'R-2026-0001',
  customer_id: 'c1',
  amount: iqd(75_000),
  method: 'cash',
  reference: '',
  note: '',
  taken_by: '',
  at: 1,
  state: 'recorded',
  void_reason: '',
  voided_at: null,
  deposit_id: null,
  recorded_at: 1,
  settles: [stands()],
  on_account: iqd(50_000),
  invoice_id: null,
  conversion: null,
  settled: null,
  settled_exact: true,
  ...over,
});

const CURRENCIES = [
  { code: 'USD', digits: 2 },
  { code: 'IQD', digits: 0 },
] as unknown as CurrencyRow[];

describe('which bills money is for', () => {
  it('is for all of them, oldest first, until somebody chooses', () => {
    expect(chosenBills('all', BILLS)).toHaveLength(3);
    expect(settlesOf('all', BILLS)).toBe('oldest_first');
  });

  it('goes on account only when every bill is unticked, and that is a choice', () => {
    const none = ['1', '2', '3'].reduce<ReturnType<typeof toggled>>(
      (chosen, id) => toggled(chosen, BILLS, id),
      'all',
    );
    expect(settlesOf(none, BILLS)).toBeUndefined();
    expect(settlesOf('all', [])).toBeUndefined();
  });

  it('names the bills that are ticked, in the order they are paid in and not that of the ticks', () => {
    const chosen = toggled(toggled(toggled('all', BILLS, '1'), BILLS, '3'), BILLS, '1');
    expect(settlesOf(chosen, BILLS)).toEqual([{ invoice_id: '1' }, { invoice_id: '2' }]);
    // All of them again is all of them, whatever comes to be unpaid meanwhile.
    expect(toggled(chosen, BILLS, '3')).toBe('all');
  });

  it('says what it pays as somebody would say it', () => {
    expect(paysText(BILLS)).toMatch(/^2 bills in full and 10.000.IQD of INV-3$/);
    expect(paysText(BILLS.slice(0, 1))).toBe('INV-1 in full');
    expect(paysText([bill('1', 25_000, 0)])).toBe('');
  });
});

describe('what can still be done with a receipt', () => {
  it('sets against a bill what is on account, and takes off what stands', () => {
    expect(receiptActions(receipt())).toEqual({ settle: true, takeBack: true, void: true });
    const all = receipt({ on_account: iqd(0) });
    expect(receiptActions(all).settle).toBe(false);
    const off = receipt({ settles: [stands({ state: 'taken_back' })] });
    expect(receiptActions(off).takeBack).toBe(false);
  });

  it('does nothing with a void one', () => {
    expect(receiptActions(receipt({ state: 'void' }))).toEqual({
      settle: false,
      takeBack: false,
      void: false,
    });
  });

  it('does not say that a kept deposit was received that day', () => {
    expect(receiptState(receipt({ deposit_id: 'd1' })).label).toBe('Kept deposit');
  });
});

describe('the rate that is asked for', () => {
  const untouched = { text: null, turned: false };

  it('is so many dinars for a dollar, whichever of them the bill is in', () => {
    for (const [bills, money] of [
      ['USD', 'IQD'],
      ['IQD', 'USD'],
    ] as const) {
      const rate = rateDraft(bills, money, untouched, null, CURRENCIES);
      expect([rate.from, rate.to]).toEqual(['USD', 'IQD']);
      expect(rate.text).toBe('');
    }
  });

  it('is filled in with the one typed earlier today, and says where it is from', () => {
    const today = { from: 'USD', to: 'IQD', text: '1480', day: '2026-12-24' };
    const rate = rateDraft('USD', 'IQD', untouched, today, CURRENCIES);
    expect(rate).toMatchObject({ text: '1480', fromToday: true });
    expect(conversionOf(rate)).toEqual({ from: 'USD', to: 'IQD', rate: 1480 });
    // Typed over, it is theirs and no longer "from today".
    const own = rateDraft('USD', 'IQD', { text: '1500', turned: false }, today, CURRENCIES);
    expect(own.fromToday).toBe(false);
    expect(own.text).toBe('1500');
    // Turned round, the old figure would be wrong by a factor of two million.
    expect(rateDraft('USD', 'IQD', { text: null, turned: true }, today, CURRENCIES).text).toBe('');
  });

  it('sends no rate that is no rate', () => {
    expect(
      conversionOf(rateDraft('USD', 'IQD', { text: 'abc', turned: false }, null, CURRENCIES)),
    ).toBeUndefined();
    expect(conversionOf(null)).toBeUndefined();
  });
});

it('finds what is on account in a currency, and nothing in one where there is none', () => {
  expect(amountIn([iqd(500)], 'IQD')).toEqual(iqd(500));
  expect(amountIn([iqd(500)], 'USD')).toBeNull();
  expect(amountIn([iqd(0)], 'IQD')).toBeNull();
});
