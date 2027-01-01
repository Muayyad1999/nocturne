/** A step as a line of a file or of a paste. */

import type { HistoryRow } from '@/api/types/places/history';
import { momentOf } from '../shared/days';

/** How it came to be, where it was not typed. */
export const HOW_WORDS: Partial<Record<HistoryRow['how'], string>> = {
  import: 'from a list',
  taken: 'taken from what was seen',
  test: 'by a port test',
  photo: 'from a photo',
  ticket: 'with a ticket',
  pattern: 'by a pattern',
};

export const LINE_HEADS = ['Step', 'When', 'Who', 'What', 'How', 'Records', 'Taken back by step'];

export const asLine = (row: HistoryRow): string[] => [
  String(row.step),
  momentOf(row.at),
  row.by.name,
  row.title,
  HOW_WORDS[row.how] ?? '',
  String(row.count),
  row.undone_by === undefined ? '' : String(row.undone_by),
];
