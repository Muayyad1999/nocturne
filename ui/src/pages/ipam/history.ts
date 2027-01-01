/**
 * Who had an address and when, in words. No React in here.
 *
 * Tables are read now and then, and a sentence that forgets it lies:
 *
 * 1. **A holder is gone at some time between two readings.** `last_seen` is
 *    the last reading that had them and `until` the first that did not. The
 *    list gives both, because "until 04:32" would claim that they left then.
 * 2. **"Gone" and "nobody has looked since" are different.** Both have a last
 *    reading; only the first has an `until`.
 * 3. **"Nobody had it" and "nobody was looking" are different**, and the
 *    engine tells them apart for any moment one asks about
 *    ({@link momentWords}).
 */

import type { AddressHistory, Holder, Moment, MomentState, Port, SeenBy } from '@/api/types/ipam';
import type { StatusTone } from '@/design/tone';
import { formatCount, plural } from '@/lib/format';
import { formatDate, formatDateTime, formatRelative, formatTime } from '@/lib/time';

// ---------------------------------------------------------------- the holder

/** What `shared_by` says where no redundancy protocol shares it. */
const CLUSTER = 'cluster';

/** Nothing has a name for it: then its maker is its title. */
export function titledByMaker(holder: Holder): boolean {
  return !holder.name && !holder.shared_by && holder.vendor !== null;
}

/** Who it is, as far as anything knows. */
export function holderTitle(holder: Holder): string {
  if (holder.name) return holder.name;
  if (holder.shared_by === CLUSTER) return 'Shared by the machines of a cluster';
  if (holder.shared_by) return `Shared by ${holder.shared_by} routers`;
  if (holder.vendor) return `A device by ${holder.vendor}`;
  return 'A device nobody has named';
}

/**
 * What the MAC says about its maker. Half of all phones make theirs up, and in
 * a lab every MAC is made up: "maker unknown" would send somebody looking.
 */
export function makerText(holder: Holder, inLab: boolean): string {
  if (holder.shared_by === CLUSTER) return 'the MAC of a group';
  if (holder.shared_by) return `the virtual MAC of ${holder.shared_by}`;
  if (holder.vendor) return holder.vendor;
  if (holder.private_mac) return inLab ? 'made up by the lab' : 'made up by the device, as phones do';
  return 'maker unknown';
}

/**
 * Where it is plugged in, in two halves with the switch between them, so that
 * the switch can be a link. A MAC on an uplink is somewhere behind that port,
 * and saying "on" would send somebody to the wrong cable.
 */
export function portWords(port: Port): { before: string; after: string } {
  const vlan = port.vlan === undefined ? '' : `, VLAN ${port.vlan}`;
  return {
    before: port.kind === 'access' ? 'plugged into' : 'somewhere behind',
    after: `${port.interface}${vlan}`,
  };
}

/** `2026-12-24 04:32:09 to 06:10:00`: the day once when it is the same. */
export function spanText(from: number, to: number): string {
  if (from === to) return formatDateTime(from);
  const same = formatDate(from) === formatDate(to);
  return `${formatDateTime(from)} to ${same ? formatTime(to) : formatDateTime(to)}`;
}

/** From when until when, as the readings had it. */
export function stayText(holder: Holder): string {
  if (holder.current) return `since ${formatDateTime(holder.first_seen)}`;
  const span = spanText(holder.first_seen, holder.last_seen);
  return holder.first_seen === holder.last_seen ? `at ${span}, in one reading` : span;
}

/** What is known about the end of it. */
export function endText(holder: Holder, now: number = Date.now()): string {
  if (holder.current) return `there at the last reading, ${formatRelative(holder.last_seen, now)}`;
  if (holder.until === null) return 'nobody has looked since';
  return `gone at the reading of ${formatDateTime(holder.until)}`;
}

/**
 * Who has it now, or why there is nobody to name. In a dispute those are the
 * two it is about, whoever of them the last reading happened to show.
 */
