/** Every channel the link has been on, who moved it, and what each move was worth. */

import { History as HistoryIcon } from 'lucide-react';
import { Link } from 'react-router';
import type { Move } from '@/api/types/radio';
import { Button } from '@/design/Button';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Panel } from '@/design/Panel';
import { Skeleton } from '@/design/Skeleton';
import { Table, type TableColumn } from '@/design/Table';
import { TimeAgo } from '@/design/TimeAgo';
import { formatCount } from '@/lib/format';
import shared from '../Monitoring.module.css';
import type { Moves } from './data';
import { Two } from './parts';
import styles from './Radio.module.css';
import { airText, gainFigure, isFirstSeen, MOVED_BY, movedFrom, movedTo, OF_ITS_NEED } from './words';

/**
 * What a move was worth, or why no such figure is there: nobody predicted
 * anything for a move that was not planned here.
 */
function Gain({ move, gain, absent }: { move: Move; gain: number | null | undefined; absent: string }) {
  if (gain != null) return <>{gainFigure(gain)}</>;
  if (isFirstSeen(move)) return null;
  return <span className={styles.absent}>{move.by === 'person' ? absent : 'Not planned here'}</span>;
}

const COLUMNS: readonly TableColumn<Move>[] = [
  { id: 'at', header: 'When', width: 100, sortValue: (move) => move.at, cell: (move) => <TimeAgo at={move.at} /> },
  {
    id: 'move',
    header: 'Move',
    width: 190,
    cell: (move) => (isFirstSeen(move) ? `First seen on ${movedTo(move)}` : `${movedFrom(move)} to ${movedTo(move)}`),
  },
  {
    id: 'by',
    header: 'By',
    sortValue: (move) => (isFirstSeen(move) ? null : MOVED_BY[move.by]),
    cell: (move) =>
      isFirstSeen(move) ? (
        ''
      ) : (
        <Two
          first={
            move.change_id ? (
              <Link className={shared.linkButton} to={`/changes/${encodeURIComponent(move.change_id)}`}>
                {MOVED_BY[move.by]}
              </Link>
            ) : (
              <span className={styles.cut}>{MOVED_BY[move.by]}</span>
            )
          }
          second={
            move.note ? (
              <span className={styles.cut} title={airText(move.note)}>
                {airText(move.note)}
              </span>
            ) : undefined
          }
        />
      ),
  },
  {
    id: 'predicted',
    header: 'Gain predicted',
    width: 132,
    sortValue: (move) => move.predicted_gain ?? null,
    cell: (move) => <Gain move={move} gain={move.predicted_gain} absent="None claimed" />,
  },
  {
    id: 'realised',
    header: 'Gain realised',
    width: 132,
    sortValue: (move) => move.realised_gain ?? null,
    cell: (move) => <Gain move={move} gain={move.realised_gain} absent="Not known yet" />,
  },
  {
    id: 'outcome',
    header: 'Outcome',
    width: 230,
    cell: (move) => {
      const outcome = move.outcome ? airText(move.outcome) : '';
      return <span title={outcome}>{outcome}</span>;
    },
  },
];

export function HistoryPanel({ moves }: { moves: Moves }) {
  const { rows, error, retry, older, isReadingOlder } = moves;
  const said = [
    error ? `The history could not be read again (${error.message}).` : older && `The latest ${formatCount(rows?.length ?? 0)} are shown.`,
    rows?.some((move) => move.predicted_gain != null || move.realised_gain != null) && `A gain is a share of ${OF_ITS_NEED}.`,
  ].filter(Boolean);

  return (
    <Panel title="Moves" padding="none">
      {rows === undefined ? (
        error ? (
          <ErrorState size="compact" title="The history could not be read" error={error} onRetry={retry} />
        ) : (
          <Skeleton shape="block" height={72} />
        )
      ) : (
        <Table
          className={styles.inset}
          aria-label="Moves of this link"
          density="comfortable"
          columns={COLUMNS}
          rows={rows}
          rowKey={(move) => `${move.at}:${movedTo(move)}`}
          maxHeight={360}
          empty={
            <EmptyState
              size="compact"
              icon={HistoryIcon}
              title="No move is recorded"
              description="A move is recorded when a read finds the link on another channel, whoever moved it."
            />
          }
        />
      )}
      {rows !== undefined && said.length > 0 && (
        <div className={styles.foot}>
          <span className={error ? shared.error : styles.quiet} role={error ? 'status' : undefined}>
            {said.join(' ')}
          </span>
          {older && (
            <Button size="sm" loading={isReadingOlder} onClick={older}>
              Show older moves
            </Button>
          )}
        </div>
      )}
    </Panel>
  );
}
