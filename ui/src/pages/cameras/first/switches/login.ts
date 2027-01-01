/**
 * One login for the switches that have none, tried before it is given to all:
 * a wrong one on forty switches is forty locked accounts.
 */

import { rpc } from '@/api/client';
import { toRpcError } from '@/api/errors';
import type { SwitchRow } from '@/api/types/cameras/place';
import type { ConnectionTest } from '@/api/types/core';

/** How many are tried before the others get it. */
export const FIRST_ON = 2;

export type Tried =
  | { took: string[] }
  | { stopped: { name: string; why: string }; took: string[] };

/** Answers with the switches that have it now. */
export async function giveLogin(
  rows: readonly SwitchRow[],
  credential: string,
  onTry: (name: string) => void,
): Promise<Tried> {
  const took: string[] = [];
  for (const row of rows.slice(0, FIRST_ON)) {
    onTry(row.name);
    let why: string | undefined;
    await rpc('devices.update', { id: row.device_id, credential_id: credential });
    try {
      const test = await rpc<ConnectionTest>('devices.test', { id: row.device_id });
      if (!test.ok) why = test.error?.message ?? '';
    } catch (error) {
      why = toRpcError(error).message;
    }
    if (why !== undefined) {
      // It had none, and a login that was refused is not left with it: the
      // next reading would knock with it again.
      await rpc('devices.update', { id: row.device_id, credential_id: '' });
      return { stopped: { name: row.name, why }, took };
    }
    took.push(row.device_id);
  }
  for (const row of rows.slice(FIRST_ON)) {
    await rpc('devices.update', { id: row.device_id, credential_id: credential });
    took.push(row.device_id);
  }
  return { took };
}
