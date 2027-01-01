/**
 * A copy and the device it was made from, side by side: `show vlan brief`,
 * `show ip interface brief` and `show ip route`, as each of the two was last
 * read (`labs.node.compare`).
 *
 * "207 of 207 lines" says what a copy was given; these three tables say
 * whether it works like its device. A row that differs because this is a lab
 * (nothing is cabled to the port, the simulated model does not have it) says
 * so, and is no fault of the copy. Every other difference is.
 */

import { Fragment } from 'react';
import { useRpc } from '@/api/hooks';
import type { CompareRow, CompareState, CompareTable, LabComparison } from '@/api/types/lab';
import { Badge } from '@/design/Badge';
import { ErrorState } from '@/design/ErrorState';
import { Skeleton } from '@/design/Skeleton';
import { TimeAgo } from '@/design/TimeAgo';
import type { Tone } from '@/design/tone';
import { plural } from '@/lib/format';
import styles from './Comparison.module.css';
import { tableWords } from './twin';

export interface ComparisonProps {
  labId: string;
  node: string;
}

export function Comparison({ labId, node }: ComparisonProps) {
  const comparison = useRpc<LabComparison>(
    'labs.node.compare',
    { lab_id: labId, node },
    { invalidateOn: ['collect.updated', 'labs.changed'] },
  );

  if (comparison.isPending) {
    return (
      <div aria-busy="true" aria-label="Reading both sides">
        <Skeleton height={180} shape="block" />
      </div>
    );
  }
  if (comparison.error) {
    return (
      <ErrorState
        title="The two could not be held side by side"
        error={comparison.error}
        onRetry={() => void comparison.refetch()}
        size="compact"
      />
    );
  }

  const { device, copy, tables } = comparison.data;
  return (
    <div className={styles.comparison}>
      {device.device_id == null && (
        <p className={styles.gone}>
          {device.name} is not in the inventory any more, so there is nothing to compare the copy with.
        </p>
      )}
      {tables.map((table) => (
        <Side key={table.kind} table={table} device={device.name} copy={copy.name} />
      ))}
    </div>
  );
}

const STATE: Record<CompareState, { tone: Tone; word: string }> = {
  different: { tone: 'warn', word: 'Differs' },
  explained: { tone: 'info', word: 'Explained' },
  same: { tone: 'ok', word: 'Same' },
};

export function Side({ table, device, copy }: { table: CompareTable; device: string; copy: string }) {
  const [key, ...values] = table.columns;
  const known = table.device_at != null && table.copy_at != null;
  // Where every row is the same the heading has said so, and a column of it
  // would push the two sides apart. Where one is not, that stands first: a
  // narrow window must not hide it behind the scroll bar.
  const judged = table.rows.some((row) => row.state !== 'same');

  return (
    <section className={styles.table} aria-label={table.command}>
      <header className={styles.head}>
        <h4 className={styles.command}>{table.command}</h4>
        <Badge tone={!known ? 'idle' : table.different > 0 ? 'warn' : 'ok'}>
          {tableWords({ ...table, known })}
        </Badge>
        <span className={styles.ages}>
          {device} <Age at={table.device_at} /> · {copy} <Age at={table.copy_at} />
        </span>
      </header>

      {known && table.rows.length > 0 && (
        // A wide table scrolls by itself, with the keyboard too; the page never does.
        <div className={styles.scroll} tabIndex={0} role="group" aria-label={`${table.command}, both sides`}>
          <table>
            <thead>
              <tr>
                <th rowSpan={2} scope="col" className={styles.key}>
                  {key}
                </th>
                {judged && (
                  <th rowSpan={2} scope="col" className={styles.state}>
                    Compared
                  </th>
                )}
                <th colSpan={values.length} scope="colgroup" className={styles.side}>
                  {device}
                </th>
                <th colSpan={values.length} scope="colgroup" className={styles.side}>
                  {copy}
                </th>
              </tr>
              <tr>
                {['device', 'copy'].map((side) => (
                  <Fragment key={side}>
                    {values.map((column, index) => (
                      <th key={column} scope="col" data-first={index === 0 || undefined}>
                        {column}
                      </th>
                    ))}
                  </Fragment>
                ))}
              </tr>
            </thead>
            <tbody>
              {table.rows.map((row) => (
                <tr key={row.key} data-state={row.state}>
                  <th scope="row" className={styles.key}>
                    {row.key}
                  </th>
                  {judged && (
                    <td className={styles.state}>
                      <Badge tone={STATE[row.state].tone} variant="outline">
                        {STATE[row.state].word}
                      </Badge>
                      {row.why && <span className={styles.why}>{row.why}</span>}
                    </td>
                  )}
                  <Cells of={row} side="device" width={values.length} />
                  <Cells of={row} side="copy" width={values.length} />
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      {table.left_out_differing > 0 && (
        <p className={styles.more}>
          {plural(table.left_out_differing, 'more row')}{' '}
          {table.left_out_differing === 1 ? 'differs and is' : 'differ and are'} not shown.
        </p>
      )}
      {table.left_out > 0 && (
        <p className={styles.more}>
          {plural(table.left_out, 'more row')} {table.left_out === 1 ? 'is' : 'are'} the same on both and
          not shown.
        </p>
      )}
    </section>
  );
}

function Age({ at }: { at: number | null | undefined }) {
  return at == null ? (
    <>was never read</>
  ) : (
    <>
      read <TimeAgo at={at} />
    </>
  );
}

/** One side of a row; the values the other side has differently are marked. */
function Cells({ of, side, width }: { of: CompareRow; side: 'device' | 'copy'; width: number }) {
  const mine = of[side];
  const theirs = of[side === 'device' ? 'copy' : 'device'];
  if (!mine) {
    return (
      <td colSpan={width} className={styles.absent} data-first>
        not there
      </td>
    );
  }
  return (
    <>
      {mine.map((value, index) => (
        <td
          key={index}
          data-first={index === 0 || undefined}
          data-differs={(theirs != null && theirs[index] !== value) || undefined}
          title={value}
        >
          {value || '—'}
        </td>
      ))}
    </>
  );
}
