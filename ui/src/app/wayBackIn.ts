/**
 * What to do about a connection that a person asked for and that failed over
 * something they can settle on the spot (`docs/dev/spec-way-back-in.md`): the
 * host key is refused until somebody has judged it, or the vault with the
 * password is locked.
 */

import { failedTitle } from '@/api/errors';
import type { HostKeyRef } from '@/api/types/core';
import { toast } from '@/design/Toast';
import { lookAtHostKey } from './HostKeyDialog';
import { openVaultGate } from './VaultGate';

/** An `RpcError`, or the error inside a result: both have a code and its details. */
interface Failure {
  code: string;
  details?: unknown;
}

function detailsOf({ details }: Failure): Record<string, unknown> {
  return typeof details === 'object' && details !== null ? (details as Record<string, unknown>) : {};
}

/** Whose key was refused: the device's, or that of a jump host on the way to it. */
export function refusedKeyOf(error: Failure): HostKeyRef | null {
  const { host, port } = detailsOf(error);
  return error.code === 'host_key' && typeof host === 'string' && typeof port === 'number' ? { host, port } : null;
}

/** Nothing was tried: what it needs is in the locked vault. */
export function isBehindTheVault(error: Failure): boolean {
  return detailsOf(error).reason === 'vault_locked';
}

/**
 * Says that a session somebody asked for was not opened. Over a host key or
 * the locked vault it is answered with the question itself, whatever was
 * answered to it before: a message that stays until it is dismissed would say
 * the same less well, and lie on the buttons of the question.
 */
export function sayNotConnected(title: string, error: Failure & { message: string }): void {
  const key = refusedKeyOf(error);
  if (key) lookAtHostKey(key);
  else if (isBehindTheVault(error)) openVaultGate();
  else toast.error(failedTitle(title, error), { description: error.message });
}
