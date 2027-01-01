/**
 * What an answer to a stopped list makes of the operations: a typed name
 * becomes the thing that was meant, a way out goes in front, a reason goes
 * along. Pure, so it can be tested without a page.
 */

import type { Applied, Op, Problem, Ref, Said } from '@/api/types/places/door';

/**
 * `typed` with what the door did not understand of it replaced by `ref`; null
 * where it does not say it. What follows stays: `SW-COER Gi1/0/5` is port
 * Gi1/0/5 of whatever SW-COER was meant to be, and for a port that was named in
 * part (`SW-CORE 5`) its reference says all of it.
 */
export function meantIn(typed: string, said: Said, ref: Ref): string | null {
  const text = typed.trim();
  if (text === said) return ref;
  if (ref.startsWith('port:')) {
    return text.endsWith(said) && /[^\s:,-]\s*[\s:]$/.test(text.slice(0, -said.length)) ? ref : null;
  }
  const rest = text.startsWith(said) ? text.slice(said.length) : '';
  return /^[\s:]/.test(rest) ? `${ref} ${rest.replace(/^[\s:]+/, '')}` : null;
}

/** Titles, notes and names a person types are no names of records, and stay. */
const SAYS_A_RECORD = new Set(['ref', 'to', 'before', 'keep', 'drop', 'place', 'parent', 'a', 'b', 'ports', 'of', 'owner', 'holder', 'deputy', 'call', 'sees', 'route', 'on']);

/**
 * The same operations with `said` meant as `ref`, wherever it was typed. One
 * answer serves every row that says the same. `at` are the operations the
 * question was asked for: only there `said` may be a part of what was typed,
 * because `5` is another port behind every other name.
 */
export function meaning(ops: readonly Op[], said: Said, ref: Ref, at: readonly number[] = []): Op[] {
  return ops.map((op, i) => {
    // The door asks for one end at a time: the first that fits was meant.
    let isOpen = at.includes(i);
    const one = (text: string): string => {
      if (text === said) {
        isOpen = false;
        return ref;
      }
      const part = isOpen ? meantIn(text, said, ref) : null;
      if (part === null) return text;
      isOpen = false;
      return part;
    };
    const swap = (value: unknown, key: string | null): unknown => {
      if (typeof value === 'string') return key !== null && SAYS_A_RECORD.has(key) ? one(value) : value;
      if (Array.isArray(value)) return value.map((each) => swap(each, key));
      if (typeof value === 'object' && value !== null) {
        return Object.fromEntries(Object.entries(value).map(([name, each]) => [name, swap(each, name)]));
      }
      return value;
    };
    return swap(op, null) as Op;
  });
}

const isNew = (side: unknown): side is Said => typeof side === 'string' && side.startsWith('tmp:');

/**
 * A way out as it can be sent along with `op`, which was stopped. The door
 * looked with the new things of the list made for a moment, and its way out
 * names one by the reference it had then; sent again, only its `tmp` is known.
 */
export function wayFor(op: Op | undefined, way: Op): Op {
  if (way.op !== 'cable.move_end' || op?.op !== 'cable.connect') return way;
  const fresh = [op.a, op.b].find(isNew);
  return fresh === undefined ? way : { ...way, to: fresh };
}

/**
 * The same operations with a way out for the one that is stopped. It goes in
 * front of that one: the old cable is taken out, then the new one goes in. But
 * what ends a record stands instead of it: removed "with its things", a place
 * is not there to be removed once more, and what is taken out of service is
 * not to be removed on top of that.
 */
export function withWayOut(ops: readonly Op[], i: number, way: Op): Op[] {
  const op = ops[i];
  const before = ops.slice(0, i);
  const after = ops.slice(i + 1);
  if (way.op === 'place.remove' || way.op === 'gear.retire') return [...before, way, ...after];
  if (way.op === 'place.merge') {
    // What else was typed about the one that goes is meant of the one that stays.
    const { name: _name, parent: _parent, before: _before, rev: _rev, ...rest } = (op ?? {}) as Record<string, unknown>;
    const isMore = op?.op === 'place.save' && 'ref' in op && Object.keys(rest).length > 2;
    return [...before, way, ...(isMore ? [{ ...rest, ref: way.keep } as unknown as Op] : []), ...after];
  }
  return [...before, wayFor(op, way), ...ops.slice(i)];
}

/**
 * What is wrong with something itself. That another operation was stopped
 * which it builds on says nothing a person could act on, wherever the cause
 * is said as well.
 */
export function ownProblems(problems: readonly Problem[]): Problem[] {
  const own = problems.filter((problem) => problem.code !== 'needs_another');
  return own.some((problem) => problem.level === 'stop') ? own : [...problems];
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
