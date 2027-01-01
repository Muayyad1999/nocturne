/**
 * Whether this window asks for the master password, or carries on without it.
 *
 * "Carry on without it" is an answer about one lock: it is remembered by the
 * moment the vault was locked (`since`), so a restart, or somebody locking it
 * again, asks anew. It is remembered for this window — in `sessionStorage`, so
 * a reload is not a new question — and no other: at the next desk sits
 * somebody who may know the password.
 */

import { create } from 'zustand';
import { useRpc } from '@/api/hooks';
import type { AiStatus } from '@/api/types/ai';
import type { Credential, VaultStatus } from '@/api/types/core';
import type { Forwarder } from '@/api/types/logs';
import type { ChannelRow } from '@/api/types/monitor';
import { storageKey } from '@/lib/storage';
import { standsStill, standstillOf } from './standstill';

const KEY = storageKey('vault.carried-on');

function remembered(): number | null {
  try {
    const stored = globalThis.sessionStorage?.getItem(KEY);
    return stored ? Number(stored) : null;
  } catch {
    // No storage: the question comes back with a reload.
    return null;
  }
}

function remember(since: number | null): void {
  try {
    if (since === null) globalThis.sessionStorage?.removeItem(KEY);
    else globalThis.sessionStorage?.setItem(KEY, String(since));
  } catch {
    // As above.
  }
}

interface VaultGateState {
  /** The lock somebody carries on without the password through. */
  carriedOn: number | null;
  /** Somebody has just asked for the question, and has not been answered yet. */
  sought: boolean;
}

export const useVaultGate = create<VaultGateState>(() => ({ carriedOn: remembered(), sought: false }));

/** Closes the question for as long as the vault stays locked as it is now. */
export function carryOnWithout(since: number): void {
  remember(since);
  useVaultGate.setState({ carriedOn: since });
}

/**
 * Asks for the master password: what every "Unlock…" does. Some of them stand
 * beside a failure that is older than the vault's state, and then the vault is
 * open already; `VaultGate` says so.
 */
export function openVaultGate(): void {
  remember(null);
  useVaultGate.setState({ carriedOn: null, sought: true });
}

/** What the vault is, for the whole interface: it follows every change of it. */
export function useVault() {
  return useRpc<VaultStatus>('vault.state', undefined, { invalidateOn: ['vault.changed'] });
}

/** `asking` while the dialog is up, `passed` while a locked vault is carried on without, `null` when it is not locked. */
export function useGate(): { state: 'asking' | 'passed'; since: number } | null {
  const vault = useVault().data;
  const carriedOn = useVaultGate((state) => state.carriedOn);
  if (vault?.state !== 'locked') return null;
  return { state: carriedOn === vault.since ? 'passed' : 'asking', since: vault.since };
}

/** What the locked vault holds up, as a clause. Read only by what is shown while it is locked. */
export function useStandstill(): string {
  const credentials = useRpc<Credential[]>('credentials.list', undefined, { invalidateOn: ['credentials.changed'] });
  // `alerts.changed`, because a notice that waits is one more to mention.
  const channels = useRpc<ChannelRow[]>('notify.channels.list', undefined, {
    invalidateOn: ['monitor.status_changed', 'alerts.changed'],
  });
  const forwarders = useRpc<Forwarder[]>('logs.forward.list', undefined, { invalidateOn: ['logs.status_changed'] });
  const assistant = useRpc<AiStatus>('ai.status', undefined, { invalidateOn: ['ai.providers.changed'] });
  return standsStill(
    standstillOf({
      credentials: credentials.data,
      channels: channels.data,
      forwarders: forwarders.data,
      assistant: assistant.data,
    }),
  );
}
