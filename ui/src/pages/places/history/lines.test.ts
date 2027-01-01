import { expect, it } from 'vitest';
import type { HistoryRow } from '@/api/types/places/history';
import { csvFile } from '../shared/csv';
import { asLine, LINE_HEADS } from './lines';

it('leaves as a line that says by which step it was taken back, and a title is never calculated', () => {
  const at = new Date(2026, 11, 25, 14, 5).getTime();
  const row = { step: 4, at, by: { id: 'local', name: 'This computer' }, title: '=1+1', how: 'import', refs: [], count: 3, can_undo: false, undone_by: 9 } as unknown as HistoryRow;
  expect(asLine(row)).toEqual(['4', '25 Dec 2026, 14:05', 'This computer', '=1+1', 'from a list', '3', '9']);
  expect(asLine(row)).toHaveLength(LINE_HEADS.length);
  expect(csvFile(LINE_HEADS, [asLine(row)])).toContain("'=1+1");
});
