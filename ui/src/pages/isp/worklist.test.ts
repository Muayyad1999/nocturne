import { describe, expect, it } from 'vitest';
import type { CustomerArrears } from '@/api/types/isp';
import { csvText } from './csv';
import {
  dialled,
  EVERYBODY,
  holdsOnAccount,
  NO_TOWER,
  phoneCell,
  promiseWords,
  towersOf,
  workCsv,
  worked,
} from './worklist';

const iqd = (minor: number) => ({ currency: 'IQD' as const, minor, digits: 0, text: `${minor}` });
const usd = (minor: number, text: string) => ({ currency: 'USD' as const, minor, digits: 2, text });

const row = (over: Partial<CustomerArrears> = {}): CustomerArrears => ({
  customer_id: 'c1',
  customer_name: 'كاوە عەلی',
  code: 'A-017',
  state: 'active',
  phone: '+964 770 123 4567',
  address: 'Salim Street 4',
  tower: 'Goizha',
  outstanding: iqd(75_000),
  overdue: iqd(50_000),
  oldest_days: 12,
  invoices: 3,
  promise: null,
  on_account: [],
  deposits: [],
  ...over,
});

const promise = (in_days: number, day = '2026-12-24') => ({ day, note: '', made_at: 1, in_days });

const ROWS = [
  row(),
  row({ customer_id: 'c2', customer_name: 'Zagros Net', oldest_days: null, tower: null, phone: '' }),
  row({ customer_id: 'c3', customer_name: 'Hana', tower: 'Azmar', promise: promise(3) }),
];

const ids = (rows: readonly CustomerArrears[]) => rows.map((one) => one.customer_id);

describe('the list to work through', () => {
  it('leaves rows out and never changes their order', () => {
    expect(ids(worked(ROWS, EVERYBODY))).toEqual(['c1', 'c2', 'c3']);
    expect(ids(worked(ROWS, { ...EVERYBODY, choice: 'overdue' }))).toEqual(['c1', 'c3']);
    expect(ids(worked(ROWS, { ...EVERYBODY, choice: 'promised' }))).toEqual(['c3']);
    expect(ids(worked(ROWS, { ...EVERYBODY, tower: 'Goizha' }))).toEqual(['c1']);
    expect(ids(worked(ROWS, { ...EVERYBODY, tower: NO_TOWER }))).toEqual(['c2']);
    expect(ids(worked(ROWS, { ...EVERYBODY, currency: 'USD' }))).toEqual([]);
  });

  it('finds somebody by a name, and by a number however it is written', () => {
    for (const search of ['كاوە', 'a-017', '0770 1234567'.slice(1), '7701234', 'salim']) {
      expect(ids(worked(ROWS, { ...EVERYBODY, search }))).toContain('c1');
    }
    expect(ids(worked(ROWS, { ...EVERYBODY, search: '999999' }))).toEqual([]);
    // A plus alone is no number, and matches nobody rather than everybody.
    expect(ids(worked([ROWS[1]!], { ...EVERYBODY, search: '+' }))).toEqual([]);
  });

  it('offers the towers there are, and the customers without one', () => {
    expect(towersOf(ROWS).map((tower) => tower.label)).toEqual(['Azmar', 'Goizha', 'No tower']);
  });

  it('says what was promised as it stands today', () => {
    expect(promiseWords(promise(3)).label).toBe('for Thursday, 2026-12-24');
    expect(promiseWords(promise(1)).label).toBe('for tomorrow, 2026-12-24');
    expect(promiseWords(promise(0))).toEqual({ label: 'for today, 2026-12-24', tone: 'warn' });
    expect(promiseWords(promise(-2))).toEqual({
      label: 'for 2026-12-24, 2 days ago',
      tone: 'crit',
    });
  });

  it('offers what is on account and not what is a deposit', () => {
    expect(holdsOnAccount(row({ on_account: [iqd(5_000)] }))).toBe(true);
    expect(holdsOnAccount(row({ deposits: [iqd(50_000)] }))).toBe(false);
  });

  it('dials a number and not a remark', () => {
    expect(dialled('+964 (770) 123-4567')).toBe('tel:+9647701234567');
    expect(dialled('ask Hana')).toBeNull();
  });
});

describe('the list as a file', () => {
  it('has the columns and the rows of the page, and adds no currencies', () => {
    const [header, first, ...rest] = workCsv([
      row({
        promise: { ...promise(1), note: 'after the salary' },
        on_account: [iqd(3_000), usd(250, '2.50')],
        deposits: [iqd(50_000)],
      }),
    ])
      .split('\r\n');
    expect(header).toBe(
      '\ufeffCustomer,Account number,Account,Phone,Address,Tower,Currency,Owed,Overdue,Days overdue,Unpaid invoices,Promised for,What they said,On account,Deposits',
    );
    expect(first).toBe(
      'كاوە عەلی,A-017,Active,+964 770 123 4567,Salim Street 4,Goizha,IQD,75000,50000,12,3,2026-12-24,after the salary,3000 IQD; 2.50 USD,50000 IQD',
    );
    expect(rest).toEqual(['']);
  });

  it('writes a telephone number so that a spreadsheet keeps it', () => {
    // Each was read back from the file by a spreadsheet: as the left side is
    // typed, the nought was lost or a sum was worked out.
    expect(phoneCell('07701234567')).toBe('0770 123 4567');
    expect(phoneCell('+9647701234567')).toBe('+964 770 123 4567');
    expect(phoneCell('+964-770-123-4567')).toBe('+964 770 123 4567');
    expect(phoneCell('(0770) 123-4567')).toBe('0770 123 4567');
    expect(phoneCell('0770 123 4567')).toBe('0770 123 4567');
    for (const remark of ['', 'ask Hana, 0770', '-', '=1+2']) expect(phoneCell(remark)).toBe(remark);
    expect(workCsv([row({ phone: '07701234567' })])).toContain(',0770 123 4567,');
  });

  it('keeps a name a name, whatever it begins with', () => {
    expect(csvText(['a'], [['=HYPERLINK("http://x")'], ['two\nlines'], [-5], ['+1+2']])).toBe(
      '\ufeffa\r\n"\'=HYPERLINK(""http://x"")"\r\n"two\nlines"\r\n-5\r\n\'+1+2\r\n',
    );
  });
});
