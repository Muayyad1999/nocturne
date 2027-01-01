import { describe, expect, it } from 'vitest';
import { listOfSwitches, NO_COUNTS } from './testing';
import type { NewPlace } from '@/api/types/places/read';
import { answerLabel, countsText, givenText, groupsOf, makesText, rowsOf, rowsText, waitBehind, waitingText, writeLabel } from './words';

describe('the words of a pasted list', () => {
  it('count what there is, and nothing of what there is not', () => {
    expect(countsText({ counts: { ...NO_COUNTS, new: 36, changed: 2 }, questions: [] })).toBe('36 new, 2 changed');
    expect(countsText(listOfSwitches())).toBe('3 new, 4 wait for 1 answer');
    expect(countsText({ counts: { ...NO_COUNTS, skipped: 3 }, questions: [] })).toBe('No row that says anything');
  });

  it('do not count a question that was answered or has a guess to go on with', () => {
    const list = listOfSwitches({ counts: { ...NO_COUNTS, new: 3 } });
    const answered = list.questions.map((question) => ({ ...question, answer: 'without' }));
    expect(countsText({ ...list, questions: answered })).toBe('3 new');
    expect(countsText({ ...list, questions: list.questions.map((question) => ({ ...question, taken: 'without' })) })).toBe('3 new');
  });

  it('count rows and not questions: a row that hangs on one with a question waits too', () => {
    const list = listOfSwitches();
    const rows = [...list.rows, { n: 9, status: 'ask' as const, say: 'Waits for row 2', cells: [] }];
    const more = { ...list, rows, counts: { ...list.counts, ask: 5 } };
    expect(countsText(more)).toBe('3 new, 5 wait for 1 answer');
    expect(writeLabel(more.counts)).toBe('Write 3, leave 5');
    expect(waitBehind(more)).toEqual([9]);
    // In one part of a long list nobody can say it of the others.
    expect(waitBehind({ ...more, counts: { ...list.counts, ask: 700 } })).toBeNull();
  });

  it('put new places of one kind together, and leave one in its line when it is called something else', () => {
    const place = (n: number, kind: NewPlace['kind'], path: string): NewPlace => ({ key: `k${n}`, name: `Attic ${n}`, kind, guessed: true, path, depth: 2, rows: 1, first: n });
    const places = [place(1, 'room', 'HQ / Building B'), place(2, 'room', 'HQ / Building C'), place(3, 'building', 'HQ'), place(4, 'room', 'HQ / Building B')];
    const first = new Map(places.map((one) => [one.key, one.kind]));
    expect(groupsOf(places, first).map(({ kind, now, within, places: own }) => [kind, now, within, own.length])).toEqual([
      ['building', 'building', ['HQ'], 1],
      ['room', 'room', ['Building B', 'Building C'], 3],
    ]);
    const changed = places.map((one) => (one.key === 'k2' ? { ...one, kind: 'closet' as const } : one));
    expect(groupsOf(changed, first).map(({ kind, now, places: own }) => [kind, now, own.length])).toEqual([
      ['building', 'building', 1],
      ['room', undefined, 3],
    ]);
  });

  it('say on the button how many rows are written and how many are not', () => {
    expect(writeLabel({ ...NO_COUNTS, new: 36, changed: 2, ask: 2 })).toBe('Write 38, leave 2');
    expect(writeLabel({ ...NO_COUNTS, new: 38, same: 4, skipped: 1 })).toBe('Write 38');
    expect(writeLabel({ ...NO_COUNTS, ask: 2 })).toBe('Write');
  });

  it('say what an answer does for all the rows it is for', () => {
    expect(answerLabel({ answer: 'gear:dev:1', label: 'SW-CORE' }, 4)).toBe('Use SW-CORE for all 4');
    expect(answerLabel({ answer: 'gear:dev:1', label: 'SW-CORE' }, 1)).toBe('Use SW-CORE');
    expect(answerLabel({ answer: 'without', label: 'Write it without that' }, 4)).toBe('Write it without that');
  });

  it('name an answer as it was named on its button, and a typed one as it was typed', () => {
    const [question] = listOfSwitches().questions;
    if (!question) throw new Error('no question');
    const named = () => 'by its ref';
    expect(givenText({ ...question, answer: 'gear:dev:1' }, named)).toBe('SW-CORE');
    expect(givenText({ ...question, answer: '=SW-B2' }, named)).toBe('SW-B2');
    expect(givenText({ ...question, answer: 'gear:x' }, named)).toBe('by its ref');
  });

  it('name the rows, and how many there are besides', () => {
    expect(rowsText({ count: 1, rows: [7] })).toBe('row 7');
    expect(rowsText({ count: 3, rows: [2, 5, 7] })).toBe('3 rows: 2, 5 and 7');
    expect(rowsText({ count: 12, rows: [2, 5, 7, 9, 11] })).toBe('12 rows: 2, 5, 7 and 9 more');
  });

  it('say of a list that waits what is left to do', () => {
    const at = new Date(2026, 11, 3, 14, 5).getTime();
    const waiting = (counts: object) => waitingText({ at, lines: 40, counts: { ...NO_COUNTS, ...counts } }, at + 60_000);
    expect(waiting({ ask: 4, new: 30 })).toMatch(/^Your list of .*05.*, 4 rows wait for an answer$/);
    expect(waiting({ new: 1 })).toMatch(/1 row to write$/);
  });

  it('name what is made in the plural a person uses', () => {
    const list = listOfSwitches();
    expect(makesText(list)).toEqual(['3 switches', '3 cables']);
    const make = { ...list.will_make, cables: 0, things: [{ kind: 'battery' as const, label: 'battery', count: 2, names: [] }], secrets: [{ as: 'vault:Door code', count: 1 }] };
    expect(makesText({ will_make: make })).toEqual(['2 batteries', '1 code for the vault']);
  });

  it('show first the rows somebody has to look at', () => {
    const { rows } = listOfSwitches();
    expect(rowsOf(rows, 'open').map((row) => row.n)).toEqual([2, 4, 6, 8]);
    expect(rowsOf(rows, 'all')).toHaveLength(8);
    expect(rowsOf(rows, 'new').map((row) => row.n)).toEqual([3, 5, 7]);
  });
});
