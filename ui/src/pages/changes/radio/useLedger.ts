/**
 * The engine's list of armed reverts (`changes.guards`), read for one change.
 *
 * The contract has no event for an entry that opens or closes: a revert that
 * has run is closed by the next read of its device, which the radio links
 * feature makes on its own. So the list is asked again with every change
 * event and once a minute besides.
 */

import { useMemo } from 'react';
import { useHasMethod, useRpc } from '@/api/hooks';
import type { ChangesGuardsParams, GuardEntry } from '@/api/types/changes';
import { ledgerOf, type Ledger } from './ledger';
import type { RadioFacts } from './words';

const POLL_MS = 60_000;
const EVENTS = ['changes.changed', 'changes.progress'];

export type LedgerRead =
  /** This engine keeps no such list. */
  | { status: 'absent' }
  | { status: 'loading' }
  /** Whether a revert is armed is then not known, which is not "none". */
  | { status: 'unreadable'; error: Error; retry: () => void }
  /** `failed`: it could not be read again since, so what it says may be over. */
  | { status: 'read'; ledger: Ledger; failed?: { error: Error; retry: () => void } };

/** Without `params`, every device's. */
export function useGuards(params: ChangesGuardsParams | undefined, enabled: boolean) {
  return useRpc<GuardEntry[]>('changes.guards', params, {
    enabled,
    refetchInterval: POLL_MS,
    invalidateOn: EVENTS,
  });
}

/** The reverts of a radio change's two ends; `facts` is missing for every other change. */
export function useLedger(
  facts: RadioFacts | undefined,
  inventory: ReadonlySet<string> | undefined,
): LedgerRead {
  const kept = useHasMethod('changes.guards');
  const wanted = facts !== undefined && kept === true;
  // The written device's own are asked for by its id: the engine then answers
  // the ones of its radio as well, whatever id they were written for.
  const own = useGuards({ device_id: facts?.deviceId }, wanted);
  const all = useGuards({}, wanted);

  const deviceId = facts?.deviceId;
  const peer = facts?.peer;
  const peerId = peer?.deviceId;
  const peerMac = peer?.mac;
  const ledger = useMemo(
    () =>
      deviceId !== undefined && peer !== undefined && own.data && all.data
        ? ledgerOf(deviceId, peer, own.data, all.data, inventory)
        : undefined,
    [deviceId, peerId, peerMac, own.data, all.data, inventory],
  );

  if (kept === false) return { status: 'absent' };
  const error = own.error ?? all.error;
  const failed = error
    ? {
        error,
        retry: () => {
          void own.refetch();
          void all.refetch();
        },
      }
    : undefined;
  if (ledger) return { status: 'read', ledger, failed };
  return failed ? { status: 'unreadable', ...failed } : { status: 'loading' };
}