export function holdersNow(
  history: AddressHistory,
  disputed: readonly Holder[],
): { holders: Holder[]; nobody: string | null } {
  const holders =
    disputed.length > 0 ? [...disputed] : history.holders.filter((holder) => holder.current);
  if (holders.length > 0) return { holders, nobody: null };
  const last = history.holders[0];
  if (history.kept_since === null) return { holders, nobody: NEVER_READ };
  if (last !== undefined && last.until === null) {
    return {
      holders,
      nobody: `Nobody has looked since ${formatDateTime(last.last_seen)}. It was ${holderTitle(last)} then.`,
    };
  }
  return { holders, nobody: 'Nobody, at the last reading.' };
}

const NEVER_READ = 'Nobody can say: no table that would show this address has ever been read.';

/** Where it was seen: `in the table of DS1 (Vlan10)`, `configured on DS1 (Vlan10)`. */
export function seenByText(seen: SeenBy): string {
  const where = seen.interface ? `${seen.device} (${seen.interface})` : seen.device;
  return seen.kind === 'interface' ? `configured on ${where}` : `in the table of ${where}`;
}

// ---------------------------------------------------------------- the moment

export interface MomentWords {
  title: string;
  tone: StatusTone;
}

const MOMENT_WORDS: Record<MomentState, MomentWords> = {
  held: { title: 'It was in use', tone: 'ok' },
  changing: { title: 'It changed around then', tone: 'info' },
  nobody: { title: 'Nobody had it', tone: 'idle' },
  nobody_looking: { title: 'Nobody was looking then', tone: 'warn' },
  not_kept: { title: 'That is not kept', tone: 'warn' },
};

export function momentWords(moment: Moment): MomentWords {
  return MOMENT_WORDS[moment.state];
}

/** The readings on both sides of a time nobody read anything. */
export function gapText(moment: Moment): string | null {
  const { read_before: before, read_after: after } = moment;
  if (before !== null && after !== null) {
    return `Read at ${formatDateTime(before)} and then not until ${formatDateTime(after)}.`;
  }
  if (before !== null) return `Last read before that at ${formatDateTime(before)}.`;
  if (after !== null) return `First read after that at ${formatDateTime(after)}.`;
  return null;
}

/** `<input type="datetime-local">` holds the wall clock of this computer. */
export function toLocalInput(at: number): string {
  return `${formatDate(at)}T${formatTime(at).slice(0, 5)}`;
}

/** The instant somebody typed, or null while it is not a whole one. */
export function fromLocalInput(text: string): number | null {
  const at = new Date(text).getTime();
  return text !== '' && Number.isFinite(at) ? at : null;
}

// ------------------------------------------------------------------ the list

/** How far back the list can go, and why no further. */
export function keptText(history: AddressHistory): string {
  if (history.kept_since === null) return NEVER_READ;
  return `Kept since ${formatDate(history.kept_since)}, and for ${plural(history.keep_days, 'day')}.`;
}

/**
 * Who is missing from the list, or null when nobody is. Without it, a list
 * that ends says "nobody else" about a phone that was here last month.
 */
export function struckOffText(history: AddressHistory): string | null {
  if (history.kept_since === null || history.private_kept_since === null) return null;
  if (history.private_kept_since <= history.kept_since) return null;
  return `Devices that make up their own MAC, as phones do, are kept for ${plural(history.keep_private_days, 'day')} when they were here for less than a day.`;
}

/** Those who had it and have it no more, newest first. */
export function holdersBefore(history: AddressHistory): Holder[] {
  return history.holders.filter((holder) => !holder.current);
}

/** What an older version knew: that it was in use, and not by whom. */
export function beforeText(before: NonNullable<AddressHistory['before']>): string {
  const span = before.from === before.to ? `at ${formatDateTime(before.from)}` : `from ${spanText(before.from, before.to)}`;
  return `In use ${span} in the table of ${before.device}. By whom was not kept then.`;
}

/** Why the list is shorter than what is known, or null when it is not. */
export function cutText(history: AddressHistory): string | null {
  const shown = history.holders.length;
  if (shown >= history.total) return null;
  return `The newest ${formatCount(shown)} of ${plural(history.total, 'holder')}.`;
}

/** Whose table shows the address, and how often it was read. */
export function readByText(history: AddressHistory, now: number = Date.now()): string[] {
  return history.read_by.map(
    (reader) =>
      `${reader.device}: read ${plural(reader.readings, 'time')} since ${formatDate(reader.first)}, last ${formatRelative(reader.last, now)}`,
  );
}
