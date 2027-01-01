/**
 * A recording of what moves through a lab, as plain functions: how the pages
 * and batches of `labs.packets` are put together, what the list shows of them,
 * and the way a packet went.
 *
 * Nothing here works a way out. The simulator names, with every event, the
 * event it follows from (`parent`), the cable it crossed and the device it
 * came from; a way is those, one after the other, and where they are not kept
 * any more it begins later and says so.
 */

import type { LinkView, PacketEvent, PacketEventKind, TraceEnd } from '@/api/types/lab';

/**
 * Whether the simulator numbered `seq` after `mark`. Its numbers wrap after
 * 2³², so "after" means less than half the number space ahead, which is the
 * engine's own comparison (`follows` in `nocturne-lab/src/runtime.rs`).
 */
export function follows(seq: number, mark: number): boolean {
  const ahead = (seq - mark) >>> 0;
  return ahead !== 0 && ahead < 2 ** 31;
}

/** The number after `seq`. */
export function nextSeq(seq: number): number {
  return (seq + 1) >>> 0;
}

/** What has been recorded, as far as this page has it. */
export interface Recording {
  /** Oldest first, without a hole. */
  events: readonly PacketEvent[];
  /** The number of the last event known, kept or not. */
  last: number | null;
  /** How many the engine keeps, and so does this page. */
  capacity: number;
  /** How many had to go since the recording began, as the engine says. */
  forgotten: number;
  /** Every protocol seen so far, in alphabetical order. */
  protocols: readonly string[];
  /** How traces ended, by their id. */
  ends: ReadonlyMap<number, TraceEnd>;
}

export const NOTHING_RECORDED: Recording = {
  events: [],
  last: null,
  capacity: 20_000,
  forgotten: 0,
  protocols: [],
  ends: new Map(),
};

/** Whether `events` carry on exactly where the recording ends. */
export function carriesOn(recording: Recording, events: readonly PacketEvent[]): boolean {
  const first = events.find((event) => recording.last === null || follows(event.seq, recording.last));
  return first === undefined || recording.last === null || first.seq === nextSeq(recording.last);
}

/** The recording with what came after it. What it has already is not taken twice. */
export function recorded(
  recording: Recording,
  events: readonly PacketEvent[],
  more: { forgotten: number; capacity?: number },
): Recording {
  const { last } = recording;
  const fresh = last === null ? events : events.filter((event) => follows(event.seq, last));
  const capacity = more.capacity ?? recording.capacity;
  const forgotten = more.forgotten;
  const newest = fresh.at(-1);
  if (!newest) return { ...recording, capacity, forgotten };
  const all = recording.events.length === 0 ? [...fresh] : [...recording.events, ...fresh];
  const known = new Set(recording.protocols);
  for (const event of fresh) known.add(event.protocol);
  return {
    ...recording,
    events: all.length > capacity ? all.slice(all.length - capacity) : all,
    last: newest.seq,
    capacity,
    forgotten,
    protocols: known.size === recording.protocols.length ? recording.protocols : [...known].sort(),
  };
}

/** The recording, told how some traces ended. */
export function withEnds(recording: Recording, ends: readonly TraceEnd[]): Recording {
  if (ends.every((end) => recording.ends.has(end.trace_id))) return recording;
  const all = new Map(recording.ends);
  for (const end of ends) all.set(end.trace_id, end);
  return { ...recording, ends: all };
}

// ---------------------------------------------------------------- what is shown

export interface PacketFilter {
  protocol: string | null;
  /** The name of a device. */
  device: string | null;
  /** One packet, wherever it went. */
  pdu: number | null;
  /** One packet that was sent from here, with what it caused. */
  trace: number | null;
  dropped: boolean;
}

export const EVERYTHING: PacketFilter = {
  protocol: null,
  device: null,
  pdu: null,
  trace: null,
  dropped: false,
};

/** The filter as the address holds it. What makes no sense there is no filter. */
export function filterFrom(query: URLSearchParams): PacketFilter {
  const number = (name: string): number | null => {
    const text = query.get(name);
    return text !== null && /^\d+$/.test(text) ? Number(text) : null;
  };
  return {
    protocol: query.get('protocol') || null,
    device: query.get('device') || null,
    pdu: number('packet'),
    trace: number('trace'),
    dropped: query.get('dropped') === '1',
  };
}

const NAMES: readonly string[] = ['protocol', 'device', 'packet', 'trace', 'dropped'];

/** `query` with this filter in it, and everything else it holds left alone. */
export function withFilter(query: URLSearchParams, filter: PacketFilter): URLSearchParams {
  const next = new URLSearchParams(query);
  for (const name of NAMES) next.delete(name);
  if (filter.protocol !== null) next.set('protocol', filter.protocol);
  if (filter.device !== null) next.set('device', filter.device);
  if (filter.pdu !== null) next.set('packet', String(filter.pdu));
  if (filter.trace !== null) next.set('trace', String(filter.trace));
  if (filter.dropped) next.set('dropped', '1');
  return next;
}

export function isFiltered(filter: PacketFilter): boolean {
  return (
    filter.protocol !== null ||
    filter.device !== null ||
    filter.pdu !== null ||
    filter.trace !== null ||
    filter.dropped
  );
}

/** The events a filter lets through. `deviceId` is the id of the device it names. */
export function shown(
  events: readonly PacketEvent[],
  filter: PacketFilter,
  deviceId: number | undefined,
): readonly PacketEvent[] {
  if (!isFiltered(filter)) return events;
  return events.filter(
    (event) =>
      (filter.protocol === null || event.protocol === filter.protocol) &&
      (filter.device === null || event.at === deviceId) &&
      (filter.pdu === null || event.pdu === filter.pdu) &&
      (filter.trace === null || event.trace === filter.trace) &&
      (!filter.dropped || event.kind === 'dropped'),
  );
}

