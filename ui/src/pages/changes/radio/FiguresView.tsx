/**
 * The proposer's figures beside the engine's own.
 *
 * The engine takes none of the proposer's: it works them out again from the
 * same input and says whether they agree. That answer is the headline, and
 * the table under it is what it was given on.
 */

import { Badge } from '@/design/Badge';
import { Table, type TableColumn } from '@/design/Table';
import { plural } from '@/lib/format';
import type { FigureRow } from './figures';
import { Notice } from './Notice';
import styles from './radio.module.css';

export interface FiguresViewProps {
  rows: readonly FigureRow[];
  /** The engine's own answer; `undefined` where it has not worked them out. */
  agrees: boolean | undefined;
}

const COLUMNS: TableColumn<FigureRow>[] = [
  // With a width of its own, so that a narrow card scrolls the table and does
  // not cut the name of a figure short.
  { id: 'label', header: 'Figure', required: true, width: 220, cell: (row) => row.label },
  { id: 'claimed', header: 'Proposed with', align: 'right', width: 130, cell: (row) => row.claimed },
  {
    id: 'recomputed',
    header: 'The engine’s own',
    align: 'right',
    width: 130,
    cell: (row) => row.recomputed,
  },
  {
    id: 'differs',
    header: 'Compared',
    width: 110,
    cell: (row) => (row.compared === 'differs' ? <Badge tone="warn">differs</Badge> : row.compared),
  },
];

const PROPOSED_ONLY = COLUMNS.filter((column) => column.id === 'label' || column.id === 'claimed');

export function FiguresView({ rows, agrees }: FiguresViewProps) {
  const differing = rows.filter((row) => row.compared === 'differs').length;
  const comparable = rows.every((row) => row.compared !== 'one side only');
  return (
    <>
      {agrees === undefined ? (
        <p className={styles.text}>
          What this change was proposed with. The engine has not worked these figures out itself.
        </p>
      ) : agrees ? (
        <p className={styles.text}>
          The engine worked the figures out again from the same input, and they agree. They are shown for
          comparison only: the plan is built from the devices’ own reads.
        </p>
      ) : (
        <Notice tone="warn" testId="figures-disagree">
          <strong>The engine’s own figures are not the ones this was proposed with</strong>
          <span>
            {differing > 0
              ? `${plural(differing, 'figure')} below ${differing === 1 ? 'differs' : 'differ'}. The plan is built from the devices’ own reads and not on these, but the reason to make this move may no longer hold.`
              : comparable
                ? 'They differ by less than this table shows.'
                : 'None of the figures that both sides give differs by as much as this table shows, and not every one below is given by both.'}
          </span>
        </Notice>
      )}
      <Table
        aria-label="The figures of the proposal beside the engine’s own"
        columns={agrees === undefined ? PROPOSED_ONLY : COLUMNS}
        rows={rows}
        rowKey={(row) => row.key}
        maxHeight={300}
        empty={<p className={styles.text}>No figure was given.</p>}
      />
    </>
  );
}
