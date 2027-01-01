/**
 * Taking a step back. Undo asks nothing, with one exception: a code or a
 * password it would lose is in no history, so nobody could bring it back.
 */

import type { Undone } from '@/api/types/places/history';
import { ask } from './question';
import { type Outcome, write } from './write';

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
  if (forGood.length > 0 && !isRefused) {
    const given = await ask({ title: `Take back: ${title}`, ops: [], goes: { forGood, also: [], by: 'undo' } });
    if (!given) return { is: 'left' };
  }
  return write<Undone>('places.undo', params as object);
}