/**
 * Where the event numbered `seq` is in the list, or where it would be: the
 * index of the first one that is not before it. The list is in order of its
 * numbers, which wrap, so each is measured from the first.
 */
export function placeOf(events: readonly PacketEvent[], seq: number): number {
  const first = events[0];
  if (!first || follows(first.seq, seq)) return 0;
  const wanted = (seq - first.seq) >>> 0;
  let low = 0;
  let high = events.length;
  while (low < high) {
    const middle = (low + high) >>> 1;
    const event = events[middle];
    if (event && (event.seq - first.seq) >>> 0 < wanted) low = middle + 1;
    else high = middle;
  }
  return low;
}

/** The event with this number, when it is kept. */
export function eventBySeq(events: readonly PacketEvent[], seq: number): PacketEvent | undefined {
  const event = events[placeOf(events, seq)];
  return event?.seq === seq ? event : undefined;
}

/** The event one step on from `seq` in the list, either way; the first or last one without it. */
export function stepFrom(
  events: readonly PacketEvent[],
  seq: number | null,
  by: 1 | -1,
): PacketEvent | undefined {
  if (seq === null) return by === 1 ? events[0] : events.at(-1);
  const place = placeOf(events, seq);
  // An event that the list does not hold (it was filtered away) stands
  // between two that it does.
  const held = events[place]?.seq === seq;
  return events[by === 1 ? (held ? place + 1 : place) : place - 1];
}

// ------------------------------------------------------------------- the way

/**
 * How the packet got to this event: the events it followed from, the first one
 * first and this one last. It begins later where the older ones are gone.
 */
export function wayTo(events: readonly PacketEvent[], event: PacketEvent): PacketEvent[] {
  const way = [event];
  let at = event;
  // Every parent is before its child, so this ends.
  while (at.parent !== 0) {
    const parent = eventBySeq(events, at.parent);
    if (!parent || !follows(at.seq, parent.seq)) break;
    way.unshift(parent);
    at = parent;
  }
  return way;
}

/** The cables a way crossed, each once. */
export function cablesOf(way: readonly PacketEvent[]): number[] {
  return [...new Set(way.flatMap((event) => (event.link == null ? [] : [event.link])))];
}

/** How many cables the packet of a trace crossed to where it was sent, or null when that is not kept. */
export function hopsOf(events: readonly PacketEvent[], trace: number): number | null {
  const own = events.filter((event) => event.trace === trace);
  // ARP asks for the way first and is not what was sent.
  const sent = own.find((event) => event.kind === 'created' && event.protocol !== 'ARP');
  if (!sent) return null;
  const arrived = own.find((event) => event.kind === 'delivered' && event.pdu === sent.pdu);
  if (!arrived) return null;
  const way = wayTo(own, arrived);
  if (way[0]?.seq !== sent.seq) return null;
  return way.filter((event) => event.kind === 'received').length;
}

/** What is drawn of one event: the device it happens at, and the cable it came over. */
export interface Hop {
  seq: number;
  at: number;
  kind: PacketEventKind;
  /** The cable the packet has just crossed, from the device `from`. */
  crossing: { link: number; from: number } | null;
}

export function hopOf(event: PacketEvent): Hop {
  return {
    seq: event.seq,
    at: event.at,
    kind: event.kind,
    crossing:
      event.link != null && event.from != null ? { link: event.link, from: event.from } : null,
  };
}

/** Which end of a cable a packet set out from. */
export function setsOutFrom(link: Pick<LinkView, 'a'>, from: number): 'a' | 'b' {
  return link.a === from ? 'a' : 'b';
}

// ------------------------------------------------------------------ the words

export const KIND_WORD: Record<PacketEventKind, string> = {
  created: 'Sent',
  forwarded: 'Passed on',
  received: 'Came in',
  delivered: 'Arrived',
  dropped: 'Dropped',
};

/** What an event is about, without the protocol that the line names already. */
export function summaryBeside(event: Pick<PacketEvent, 'protocol' | 'summary'>): string {
  const { protocol, summary } = event;
  return summary.startsWith(`${protocol} `) ? summary.slice(protocol.length + 1) : summary;
}

/**
 * Where the packet of a trace died: the event whose decision is the one the
 * lab gives as the reason. Others of the trace may be dropped as well, a copy
 * that a switch sent to everybody for one, and say nothing of the packet.
 */
export function deathOf(events: readonly PacketEvent[], end: TraceEnd): PacketEvent | undefined {
  if (end.ok) return undefined;
  return events.findLast(
    (event) =>
      event.trace === end.trace_id &&
      event.kind === 'dropped' &&
      event.decision !== '' &&
      end.summary.includes(event.decision),
  );
}

/** Simulated microseconds to the millisecond: `0:12:07.204`. */
export function packetTime(microseconds: number): string {
  const total = Math.max(0, Math.floor(microseconds / 1000));
  const pad = (value: number, digits = 2) => String(value).padStart(digits, '0');
  const seconds = Math.floor(total / 1000);
  return `${Math.floor(seconds / 3600)}:${pad(Math.floor((seconds % 3600) / 60))}:${pad(seconds % 60)}.${pad(total % 1000, 3)}`;
}

/** How long one step takes while the packets are played, by the chosen speed. */
export const STEP_MS = 700;
export const PLAY_SPEEDS = [0.5, 1, 2, 4] as const;
