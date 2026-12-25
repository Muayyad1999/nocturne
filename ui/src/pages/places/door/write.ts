/**
 * One write through the one door, and what can come of it.
 *
 * Every page of Places writes with this. A write that did not arrive is sent
 * again with the text it had the first time (`once`), so a cord is never
 * plugged in twice because an answer got lost on the way.
 */

import { rpc } from '@/api/client';
import { type RpcError, toRpcError } from '@/api/errors';
import type { Applied, MovedRow, Op, Problem } from '@/api/types/places/door';

export type Outcome<A extends Applied = Applied> =
  /** `sent`: the operations as they were written after everything was asked. */
  | { is: 'done'; applied: A; sent?: readonly Op[] }
  /** Rows were changed by somebody else in between; nothing was written. */
  | { is: 'moved'; text: string; rows: MovedRow[] }
  /** Something in the list cannot be done; nothing was written. */
  | { is: 'stopped'; text: string; applied: Applied }
  /** It never arrived, or something broke. `again` sends the very same. */
  | { is: 'failed'; error: RpcError; again: () => Promise<Outcome<A>> }
  /** Somebody was asked and said no. */
  | { is: 'left' };

/** A text of its own for each write. Works without a secure context, too. */
export function onceText(): string {
  return [...crypto.getRandomValues(new Uint8Array(12))].map((byte) => byte.toString(16).padStart(2, '0')).join('');
}

const isApplied = (value: unknown): value is Applied =>
  typeof value === 'object' && value !== null && Array.isArray((value as Applied).ops);

/** Sends one step. It never throws: whatever happens is an {@link Outcome}. */
export async function write<A extends Applied = Applied>(
  method: string,
  params: { once?: string; dry_run?: boolean },
): Promise<Outcome<A>> {
  const sent = params.dry_run ? params : { ...params, once: params.once ?? onceText() };
  try {
    return { is: 'done', applied: await rpc<A>(method, sent) };
  } catch (thrown) {
    const error = toRpcError(thrown);
    const details = error.details;
    if (error.code === 'conflict' && Array.isArray((details as { rows?: unknown } | undefined)?.rows)) {
      return { is: 'moved', text: error.message, rows: (details as { rows: MovedRow[] }).rows };
    }
    if (error.code === 'invalid' && isApplied(details)) {
      return { is: 'stopped', text: error.message, applied: details };
    }
    return { is: 'failed', error, again: () => write<A>(method, sent) };
  }
}

/** What stops the operations, with the number of each. */
export function stopsOf(applied: Applied): { i: number; problem: Problem }[] {
  return applied.ops.flatMap((op) =>
    (op.problems ?? []).filter((problem) => problem.level !== 'look').map((problem) => ({ i: op.i, problem })),
  );
}

/** What is only said: it was written all the same. */
export function looksOf(applied: Applied): Problem[] {
  return applied.ops.flatMap((op) => (op.problems ?? []).filter((problem) => problem.level === 'look'));
}
