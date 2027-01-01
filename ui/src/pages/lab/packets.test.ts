import { describe, expect, it } from 'vitest';
import type { PacketEvent, PacketEventKind } from '@/api/types/lab';
import {
  cablesOf,
  carriesOn,
  deathOf,
  eventBySeq,
  EVERYTHING,
  filterFrom,
  follows,
  hopsOf,
  NOTHING_RECORDED,
  packetTime,
  placeOf,
  recorded,
  shown,
  stepFrom,
  summaryBeside,
  wayTo,
  withFilter,
  type Recording,
} from './packets';

const TOP = 2 ** 32;

function event(seq: number, more: Partial<PacketEvent> = {}): PacketEvent {
  return {
    seq: ((seq % TOP) + TOP) % TOP,
    pdu: 1,
    time: 0,
    kind: 'created',
    at: 1,
    protocol: 'ICMP',
    summary: '',
    layers: [],
    decision: '',
    interface: '',
    parent: 0,
    ...more,
  };
}

const run = (from: number, count: number) => Array.from({ length: count }, (_value, index) => event(from + index));
const with_ = (events: PacketEvent[], more: Partial<Recording> = {}): Recording =>
  recorded({ ...NOTHING_RECORDED, ...more }, events, { forgotten: 0 });

describe('a recording', () => {
  it('goes on across the wrap of its numbers', () => {
    const before = with_(run(TOP - 3, 3));
    expect(before.last).toBe(TOP - 1);
    const batch = run(TOP, 3);
    expect(batch.map((one) => one.seq)).toEqual([0, 1, 2]);
    expect(carriesOn(before, batch)).toBe(true);
    const after = recorded(before, batch, { forgotten: 0 });
    expect(after.events.map((one) => one.seq)).toEqual([TOP - 3, TOP - 2, TOP - 1, 0, 1, 2]);
    expect(after.last).toBe(2);
    // And what is looked up in it is found on both sides.
    expect(placeOf(after.events, TOP - 1)).toBe(2);
    expect(placeOf(after.events, 1)).toBe(4);
    expect(eventBySeq(after.events, 0)?.seq).toBe(0);
    expect(stepFrom(after.events, TOP - 1, 1)?.seq).toBe(0);
    expect(stepFrom(after.events, 0, -1)?.seq).toBe(TOP - 1);
  });

  it('compares numbers as the lab does', () => {
    expect(follows(0, TOP - 1)).toBe(true);
    expect(follows(TOP - 1, 0)).toBe(false);
    expect(follows(7, 7)).toBe(false);
    expect(follows(2 ** 31, 0)).toBe(false);
  });

  it('knows a hole from a batch that carries on, and from one it has already', () => {
    const recording = with_(run(1, 5));
    expect(carriesOn(recording, run(6, 2))).toBe(true);
    expect(carriesOn(recording, run(4, 4))).toBe(true);
    expect(carriesOn(recording, run(2, 2))).toBe(true);
    expect(carriesOn(recording, run(8, 2))).toBe(false);
  });

  it('takes nothing twice', () => {
    const recording = recorded(with_(run(1, 5)), run(3, 5), { forgotten: 0 });
    expect(recording.events.map((one) => one.seq)).toEqual([1, 2, 3, 4, 5, 6, 7]);
  });

  it('keeps as many as the lab does, the newest', () => {
    const recording = recorded(with_(run(1, 8)), run(9, 4), { forgotten: 2, capacity: 10 });
    expect(recording.events).toHaveLength(10);
    expect(recording.events[0]?.seq).toBe(3);
    expect(recording.forgotten).toBe(2);
  });
});

/** PC (1) → switch (2) → router (3), which drops or delivers it. */
function ping(end: PacketEventKind): PacketEvent[] {
  return [
    event(10, { trace: 5, pdu: 7, protocol: 'ARP', at: 1 }),
    event(11, { trace: 5, pdu: 8, at: 1 }),
    event(12, { trace: 5, pdu: 8, at: 2, kind: 'received', from: 1, link: 20, parent: 11 }),
    event(13, { trace: null, pdu: 99, protocol: 'STP', at: 9 }),
    event(14, { trace: 5, pdu: 8, at: 2, kind: 'forwarded', parent: 12 }),
    event(15, { trace: 5, pdu: 8, at: 3, kind: 'received', from: 2, link: 21, parent: 14 }),
    event(16, { trace: 5, pdu: 8, at: 3, kind: end, parent: 15 }),
    event(17, { trace: 5, pdu: 9, at: 3, parent: 16 }),
  ];
}

