/**
 * What an answer to a stopped list makes of the operations: a typed name
 * becomes the thing that was meant, a way out goes in front, a reason goes
 * along. Pure, so it can be tested without a page.
 */

import type { Applied, Op, Ref, Said } from '@/api/types/places/door';

/**
 * The same operations with `said` meant as `ref`, wherever it was typed. One
 * answer serves every row that says the same.
 */
export function meaning(ops: readonly Op[], said: Said, ref: Ref): Op[] {
  // Titles, notes and names a person types are no names of records, and stay.
  const names = new Set(['ref', 'to', 'before', 'keep', 'drop', 'place', 'parent', 'a', 'b', 'ports', 'of', 'owner', 'holder', 'deputy', 'call', 'sees', 'route', 'on']);
  const swap = (value: unknown, key: string | null): unknown => {
    if (typeof value === 'string') return key !== null && names.has(key) && value === said ? ref : value;
    if (Array.isArray(value)) return value.map((one) => swap(one, key));
    if (typeof value === 'object' && value !== null) {
      return Object.fromEntries(Object.entries(value).map(([name, one]) => [name, swap(one, name)]));
    }
    return value;
  };
  return ops.map((op) => swap(op, null) as Op);
}

/** The same operations with a way out in front of the one it is for. */
export function withWayOut(ops: readonly Op[], i: number, way: Op): Op[] {
  return [...ops.slice(0, i), way, ...ops.slice(i)];
}

/** Without those that cannot be done: the others are still worth doing. */
export function withoutStopped(ops: readonly Op[], applied: Applied): Op[] {
  const stopped = new Set(applied.ops.filter((op) => op.status === 'stopped').map((op) => op.i));
  return ops.filter((_, i) => !stopped.has(i));
}

/** The numbers of the operations that wait for a reason, and for nothing else. */
export function wantReason(applied: Applied): number[] {
  return applied.ops
    .filter((op) => {
      const stops = (op.problems ?? []).filter((problem) => problem.level !== 'look');
      return stops.length > 0 && stops.every((problem) => problem.level === 'reason');
    })
    .map((op) => op.i);
}

/** Whether a reason, and nothing else, is all that is missing. */
export function onlyReasons(applied: Applied): boolean {
  const waiting = new Set(wantReason(applied));
  return (
    waiting.size > 0 &&
    applied.ops.every(
      (op) => waiting.has(op.i) || !(op.problems ?? []).some((problem) => problem.level !== 'look'),
    )
  );
}
