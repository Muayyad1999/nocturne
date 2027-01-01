import { describe, expect, it } from 'vitest';
import type { Applied, AppliedOp, Op, Problem } from '@/api/types/places/door';
import { meaning, meantIn, onlyReasons, wantReason, withoutStopped, withWayOut } from './answers';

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
      { op: 'cable.connect', a: 'CORE 5', b: 'tmp:box1' },
    ];
    const way: Op = { op: 'cable.remove', ref: 'cable:old' };
    expect(withWayOut(ops, 1, way)).toEqual([ops[0], way, ops[1]]);
  });

  it('puts a way out that ends the record instead of the operation: nothing is removed twice', () => {
    const other: Op = { op: 'gear.put', ref: 'gear:x', place: 'place:b' };
    const lift: Op = { op: 'place.remove', ref: 'place:a', contents: 'lift' };
    expect(withWayOut([{ op: 'place.remove', ref: 'place:a' }, other], 0, lift)).toEqual([lift, other]);
    // "Out of service instead" leaves it in the lists; removed as well, it would be gone.
    const retire: Op = { op: 'gear.retire', ref: 'gear:a', cables: 'take_out' };
    expect(withWayOut([other, { op: 'gear.remove', ref: 'gear:a' }], 1, retire)).toEqual([other, retire]);
  });

  it('merges two places of one name, and keeps what else was typed for the one that stays', () => {
    const merge: Op = { op: 'place.merge', keep: 'place:a', drop: 'place:b' };
    expect(withWayOut([{ op: 'place.save', ref: 'place:b', rev: 4, name: 'Floor 1' }], 0, merge)).toEqual([merge]);
    expect(withWayOut([{ op: 'place.save', ref: 'place:b', rev: 4, name: 'Floor 1', number: '1.07' }], 0, merge)).toEqual([
      merge,
      { op: 'place.save', ref: 'place:a', number: '1.07' },
    ]);
  });

  it('names a new thing as the list does, not as the door called it while it only looked', () => {
    const connect: Op = { op: 'cable.connect', a: 'CORE 5', b: 'tmp:box1' };
    const way: Op = { op: 'cable.move_end', ref: 'cable:old', end: 'b', to: 'gear:only-while-looking' };
    expect(withWayOut([connect], 0, way)).toEqual([{ ...way, to: 'tmp:box1' }, connect]);
    const known: Op = { op: 'cable.connect', a: 'CORE 5', b: 'gear:there' };
    expect(withWayOut([known], 0, { ...way, to: 'gear:there' })).toEqual([{ ...way, to: 'gear:there' }, known]);
  });

  it('keeps the port that was typed behind a name nobody knew', () => {
    expect(meantIn('SW-COER Gi1/0/5', 'SW-COER', 'gear:core')).toBe('gear:core Gi1/0/5');
    expect(meantIn('SW-COER:5', 'SW-COER', 'gear:core')).toBe('gear:core 5');
    expect(meantIn(' SW-COER ', 'SW-COER', 'gear:core')).toBe('gear:core');
    expect(meantIn('SW-COERCE 5', 'SW-COER', 'gear:core')).toBeNull();
    // A port is the whole answer; of a range it is none.
    expect(meantIn('SW-CORE 5', '5', 'port:core|f|Gi1/0/5')).toBe('port:core|f|Gi1/0/5');
    expect(meantIn('SW-CORE 1-5', '5', 'port:core|f|Gi1/0/5')).toBeNull();
    const ops: Op[] = [
      { op: 'cable.connect', a: 'SW-CORE 5', b: 'tmp:a' },
      { op: 'cable.connect', a: 'SW-EDGE 5', b: 'tmp:b' },
    ];
    // Port 5 of another switch was not asked for.
    expect(meaning(ops, '5', 'port:core|f|Gi1/0/5', [0])).toEqual([{ ...ops[0], a: 'port:core|f|Gi1/0/5' }, ops[1]]);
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
