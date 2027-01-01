/**
 * The reverts no running change accounts for, above the list of changes.
 *
 * Until a read shows such a revert gone the engine refuses every radio change
 * on its device, so whoever meets that refusal has to find the revert: the
 * page of the change that armed it holds the button that removes it.
 */

import { TriangleAlert } from 'lucide-react';
import type { ReactNode } from 'react';
import { Link } from 'react-router';
import { useHasMethod, useRpc } from '@/api/hooks';
import type { ChangesListParams, ChangeSummary, GuardEntry } from '@/api/types/changes';
import type { DeviceRow } from '@/api/types/core';
import { ledgerTime, wouldDo } from './ledger';
import { useGuards } from './useLedger';
import { asSentence } from './words';
import styles from './radio.module.css';

/** More than this and the list of changes itself would be pushed off the page. */
const LISTED = 3;
const RUNNING: ChangesListParams = { state: 'applying' };

export function LeftoverNotice() {
  // An engine without the method keeps no such list, and there is nothing to say.
  const kept = useHasMethod('changes.guards') === true;
  const guards = useGuards({}, kept);
  const armed = (guards.data ?? []).filter((entry) => entry.open);
  const running = useRpc<ChangeSummary[]>('changes.list', RUNNING, {
    enabled: kept && armed.length > 0,
    invalidateOn: ['changes.changed'],
  });
  const devices = useRpc<DeviceRow[]>('devices.list', undefined, {
    enabled: kept && armed.length > 0,
    invalidateOn: ['devices.changed'],
  });
  if (!kept) return null;

  // A revert whose change is being applied is that change at work. Which ones
  // those are has to be known first, or this would raise an alarm over it.
  const atWork = running.data && new Set(running.data.map((change) => change.id));
  const left = atWork ? armed.filter((entry) => !atWork.has(entry.change_id)) : [];
  // Both are read again and again: what an older answer holds may be over, and
  // an older answer without an entry is no proof that there is none now.
  const unread = guards.error
    ? { what: 'The list of armed reverts', error: guards.error }
    : armed.length > 0 && running.error
      ? { what: 'Which changes are being applied', error: running.error }
      : undefined;
  if (left.length === 0) {
    return unread ? (
      <Notice title="Whether a revert was left armed on a radio is not known">
        <p className={styles.text}>
          {unread.what} could not be read: {asSentence(unread.error.message)}
        </p>
      </Notice>
    ) : null;
  }

  const more = left.length - LISTED;
  return (
    <Notice
      title={left.length === 1 ? 'A revert was left armed on a radio' : `${left.length} reverts were left armed on radios`}
    >
      <p className={styles.text}>
        Until a read of its device shows it gone, Nocturne refuses every radio change that involves that device.
      </p>
      <ul className={styles.bullets}>
        {left.slice(0, LISTED).map((entry) => (
          <Leftover
            key={`${entry.device_id}/${entry.name}`}
            entry={entry}
            device={devices.data?.find((device) => device.id === entry.device_id)}
            read={devices.data !== undefined}
          />
        ))}
      </ul>
      {more > 0 && <p className={styles.text}>and {more} more.</p>}
      {unread && (
        <p className={styles.text}>
          {unread.what} could not be read again, so this may be over by now: {asSentence(unread.error.message)}
        </p>
      )}
    </Notice>
  );
}

function Leftover({
  entry,
  device,
  read,
}: {
  entry: GuardEntry;
  device: DeviceRow | undefined;
  /** The inventory has been read, so a device that is not in it is not there. */
  read: boolean;
}) {
  const name = device?.name ?? (read ? 'A device that is not in the inventory any more' : entry.device_id);
  return (
    <li data-testid="leftover">
      <strong>{name}</strong>, due at {ledgerTime(entry.due_at, Boolean(device?.lab))}: it would {wouldDo(entry)}.{' '}
      <Link to={`/changes/${entry.change_id}`}>Open the change that armed it</Link>, to read the device again or to
      remove the revert.
    </li>
  );
}

function Notice({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className={styles.leftover} aria-label="Reverts left armed" data-testid="leftover-notice">
      <TriangleAlert size={16} aria-hidden />
      <div className={styles.noticeText}>
        <strong>{title}</strong>
        {children}
      </div>
    </section>
  );
}
