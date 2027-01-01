/**
 * What this screen remembers about the alerts that ring here: which slot it
 * has played, how often it rang, and what a person silenced or dismissed
 * (`docs/dev/spec-local-alerts.md`, "One tab plays", "Quiet hours, mute,
 * silence here").
 *
 * It is kept in `localStorage`, which the tabs of a browser share, so a tab
 * that takes over does not play again what another tab played, and a reload
 * does not either. A browser may refuse to keep anything (site data blocked,
 * no room left), and a screen that forgot what it has just played would play
 * it again two seconds later, and again: so what the browser will not keep,
 * the page remembers itself (`lastingMemory`), until it is closed.
 */

import type { Heard } from './schedule';

export const HEARD_KEY = 'nocturne.screen.heard';
export const SILENCED_KEY = 'nocturne.screen.silenced';

/** The part of `Storage` this uses. */
export type Memory = Pick<Storage, 'getItem' | 'setItem'>;

/**
 * `storage`, except that a value it will not keep (or cannot be asked for) is
 * remembered here instead, and answered from here until the browser keeps one
 * again. It never throws.
 */
export function lastingMemory(storage: Storage | undefined): Memory {
  const own = new Map<string, string>();
  return {
    getItem(key) {
      const kept = own.get(key);
      if (kept !== undefined) return kept;
      try {
        return storage?.getItem(key) ?? null;
      } catch {
        return null;
      }
    },
    setItem(key, value) {
      own.set(key, value);
      try {
        if (!storage) return;
        storage.setItem(key, value);
        own.delete(key);
      } catch {
        // No room left, or nothing is kept for this page: it stays here.
      }
    },
  };
}

const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null && !Array.isArray(value);

function readJson(memory: Memory, key: string): Record<string, unknown> {
  try {
    const value: unknown = JSON.parse(memory.getItem(key) ?? 'null');
    return isRecord(value) ? value : {};
  } catch {
    // A hand edit, or another program's value: nothing is remembered.
    return {};
  }
}

// -------------------------------------------------------------------- heard

/** Alert id → what this screen has done about it. */
export type HeardMap = Record<string, Heard>;

export function readHeard(memory: Memory): HeardMap {
  const heard: HeardMap = {};
  for (const [id, value] of Object.entries(readJson(memory, HEARD_KEY))) {
    if (!isRecord(value)) continue;
    // One without `of` was kept by an earlier version, and is not read.
    const { of, slot, rang, at } = value;
    if (!(of === null || typeof of === 'number') || typeof slot !== 'number' || typeof rang !== 'number' || !(at === null || typeof at === 'number')) continue;
    heard[id] = { of, slot, rang, at };
  }
  return heard;
}

/** A slot this screen is done with. */
export interface DoneSlot {
  id: string;
  slot: number;
  /** The notice it belongs to (`Heard.of`). */
  of: number | null;
}

/** Whether an alert is over, so that nothing about it need be remembered. */
export type Forget = (alertId: string) => boolean;

/**
 * Records that this screen is done with `slots` — `played` if they sounded at
 * `at`, otherwise passed in silence.
 *
 * All of them in one write: a site that loses its uplink raises hundreds of
 * alerts at once, and every write wakes every other tab of the browser. Read
 * and written in one go, so what another tab recorded in the meantime is
 * kept; only what `forget` names is dropped, so that a wall screen left open
 * for a year does not carry every alert of the year with it. What is known of
 * an earlier notice of the same alert is replaced: it starts from nothing.
 */
export function recordHeard(memory: Memory, slots: readonly DoneSlot[], played: boolean, at: number, forget: Forget = () => false): void {
  if (slots.length === 0) return;
  const heard = readHeard(memory);
  for (const id of Object.keys(heard)) if (forget(id)) delete heard[id];
  for (const { id, slot, of } of slots) {
    const before = heard[id]?.of === of ? heard[id] : undefined;
    heard[id] = {
      of,
      slot: Math.max(before?.slot ?? -1, slot),
      rang: (before?.rang ?? 0) + (played ? 1 : 0),
      at: played ? at : (before?.at ?? null),
    };
  }
  memory.setItem(HEARD_KEY, JSON.stringify(heard));
}

/** Replaces what is remembered about some alerts (`schedule.ts`, `settleHeard`). */
export function rewriteHeard(memory: Memory, changes: HeardMap): void {
  if (Object.keys(changes).length === 0) return;
  memory.setItem(HEARD_KEY, JSON.stringify({ ...readHeard(memory), ...changes }));
}

/** Forgets alerts that are no longer firing. */
export function pruneHeard(memory: Memory, firing: ReadonlySet<string>): void {
  const heard = readHeard(memory);
  const kept = Object.entries(heard).filter(([id]) => firing.has(id));
  if (kept.length !== Object.keys(heard).length) memory.setItem(HEARD_KEY, JSON.stringify(Object.fromEntries(kept)));
}

// ----------------------------------------------------------------- silenced

/** `silenced`: its repeats stop here; `dismissed`: it also left this screen's strip. Until it resolves. */
export type SilenceMark = 'silenced' | 'dismissed';

export type SilenceMap = Record<string, SilenceMark>;

export function readSilenced(memory: Memory): SilenceMap {
  const marks: SilenceMap = {};
  for (const [id, value] of Object.entries(readJson(memory, SILENCED_KEY))) {
    if (value === 'silenced' || value === 'dismissed') marks[id] = value;
  }
  return marks;
}

/**
 * Marks an alert silenced or dismissed here. A mark is not taken away when
 * its alert resolves: every tab reads it once more then, to know that the end
 * of this one is not to be heard either. It goes with a later write, or when
 * a tab reads the alerts again (`pruneSilenced`).
 */
export function markSilenced(memory: Memory, id: string, mark: SilenceMark, forget: Forget = () => false): void {
  const marks = readSilenced(memory);
  for (const other of Object.keys(marks)) if (forget(other)) delete marks[other];
  marks[id] = mark;
  memory.setItem(SILENCED_KEY, JSON.stringify(marks));
}

/** Forgets the marks of alerts that are no longer firing. */
export function pruneSilenced(memory: Memory, firing: ReadonlySet<string>): void {
  const marks = readSilenced(memory);
  const kept = Object.entries(marks).filter(([id]) => firing.has(id));
  if (kept.length !== Object.keys(marks).length) memory.setItem(SILENCED_KEY, JSON.stringify(Object.fromEntries(kept)));
}
