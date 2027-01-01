/**
 * The handovers of the nights before, newest first: whose, from when to
 * when, and who took over.
 *
 * Every row is a link. Reading one is not writing in it, and the address of
 * a night can be sent to somebody.
 */

import { ClipboardList } from 'lucide-react';
import { useState } from 'react';
import { Link } from 'react-router';
import type { HandoverHead } from '@/api/types/ops';
import { Button } from '@/design/Button';
import { EmptyState } from '@/design/EmptyState';
import { Panel } from '@/design/Panel';
import { SearchInput } from '@/design/SearchInput';
import { Skeleton } from '@/design/Skeleton';
import { StatusPill } from '@/design/StatusPill';
import { plural } from '@/lib/format';
import { formatTimestamp } from '@/lib/time';
import { SAVED_PAGE, useLastHandover, useSavedHandovers } from './data';
import styles from './Handover.module.css';
import { dayAndClock, span } from './moments';
import { refLink } from './ops';

/** From this many on there is something to look for. */
const WORTH_SEARCHING = 8;

/** The most the engine answers at once. */
const MOST = 500;

export function SavedHandovers({ current }: { current?: string }) {
  const [query, setQuery] = useState('');
  const [limit, setLimit] = useState(SAVED_PAGE);
  const words = query.trim();
  const saved = useSavedHandovers(words === '' ? { limit } : { query: words, limit });
  const newest = useLastHandover().data?.handovers[0]?.id;
  const heads = saved.data?.handovers ?? [];
  const searching = words !== '' || heads.length >= WORTH_SEARCHING;

  return (
    <Panel title="Saved handovers" padding="none">
      {searching && (
        <div className={styles.savedSearch}>
          <SearchInput
            size="sm"
            aria-label="Search the saved handovers"
            placeholder="A name, or what the notes say"
            value={query}
            onChange={setQuery}
          />
        </div>
      )}
      {saved.isPending && (
        <div className={styles.savedEmpty} aria-busy="true">
          <Skeleton shape="block" height={80} />
        </div>
      )}
      {saved.isError && (
        <div className={styles.savedEmpty}>
          <p className={styles.failed} role="alert">
            They could not be read: {saved.error.message}
          </p>
          <Button size="sm" onClick={() => void saved.refetch()}>
            Try again
          </Button>
        </div>
      )}
      {saved.data && heads.length === 0 && (
        <div className={styles.savedEmpty}>
          {words === '' ? (
            <EmptyState
              size="compact"
              icon={ClipboardList}
              title="None saved yet"
              description="What you save is kept as it was that night, with your name, and waits here for whoever takes over."
            />
          ) : (
            <p className={styles.quiet}>
              No saved handover says “{words}”, neither in its notes nor in its names.
            </p>
          )}
        </div>
      )}
      {heads.length > 0 && (
        <ul className={styles.saved}>
          {heads.map((head) => (
            <Row
              key={head.id}
              head={head}
              current={head.id === current}
              isNewest={newest === undefined ? undefined : head.id === newest}
            />
          ))}
        </ul>
      )}
      {saved.data?.next_cursor && (
        <div className={styles.savedMore}>
          {limit < MOST ? (
            <Button
              size="sm"
              variant="ghost"
              onClick={() => setLimit(Math.min(MOST, limit + 5 * SAVED_PAGE))}
            >
              Show older ones
            </Button>
          ) : (
            <p className={styles.quiet}>
              These are the {MOST} newest. Older ones are found by a name or a word in their notes.
            </p>
          )}
        </div>
      )}
    </Panel>
  );
}

function Row({
  head,
  current,
  isNewest,
}: {
  head: HandoverHead;
  current: boolean;
  /** `undefined` while that is not known. */
  isNewest: boolean | undefined;
}) {
  const now = Date.now();
  return (
    <li className={styles.savedRow} data-current={current || undefined}>
      <Link
        className={styles.savedOpen}
        to={refLink({ type: 'handover', id: head.id }) ?? '/ops/handover'}
        aria-current={current ? 'page' : undefined}
        title={`${formatTimestamp(head.period.since)}\n${formatTimestamp(head.period.until)}`}
      >
        <span className={styles.savedWho}>
          {head.author === '' ? <i className={styles.unknown}>No name</i> : head.author}
          {/* Only the newest still waits for somebody. An older one that nobody
              signed for is history, and a list full of warnings hides the one. */}
          {head.waiting && isNewest && (
            <StatusPill tone="warn">Nobody has taken over yet</StatusPill>
          )}
        </span>
        <span className={styles.savedWhen}>{span(head.period.since, head.period.until, now)}</span>
        <span className={styles.savedFacts}>
          {head.taken_over && (
            <span>
              taken over by {head.taken_over.by}, {dayAndClock(head.taken_over.at, now)}
            </span>
          )}
          {head.waiting && isNewest === false && <span>nobody said they took it over</span>}
          <Figure value={head.incidents_opened} word="incident" />
          <Figure value={head.alerts_fired} word="alert" />
          <Figure value={head.changes_applied} word="change" />
          {!head.has_notes && <span>no notes</span>}
          {head.unavailable.length > 0 && (
            <StatusPill
              tone="warn"
              title={head.unavailable.map((entry) => entry.message).join('\n')}
            >
              {plural(head.unavailable.length, 'gap')}
            </StatusPill>
          )}
        </span>
      </Link>
    </li>
  );
}

/** A count that had no source is not known, and not known is not nought. */
function Figure({ value, word }: { value: number | null | undefined; word: string }) {
  if (value == null) {
    return (
      <span className={styles.unknown} title="It could not be read when this was saved.">
        {word}s not known
      </span>
    );
  }
  return value === 0 ? null : <span>{plural(value, word)}</span>;
}
