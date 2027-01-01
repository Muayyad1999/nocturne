/** A list of forty switches as the engine reads it, for the tests of these pages. Nothing in the application imports it. */

import type { PlacesReading, ReadRow, RowStatus } from '@/api/types/places/read';

export const NO_COUNTS: Record<RowStatus, number> = {
  ask: 0,
  stopped: 0,
  new: 0,
  changed: 0,
  differs: 0,
  same: 0,
  left: 0,
  skipped: 0,
};

const readRow = (n: number, status: RowStatus, name: string, on: string): ReadRow => ({
  n,
  status,
  say: status === 'ask' ? `${name} waits` : `${name}: new`,
  cells: [
    { column: 0, text: name },
    { column: 1, text: 'Building B', means: 'HQ / Building B' },
    { column: 2, text: on, ...(status === 'ask' ? { ask: 'on' } : {}) },
  ],
  ...(status === 'ask' ? { asks: ['on'] } : {}),
});

/** Three rows are new; four hang on "core", which nobody can tell. */
export function listOfSwitches(more: Partial<PlacesReading> = {}): PlacesReading {
  const rows = [
    ...[3, 5, 7].map((n) => readRow(n, 'new', `ATTIC-${n}`, 'SW-B2')),
    ...[2, 4, 6, 8].map((n) => readRow(n, 'ask', `ATTIC-${n}`, 'core')),
    // The headings are a row too, of which nothing is taken.
    { n: 1, status: 'skipped' as const, say: 'The headings', cells: [{ column: 0, text: 'Name' }] },
  ].sort((a, b) => a.n - b.n);
  return {
    id: 'list-1',
    until: Date.now() + 3_600_000,
    as: 'things',
    separator: 'tab',
    lines: 8,
    header: 1,
    columns: [
      { index: 0, heading: 'Name', as: 'name', because: 'heading', sample: ['ATTIC-2'], filled: 7, differs: 0 },
      { index: 1, heading: 'Building', as: 'building', because: 'heading', sample: ['Building B'], filled: 7, differs: 0 },
      { index: 2, heading: 'Uplink', as: 'on', because: 'heading', sample: ['core'], filled: 7, differs: 0 },
    ],
    questions: [
      {
        ask: 'on',
        text: 'Which one is “core”?',
        said: 'core',
        column: 2,
        answers: [
          { answer: 'gear:dev:1', label: 'SW-CORE', line: 'Building A' },
          { answer: 'without', label: 'Write it without that' },
        ],
        free: 'thing',
        count: 4,
        rows: [2, 4, 6, 8],
      },
    ],
    counts: { ...NO_COUNTS, new: 3, ask: 4, skipped: 1 },
    differing: 0,
    will_make: { places: [], things: [{ kind: 'unmanaged_switch', label: 'switch', count: 3, names: ['ATTIC-3'] }], cables: 3, contacts: 0, ports: 0 },
    rows,
    total: rows.length,
    menu: [
      { group: '', columns: [{ as: 'leave', label: 'Leave it out' }] },
      { group: 'Thing', columns: [{ as: 'name', label: 'Name' }, { as: 'on', label: 'Hangs on' }] },
      { group: 'Place', columns: [{ as: 'building', label: 'Building' }] },
    ],
    choices: {},
    hash: 'h1',
    ...more,
  };
}
