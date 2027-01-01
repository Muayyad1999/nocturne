/**
 * What is wrong with what was read of one kind: that the last read failed, and
 * why; and what the device has that could not be read into a row.
 *
 * A failed read never replaces what an earlier one stored, so the rows on the
 * screen may be true and old. Saying only how old they are would leave the
 * reader to guess whether anybody tried again.
 */

import { Info, TriangleAlert } from 'lucide-react';
import { useMemo } from 'react';
import { useRpc } from '@/api/hooks';
import type { CollectFailure, CollectFailuresParams, Kind } from '@/api/types/core';
import { Icon } from '@/design/Icon';
import { TimeAgo } from '@/design/TimeAgo';
import { plural } from '@/lib/format';
import { KIND_LABEL, SOURCE_LABEL } from './device';
import styles from './ReadTrouble.module.css';

/** The kinds of a device whose last read failed, kept up with as it is read. */
export function useFailures(deviceId: string): ReadonlyMap<Kind, CollectFailure> {
  const failures = useRpc<CollectFailure[]>(
    'collect.failures',
    { id: deviceId } satisfies CollectFailuresParams,
    { invalidateOn: ['collect.failed', 'collect.updated'] },
  );
  return useMemo(
    () => new Map((failures.data ?? []).map((failure) => [failure.kind, failure])),
    [failures.data],
  );
}

/**
 * The one thing every one of these failures says, when it is one thing: a
 * device that does not answer fails for ten kinds and for a single reason.
 */
export function oneReason(failures: readonly CollectFailure[]): CollectFailure | undefined {
  const [first, ...rest] = failures;
  const same = (other: CollectFailure) =>
    other.message === first?.message && other.source === first.source;
  return rest.every(same) ? first : undefined;
}

export interface ReadTroubleProps {
  failure: CollectFailure | undefined;
  /** As `collect.get` and `collect.status` have it. */
  missing?: readonly string[];
}

export function ReadTrouble({ failure, missing = [] }: ReadTroubleProps) {
  if (!failure && missing.length === 0) return null;
  return (
    <div className={styles.trouble} data-tone={failure ? 'warn' : 'note'}>
      <Icon icon={failure ? TriangleAlert : Info} size={14} className={styles.icon} />
      <div className={styles.text}>
        {failure && (
          <>
            <p>
              <strong>{KIND_LABEL[failure.kind]} could not be read</strong>{' '}
              <TimeAgo at={failure.at} /> over {SOURCE_LABEL[failure.source] ?? failure.source}:{' '}
              {failure.message}
            </p>
            <p className={styles.since}>
              {failure.attempts > 1 && (
                <>
                  Tried {plural(failure.attempts, 'time')}, first <TimeAgo at={failure.since} />.{' '}
                </>
              )}
              {failure.last_good_at === null ? (
                'It has never been read.'
              ) : (
                <>
                  What is here was read <TimeAgo at={failure.last_good_at} />.
                </>
              )}
            </p>
          </>
        )}
        {missing.length > 0 && (
          <>
            <p>
              <strong>Not everything is here.</strong>
            </p>
            <ul>
              {missing.map((sentence) => (
                <li key={sentence}>{sentence}</li>
              ))}
            </ul>
          </>
        )}
      </div>
    </div>
  );
}