describe('the way of a packet', () => {
  it('is what the lab says it follows from, and nothing beside it', () => {
    const events = ping('delivered');
    const way = wayTo(events, events[6]!);
    expect(way.map((one) => one.seq)).toEqual([11, 12, 14, 15, 16]);
    expect(cablesOf(way)).toEqual([20, 21]);
  });

  it('begins later where the beginning is gone', () => {
    const events = ping('delivered').slice(3);
    expect(wayTo(events, events[3]!).map((one) => one.seq)).toEqual([14, 15, 16]);
  });

  it('counts the cables it crossed, and does not count what is not known', () => {
    expect(hopsOf(ping('delivered'), 5)).toBe(2);
    expect(hopsOf(ping('dropped'), 5)).toBeNull();
    expect(hopsOf(ping('delivered').slice(3), 5)).toBeNull();
  });
});

describe('what the list shows', () => {
  const events = ping('dropped');

  it('is narrowed by protocol, device, packet, test packet and what was dropped', () => {
    const seqs = (filter: object, device?: number) =>
      shown(events, { ...EVERYTHING, ...filter }, device).map((one) => one.seq);
    expect(seqs({})).toEqual(events.map((one) => one.seq));
    expect(seqs({ protocol: 'STP' })).toEqual([13]);
    expect(seqs({ device: 'SW' }, 2)).toEqual([12, 14]);
    expect(seqs({ pdu: 9 })).toEqual([17]);
    expect(seqs({ trace: 5, protocol: 'ICMP' })).toEqual([11, 12, 14, 15, 16, 17]);
    expect(seqs({ dropped: true })).toEqual([16]);
    // A device that is not in the lab any more: nothing, and not everything.
    expect(seqs({ device: 'gone' })).toEqual([]);
  });

  it('is in the address, beside whatever else is there', () => {
    const query = new URLSearchParams('mode=packets&panel=faults&trace=3');
    const filter = { ...EVERYTHING, device: 'AS1', pdu: 12, dropped: true };
    const next = withFilter(query, filter);
    expect(next.get('mode')).toBe('packets');
    expect(next.get('panel')).toBe('faults');
    expect(next.has('trace')).toBe(false);
    expect(filterFrom(next)).toEqual(filter);
    expect(filterFrom(new URLSearchParams('trace=x&packet=-1'))).toEqual(EVERYTHING);
  });

  it('is stepped through also from an event that it does not show', () => {
    const only = shown(events, { ...EVERYTHING, pdu: 8 }, undefined);
    expect(stepFrom(only, 13, 1)?.seq).toBe(14);
    expect(stepFrom(only, 13, -1)?.seq).toBe(12);
    expect(stepFrom(only, null, 1)?.seq).toBe(11);
    expect(stepFrom(only, null, -1)?.seq).toBe(16);
    expect(stepFrom(only, 16, 1)).toBeUndefined();
    expect(stepFrom([], null, 1)).toBeUndefined();
  });
});

it('a packet has a time to the millisecond', () => {
  expect(packetTime(727_204_999)).toBe('0:12:07.204');
});

it('a packet died where the lab says it did, and not where a copy of it was ignored', () => {
  const events = [
    event(1, { trace: 7, kind: 'dropped', at: 2, decision: 'The access list denies it.' }),
    event(2, { trace: 7, kind: 'dropped', at: 3, decision: 'The frame is not for this device.' }),
    event(3, { trace: 8, kind: 'dropped', at: 4, decision: 'The access list denies it.' }),
  ];
  const end = { trace_id: 7, ok: false, summary: 'Ping from PC1 to PC2 failed at DS1: The access list denies it.' };
  expect(deathOf(events, end)?.at).toBe(2);
  expect(deathOf(events, { ...end, summary: 'Ping from PC1 to PC2 failed: no answer.' })).toBeUndefined();
  expect(deathOf(events, { ...end, ok: true })).toBeUndefined();
});

it('a line does not name its protocol twice', () => {
  expect(summaryBeside({ protocol: 'ICMP', summary: 'ICMP echo request' })).toBe('echo request');
  expect(summaryBeside({ protocol: 'TCP', summary: 'SYN to port 80' })).toBe('SYN to port 80');
});
