/**
 * The armed reverts of a link's two radios, as the change engine recorded
 * them (`changes.guards`).
 *
 * An entry is open until a read of the device shows it gone, so an open entry
 * is not a mistake while its change is being applied: it is that change's own
 * dead-man. Only one whose change has ended was left behind, and only that is
 * offered for removal.
 */

import type { ChangeState, GuardEntry } from '@/api/types/changes';
import { formatDateTime } from '@/lib/time';
import { formatDuration } from '@/lib/format';
import type { Linked } from '../change';
import { airText, sameMac, type PeerEnd } from './words';

export interface LedgerRow {
  entry: GuardEntry;
  end: 'device' | 'peer';
  /**
   * The device a removal is written for. Missing where the entry's device has
   * left the inventory and no device of this change has its radio.
   */
  removeOn?: string;
}

export interface Ledger {
  open: LedgerRow[];
  /** Entries a read has shown gone. */
  closed: number;
}

const keyOf = (entry: GuardEntry) => `${entry.device_id}/${entry.name}`;

/**
 * The entries that concern a change: the written device's, as the engine
 * answers them for that id, and the peer's, found by its id or its radio's
 * MAC among all of them. `inventory` is missing while it has not been read;
 * a device is then taken to be in it, because the engine refuses a removal
 * for one that is not, and a button that comes and goes helps nobody.
 */
export function ledgerOf(
  deviceId: string,
  peer: PeerEnd,
  ofDevice: readonly GuardEntry[],
  all: readonly GuardEntry[],
  inventory: ReadonlySet<string> | undefined,
): Ledger {
  const known = (id: string) => inventory === undefined || inventory.has(id);
  const rows = new Map<string, LedgerRow>();
  for (const entry of ofDevice) {
    rows.set(keyOf(entry), {
      entry,
      end: 'device',
      // Answered for this id although it was written for another: the same
      // radio under a new inventory record, and the engine takes it there.
      removeOn: known(entry.device_id) ? entry.device_id : deviceId,
    });
  }
  for (const entry of all) {
    if (rows.has(keyOf(entry))) continue;
    if (entry.device_id !== peer.deviceId && !sameMac(entry.mac, peer.mac)) continue;
    rows.set(keyOf(entry), {
      entry,
      end: 'peer',
      removeOn: known(entry.device_id)
        ? entry.device_id
        : peer.deviceId !== undefined && known(peer.deviceId)
          ? peer.deviceId
          : undefined,
    });
  }
  const list = [...rows.values()];
  return {
    open: list.filter((row) => row.entry.open).sort((a, b) => b.entry.armed_at - a.entry.armed_at),
    closed: list.filter((row) => !row.entry.open).length,
  };
}

/** What an open entry is, by the change that armed it. */
export type Standing =
  /** Its change is being applied: the dead-man is doing its work. */
  | 'at work'
  /** Its change has ended. */
  | 'left behind'
  /** This change is the one that removes it. */
  | 'being removed'
  /** Its change is still being read. */
  | 'loading'
  /** Its change could not be read, so whether that has ended is not known. */
  | 'not known';

export function standingOf(
  entry: GuardEntry,
  armedBy: Linked,
  removal: { name: string; state: ChangeState } | undefined,
): Standing {
  if (removal && removal.name === entry.name && removal.state !== 'failed' && removal.state !== 'cancelled') {
    return 'being removed';
  }
  switch (armedBy.status) {
    case 'found':
      return armedBy.change.state === 'applying' ? 'at work' : 'left behind';
    // The engine refuses to delete a change an open entry refers to, so one
    // that is gone all the same is certainly not running.
    case 'missing':
      return 'left behind';
    case 'loading':
      return 'loading';
    case 'unreadable':
      return 'not known';
  }
}

/** What the revert does if it runs, for a sentence that says "it would". */
export function wouldDo(entry: Pick<GuardEntry, 'restores'>): string {
  return entry.restores.length === 0
    ? 'change nothing on the radio: it only removes itself and leaves its mark in the log'
    : `put ${entry.restores.map(({ property, value }) => `${property} back to ${airText(value)}`).join(', ')}`;
}

/** Before 2001 is no date of a device: it is a lab's time counted from its start. */
const EPOCH_TIMES_START = 978_307_200_000;

/**
 * A time the ledger holds. A lab device's is the lab's own time, which has
 * nothing to do with the clock on the wall, and is said to be.
 */
export function ledgerTime(at: number, lab: boolean): string {
  if (!lab) return formatDateTime(at);
  return at < EPOCH_TIMES_START
    ? `${formatDuration(at)} after the lab started`
    : `${formatDateTime(at, { utc: true })} by the lab’s clock`;
}
