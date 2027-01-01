/**
 * Taking a step back. Undo asks nothing, with one exception: a code or a
 * password it would lose is in no history, so nobody could bring it back. What
 * the step itself had lost is no question: that is gone, whoever undoes it, and
 * is said afterwards.
 */

import { rpc } from '@/api/client';
import type { AnyRecord } from '@/api/types/places/door';
import type { HistoryPage, Undone } from '@/api/types/places/history';
import { ask } from './question';
import { type Outcome, write } from './write';

/** Whether the step had written down a code, which goes with it. */
async function broughtOne(step: number): Promise<boolean> {
  const names = (record: AnyRecord | undefined) =>
    ((record as { secrets?: { name: string }[] } | undefined)?.secrets ?? []).map((one) => one.name);
  try {
    const { changes } = await rpc<HistoryPage>('places.history', { step });
    return !changes || changes.some(({ before, after }) => names(after).some((name) => !names(before).includes(name)));
  } catch {
    // Nobody knows: asked once too often is better than once too seldom.
    return true;
  }
}

/** `only`: the records of the step that can still be put back, where others cannot. */
export async function takeBack(step: number, title: string, only?: readonly string[]): Promise<Outcome<Undone>> {
  const params = { step, ...(only ? { only } : {}) };
  const look = await write<Undone>('places.undo', { ...params, dry_run: true });
  // Nothing went out yet: trying again begins with looking.
  if (look.is === 'failed') return { ...look, again: () => takeBack(step, title, only) };
  if (look.is !== 'done') return look;
  const { for_good: forGood, kept } = look.applied;
  // With rows that have to stay it is refused, and that is what is said first.
  const isRefused = kept.length > 0 && only === undefined;
  if (forGood.length > 0 && !isRefused && (await broughtOne(step))) {
    const given = await ask({ title: `Take back: ${title}`, ops: [], goes: { forGood, also: [], by: 'undo' } });
    if (!given) return { is: 'left' };
  }
  return write<Undone>('places.undo', params as object);
}
