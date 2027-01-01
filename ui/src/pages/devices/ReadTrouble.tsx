/**
 * What is wrong with what was read of one kind: that the last read failed, and
 * why; that the device has since been asked and had none to give; what it has
 * that could not be read into a row; and which columns are older than the rest,
 * because this way to the device does not say them.
 *
 * A failed read never replaces what an earlier one stored, so the rows on the
 * screen may be true and old. Saying only how old they are would leave the
 * reader to guess whether anybody tried again.
 */

import { Info, TriangleAlert } from 'lucide-react';
import { useMemo } from 'react';
import { useRpc } from '@/api/hooks';
import type {
  CollectAbsence,
  CollectFailure,
  CollectFailuresParams,
  KeptColumn,
  Kind,
} from '@/api/types/core';
import { Icon } from '@/design/Icon';
import { TimeAgo } from '@/design/TimeAgo';
import { plural } from '@/lib/format';
import { Absent } from './Absent';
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

/** What a column that was kept is called in a sentence. */
const KEPT_LABEL: Readonly<Record<string, string>> = {
  description: 'descriptions',
  mtu: 'MTU',
  mac: 'MAC addresses',
  ipv4: 'IPv4 addresses',
  ipv6: 'IPv6 addresses',
  kind: 'kinds of interface',
  parent: 'parent interfaces',
  members: 'members',
  mode: 'port modes',
  vlan: 'VLANs',
  vendor: 'vendor',
  model: 'model',
  serial: 'serial number',
  os: 'operating system',
  os_version: 'version',
};

/** The columns kept from one and the same read, in one line each. */
function byRead(kept: readonly KeptColumn[]): { source: string; at: number; what: string }[] {
  const reads = new Map<string, { source: string; at: number; names: string[] }>();
  for (const { source, at, field, rows = [] } of kept) {
    const key = `${source} ${at}`;
    const read = reads.get(key) ?? { source, at, names: [] };
    const label = KEPT_LABEL[field] ?? field;
    read.names.push(rows.length > 0 ? `${label} (${plural(rows.length, 'interface')})` : label);
    reads.set(key, read);
  }
  return [...reads.values()].map(({ source, at, names }) => ({
    source,
    at,
    what: names.join(', '),
  }));
}

export interface ReadTroubleProps {
  failure: CollectFailure | undefined;
  /**
   * For what has been read before: that the device had none to give since, which
   * is why it grows old, and how else it is to be had.
   */
  absence?: CollectAbsence;
  /** As `collect.get` and `collect.status` have it. */
  missing?: readonly string[];
  /** As `collect.get` has it. */
  kept?: readonly KeptColumn[];
}

export function ReadTrouble({ failure, absence, missing = [], kept = [] }: ReadTroubleProps) {
  if (!failure && !absence && missing.length === 0 && kept.length === 0) return null;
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
        {absence && !failure && <Absent absence={absence} />}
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
        {byRead(kept).map(({ source, at, what }) => (
          <p key={`${source} ${at}`}>
            <strong>Kept from an earlier read</strong> over {SOURCE_LABEL[source] ?? source},{' '}
            <TimeAgo at={at} />, because this one does not say it: {what}.
          </p>
        ))}
      </div>
    </div>
  );
}
