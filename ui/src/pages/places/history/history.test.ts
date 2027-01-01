import { beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import type { HistoryChange, HistoryRow } from '@/api/types/places/history';
import { answer, useQuestion } from '../door/question';
import { toTakeBack, undoFrom } from './undoFrom';
import { differences, valueText, type Words } from './values';

const backend = vi.hoisted(() => ({ rpc: vi.fn<(method: string, params?: unknown) => Promise<unknown>>() }));
vi.mock('@/api/client', () => ({ rpc: backend.rpc }));
beforeEach(() => {
  backend.rpc.mockReset();
});

const step = (at: number, more: Partial<HistoryRow> = {}): HistoryRow => ({
  step: at,
  at,
  by: { id: 'local', name: 'This computer' } as HistoryRow['by'],
  title: `Step ${at}`,
  how: 'typed' as HistoryRow['how'],
  refs: [],
  count: 1,
  can_undo: true,
  ...more,
});
const numbers = (rows: HistoryRow[]) => rows.map((row) => row.step);

describe('what is to be taken back from a step on', () => {
  it('is every step since then, the last one first, and none before it', () => {
    expect(numbers(toTakeBack([step(1), step(2), step(4), step(3)], 2))).toEqual([4, 3, 2]);
  });

  it('leaves a step alone that was taken back already, together with what took it back', () => {
    const rows = [step(1), step(2, { undone_by: 3 }), step(3, { undoes: 2 })];
    expect(numbers(toTakeBack(rows, 1))).toEqual([1]);
  });

  it('takes back what did a step again', () => {
    const rows = [step(2, { undone_by: 3 }), step(3, { undoes: 2, undone_by: 4 }), step(4, { undoes: 3 })];
    expect(numbers(toTakeBack(rows, 2))).toEqual([4]);
  });

  it('puts an older step back that was taken back since then', () => {
    const rows = [step(1, { undone_by: 3 }), step(3, { undoes: 1 })];
    expect(numbers(toTakeBack(rows, 2))).toEqual([3]);
  });
});

describe('taking them back', () => {
  it('stops at the first that cannot be, and says which and why', async () => {
    backend.rpc.mockImplementation(async (_method, params) => {
      if ((params as { step: number }).step === 2) {
        throw new RpcError('conflict', 'not all', { kept: [{ ref: 'place:b', name: 'Building B', why: 'Sara changed it' }] });
      }
      return { ops: [], kept: [], for_good: [] };
    });
    const counts: number[] = [];
    const result = await undoFrom([step(3), step(2), step(1)], (done) => counts.push(done));
    expect(numbers(result.done)).toEqual([3]);
    expect(result.stopped?.row.step).toBe(2);
    expect(result.stopped?.why).toContain('Sara changed it');
    expect(counts).toEqual([1]);
    expect(backend.rpc.mock.calls.every(([, params]) => (params as { step: number }).step >= 2)).toBe(true);
  });

  it('asks before a step that loses a code, and stops there where it is to stay', async () => {
    backend.rpc.mockImplementation(async (_method, params) => {
      const isCode = (params as { step: number }).step === 2;
      return { ops: [], kept: [], for_good: isCode ? ['“Door code” of Closet 2A'] : [] };
    });
    const going = undoFrom([step(3), step(2), step(1)], () => undefined);
    await vi.waitFor(() => expect(useQuestion.getState().question?.goes?.forGood).toEqual(['“Door code” of Closet 2A']));
    answer(null);
    const result = await going;
    expect(numbers(result.done)).toEqual([3]);
    expect(result.stopped?.row.step).toBe(2);
  });

  it('does not even try one the history says cannot be', async () => {
    const result = await undoFrom([step(1, { can_undo: false, why_not: 'It is older than two years' })], () => undefined);
    expect(result.stopped?.why).toBe('It is older than two years');
    expect(backend.rpc).not.toHaveBeenCalled();
  });
});

describe('before and after', () => {
  const words: Words = {
    nameOf: (ref) => ({ 'place:b2': 'Floor 2', 'contact:s': 'Sara' })[ref],
    own: [{ key: 'cost', name: 'Cost centre', kind: 'text' }],
    uses: [{ id: 'access_point', name: 'Access point' }],
  };
  const change = (before: object | undefined, after: object | undefined, fields: string[]) =>
    ({ ref: 'place:b2a', name: 'Closet 2A', before, after, fields }) as unknown as HistoryChange;

  it('names records, and says of one that is gone that it is', () => {
    expect(differences(change({ parent: 'place:b2' }, { parent: 'place:x' }, ['parent']), words)).toEqual([
      { field: 'Stands in', before: 'Floor 2', after: 'something that is gone' },
    ]);
  });

  it('says only what differs, and nothing of what is kept with each record', () => {
    const rows = differences(change({ name: 'A', rev: 1, notes: 'x' }, { name: 'B', rev: 2, notes: 'x' }, ['name', 'rev']), words);
    expect(rows).toEqual([{ field: 'Name', before: 'A', after: 'B' }]);
  });

  it('shows everything of what is new', () => {
    const rows = differences(change(undefined, { ref: 'place:b2a', kind: 'closet', name: 'Closet 2A', parent: 'place:b2' }, []), words);
    expect(rows.map((row) => `${row.field}: ${row.before || '-'} > ${row.after}`)).toEqual([
      'Kind: - > closet',
      'Name: - > Closet 2A',
      'Stands in: - > Floor 2',
    ]);
  });

  it('reads how one gets in, and the fields of one’s own by their names', () => {
    expect(valueText('access', { key: 'K 114', holder: 'contact:s' }, words)).toBe('key: K 114; has the key: Sara');
    expect(valueText('use', 'access_point', words)).toBe('Access point');
    expect(valueText('use', 'gone', words)).toBe('gone');
    expect(valueText('fields', { cost: '4200' }, words)).toBe('Cost centre: 4200');
  });

  it('reads a cable by its two ends, as somebody would say them', () => {
    const named: Words = { ...words, nameOf: (ref) => ({ 'gear:dev:1': 'SW-01', 'gear:x': 'ATTIC', 'gear:pa': 'Panel A', 'place:b2': 'Floor 2' })[ref] };
    const lines = (...value: object[]) => valueText('lines', value, named);
    expect(lines({ n: 1, a: { port: 'port:dev:1|f|Gi1/0/5' }, b: { gear: 'gear:x' } })).toBe('SW-01 port Gi1/0/5 to ATTIC');
    expect(lines({ n: 1, a: { port: 'port:pa|r|3' }, b: { port: 'port:gone|f|1' } })).toBe(
      'Panel A port 3, at the back to something that is gone port 1',
    );
    expect(lines({ n: 1, a: { place: 'place:b2', text: 'behind the wall' } }, { n: 2, state: 'broken' })).toBe(
      '1: behind the wall, Floor 2 to not known; 2: not known to not known (broken)',
    );
  });

  it('never has the text of a code, only that there is one', () => {
    const shown = valueText('secrets', [{ name: 'Door code', changed_at: 1_700_000_000_000, text: 'not-a-real-code' }], words);
    expect(shown).toContain('Door code');
    expect(shown).not.toContain('not-a-real-code');
  });
});
