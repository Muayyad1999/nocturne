import { describe, expect, it } from 'vitest';
import type { Applied, AppliedOp, Op, Problem } from '@/api/types/places/door';
import { meaning, onlyReasons, wantReason, withoutStopped, withWayOut } from './answers';

const problem = (level: Problem['level'], code: Problem['code'] = 'not_found'): Problem => ({ level, code, text: code });
const applied = (ops: AppliedOp[]): Applied => ({ hash: '1', counts: { new: 0, changed: 0, same: 0, stopped: 0 }, ops });

describe('an answer to a list that was stopped', () => {
  it('holds wherever the same was typed, and never in a name or a note', () => {
    const ops: Op[] = [
      { op: 'cable.connect', a: 'SW-COER 5', b: ['SW-COER 5', 'SW-B2 1'] },
      { op: 'gear.save', name: 'SW-COER 5', notes: 'SW-COER 5', place: 'Closet 2A' },
      { op: 'gear.put', ref: 'SW-COER 5', place: 'Closet 2A' },
    ];
    expect(meaning(ops, 'SW-COER 5', 'port:x')).toEqual([
      { op: 'cable.connect', a: 'port:x', b: ['port:x', 'SW-B2 1'] },
      { op: 'gear.save', name: 'SW-COER 5', notes: 'SW-COER 5', place: 'Closet 2A' },
      { op: 'gear.put', ref: 'port:x', place: 'Closet 2A' },
    ]);
  });

  it('puts a way out in front of the operation it is for', () => {
    const ops: Op[] = [
      { op: 'place.remove', ref: 'place:a' },
      { op: 'place.remove', ref: 'place:b' },
    ];
    const way: Op = { op: 'place.move', ref: 'place:c', to: null };
    expect(withWayOut(ops, 1, way).map((op) => ('ref' in op ? op.ref : ''))).toEqual(['place:a', 'place:c', 'place:b']);
  });

  it('leaves out what cannot be done, and keeps the rest in order', () => {
    const ops: Op[] = ['a', 'b', 'c'].map((ref) => ({ op: 'place.remove', ref }));
    const look = applied([
      { i: 0, status: 'changed' },
      { i: 1, status: 'stopped', problems: [problem('stop')] },
      { i: 2, status: 'changed' },
    ]);
    expect(withoutStopped(ops, look)).toEqual([ops[0], ops[2]]);
  });

  it('asks for a reason only where a reason is all that is missing', () => {
    const reason: AppliedOp = { i: 0, status: 'stopped', problems: [problem('reason', 'keep_off'), problem('look')] };
    const both: AppliedOp = { i: 1, status: 'stopped', problems: [problem('reason', 'keep_off'), problem('stop')] };
    expect(onlyReasons(applied([reason, { i: 1, status: 'changed' }]))).toBe(true);
    expect(onlyReasons(applied([reason, both]))).toBe(false);
    expect(onlyReasons(applied([{ i: 0, status: 'changed', problems: [problem('look')] }]))).toBe(false);
    expect(wantReason(applied([reason, both]))).toEqual([0]);
  });
});
