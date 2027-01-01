import { describe, expect, it } from 'vitest';
import { entriesOf, holdOrder, inGroups } from './order';

const key = (row: string) => row;
const byLetter = { of: (row: string) => row.charAt(0), order: ['b', 'a'] };

describe('the order of a table', () => {
  it('stays as it was while it is held, and what is new comes last', () => {
    const held = { of: 'all', keys: ['c', 'a', 'b'] };
    expect(holdOrder(['x', 'a', 'b', 'c', 'd'], key, held)).toEqual(['c', 'a', 'b', 'x', 'd']);
    expect(holdOrder(['b', 'a'], key, null)).toEqual(['b', 'a']);
  });

  it('puts each group together in the order of the groups, unnamed ones last', () => {
    expect(inGroups(['a1', 'b2', 'z1', 'a2', 'b1'], byLetter)).toEqual(['b2', 'b1', 'a1', 'a2', 'z1']);
  });

  it('counts a heading as a line, so a row is scrolled to where it stands', () => {
    const { entries, entryOfRow } = entriesOf(['b1', 'b2', 'a1'], byLetter.of);
    expect(entries.map((entry) => (entry.kind === 'heading' ? `[${entry.key}]` : entry.row))).toEqual([
      '[b]',
      'b1',
      'b2',
      '[a]',
      'a1',
    ]);
    expect(entryOfRow).toEqual([1, 2, 4]);
    expect(entries[0]).toMatchObject({ rows: ['b1', 'b2'] });
  });

  it('has no heading without groups', () => {
    expect(entriesOf(['a', 'b'], undefined).entryOfRow).toEqual([0, 1]);
  });
});
