/**
 * The shift log: what somebody wrote down while it happened.
 *
 * At four in the morning nobody writes a handover; they write "called
 * CampusFibre, they splice until five" and go on. These lines are what the
 * handover is made of at the end, so they stand above its notes while it is
 * written.
 */

import { Trash2 } from 'lucide-react';
import { useState } from 'react';
import { Link } from 'react-router';
import { rpc } from '@/api/client';
import type { LogLine } from '@/api/types/ops';
import { Button } from '@/design/Button';
import { Badge } from '@/design/Badge';
import { Panel } from '@/design/Panel';
import { Skeleton } from '@/design/Skeleton';
import { toast } from '@/design/Toast';
import { formatCount } from '@/lib/format';
import { formatDate, formatTimestamp } from '@/lib/time';
import { useDeleteLogLine, useShiftLog } from './data';
import { LogComposer } from './LogComposer';
import { lineAgain } from './logLine';
import { clock, dayAndClock } from './moments';
import { refLink } from './ops';
import styles from './ShiftLog.module.css';

const PAGE = 100;

/** The most the engine answers at once (`shiftlog.rs`). */
const MOST = 1_000;

export function ShiftLog({ since, until }: { since: number; until: number | null }) {
  const [limit, setLimit] = useState(PAGE);
  const log = useShiftLog(until === null ? { since, limit } : { since, until, limit });
  const lines = log.data?.lines ?? [];

  return (
    <Panel
      title="Shift log"
      actions={
        lines.length > 0 ? (
          <Badge tone="neutral" variant="outline">
            {formatCount(lines.length)}
            {log.data?.next_cursor ? '+' : ''}
          </Badge>
        ) : undefined
      }
    >
      <div className={styles.log}>
        <LogComposer />
        {log.isPending && <Skeleton shape="block" height={40} />}
        {log.isError && (
          <p className={styles.failed} role="alert">
            The lines of this shift could not be read: {log.error.message}{' '}
            <Button size="sm" onClick={() => void log.refetch()}>
              Try again
            </Button>
          </p>
        )}
        {log.data && lines.length === 0 && (
          <p className={styles.none}>
            Nothing written down in this shift yet. Every line goes into the handover with its
            time.
          </p>
        )}
        {lines.length > 0 && (
          <ul className={styles.lines} aria-label="Lines of the shift log, newest first">
            {lines.map((line) => (
              <Row key={line.id} line={line} />
            ))}
          </ul>
        )}
        {log.data?.next_cursor &&
          (limit < MOST ? (
            <Button
              size="sm"
              variant="ghost"
              onClick={() => setLimit(Math.min(MOST, limit + 2 * PAGE))}
            >
              Show older lines
            </Button>
          ) : (
            <p className={styles.none}>
              These are the {formatCount(MOST)} newest. The handover has all of them.
            </p>
          ))}
      </div>
    </Panel>
  );
}

function Row({ line }: { line: LogLine }) {
  const remove = useDeleteLogLine(() =>
    toast.success('The line is removed', {
      action: {
        label: 'Undo',
        onSelect: () => {
          rpc('ops.log.add', lineAgain(line)).catch((error: unknown) =>
            toast.error('The line could not be put back', {
              description: error instanceof Error ? error.message : undefined,
            }),
          );
        },
      },
    }),
  );
  const today = formatDate(line.at) === formatDate(Date.now());

  return (
    <li className={styles.line} data-testid="log-line">
      <time
        className={styles.when}
        dateTime={new Date(line.at).toISOString()}
        title={formatTimestamp(line.at)}
      >
        {today ? clock(line.at) : dayAndClock(line.at)}
      </time>
      <div className={styles.words}>
        <p className={styles.text}>
          {line.called && (
            <b>
              Called {line.called}
              {line.text !== '' && ': '}
            </b>
          )}
          {line.text}
        </p>
        <p className={styles.facts}>
          <span>{line.author}</span>
          {line.device && (
            <Link to={refLink({ type: 'device', id: line.device.id }) ?? '/devices'}>
              {line.device.name}
            </Link>
          )}
          {line.alert && (
            <Link to={refLink({ type: 'alert', id: line.alert.id }, line.device?.id) ?? '/monitoring'}>
              {line.alert.title === '' ? 'an alert' : line.alert.title}
            </Link>
          )}
          {line.incident_ids.map((id) => (
            <Link key={id} to={refLink({ type: 'incident', id }) ?? '/ops'}>
              also on its incident
            </Link>
          ))}
        </p>
      </div>
      <Button
        size="sm"
        variant="ghost"
        icon={Trash2}
        className={styles.remove}
        aria-label={`Remove the line of ${clock(line.at)}`}
        loading={remove.isPending}
        onClick={() => remove.mutate({ id: line.id })}
      />
    </li>
  );
}
