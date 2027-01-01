/**
 * What was chosen and not saved, kept on this computer: a page closed by
 * mistake at the thirty-ninth switch must not cost thirty-eight.
 *
 * Names of things and places only, nothing that is a secret.
 */

import { readStored, removeStored, storageKey, writeStored } from '@/lib/storage';
import type { Choice } from '../pick/choice';
import { afterSaving, countOf, type Box, EMPTY_SHEET, type Sheet } from './sheet';

const KEY = storageKey('places.set');

interface Kept {
  v: 1;
  at: number;
  chosen: [string, Choice | null][];
  /** Not in what was left by an older version. */
  seen?: [string, Choice | null][];
  boxes: Box[];
}

const isText = (value: unknown): value is string => typeof value === 'string';

function isChoice(value: unknown): value is Choice | null {
  if (value === null) return true;
  if (typeof value !== 'object') return false;
  const choice = value as Partial<Record<string, unknown>>;
  if (choice.is === 'place') return isText(choice.ref);
  if (choice.is === 'nowhere') return isText(choice.nowhere);
  return (
    choice.is === 'new' &&
    (choice.under === null || isText(choice.under)) &&
    Array.isArray(choice.levels) &&
    choice.levels.length > 0 &&
    choice.levels.every((level: unknown) => {
      const { name, kind } = (level ?? {}) as { name?: unknown; kind?: unknown };
      return isText(name) && isText(kind);
    })
  );
}

const isChoices = (value: unknown) =>
  Array.isArray(value) && value.every((entry) => Array.isArray(entry) && isText(entry[0]) && isChoice(entry[1]));

function isKept(value: unknown): value is Kept {
  if (typeof value !== 'object' || value === null) return false;
  const kept = value as Partial<Kept>;
  return (
    kept.v === 1 &&
    typeof kept.at === 'number' &&
    isChoices(kept.chosen) &&
    (kept.seen === undefined || isChoices(kept.seen)) &&
    Array.isArray(kept.boxes) &&
    kept.boxes.every((box) => isText(box?.key) && isText(box.name) && isText(box.ports) && isText(box.on))
  );
}

/** Whether two sheets have the same waiting on them. */
export function sameDraft(one: Sheet, other: Sheet): boolean {
  const text = (sheet: Sheet) => JSON.stringify([[...sheet.chosen], sheet.boxes]);
  return one === other || text(one) === text(other);
}

type Tell = (before: Sheet, now: Sheet) => void;
const listeners = new Set<Tell>();

/**
 * Tells what another window did with the draft: there is one of it, for all
 * windows. One that went on showing what was saved next door would save it a
 * second time.
 */
export function onDraftElsewhere(tell: Tell): () => void {
  const sheetIn = (raw: string | null) => {
    try {
      const kept: unknown = JSON.parse(raw ?? 'null');
      return isKept(kept) ? sheetOf(kept) : EMPTY_SHEET;
    } catch {
      return EMPTY_SHEET;
    }
  };
  const onStorage = (event: StorageEvent) => {
    if (event.key === KEY) tell(sheetIn(event.oldValue), sheetIn(event.newValue));
  };
  window.addEventListener('storage', onStorage);
  listeners.add(tell);
  return () => {
    window.removeEventListener('storage', onStorage);
    listeners.delete(tell);
  };
}

/**
 * Takes what was written off the draft after its page was left, and off the
 * page of it that was opened meanwhile: that a window does not hear of its own
 * storage is why it is told here.
 */
export function takeOffDraft(saved: Sheet, written: ReadonlySet<string>): void {
  const before = readDraft()?.sheet ?? EMPTY_SHEET;
  const next = afterSaving(before, saved, written);
  keepDraft(next);
  for (const tell of listeners) tell(before, next);
}

export function keepDraft(sheet: Sheet, now: number = Date.now()): void {
  const there = readDraft();
  // Written again it would be news for every other window.
  if (sameDraft(there?.sheet ?? EMPTY_SHEET, sheet)) return;
  if (countOf(sheet) === 0) removeStored(KEY);
  else {
    const seen = [...sheet.seen].filter(([key]) => sheet.chosen.has(key));
    writeStored(KEY, { v: 1, at: now, chosen: [...sheet.chosen], seen, boxes: [...sheet.boxes] } satisfies Kept);
  }
}

/** What was left here, and when; nothing where nothing was. */
export function readDraft(): { sheet: Sheet; at: number } | null {
  const kept = readStored(KEY, isKept);
  if (!kept) return null;
  return { at: kept.at, sheet: sheetOf(kept) };
}

function sheetOf(kept: Kept): Sheet {
  const numbers = kept.boxes.map((box) => Number(box.key.slice('box:'.length)) || 0);
  return { ...EMPTY_SHEET, chosen: new Map(kept.chosen), seen: new Map(kept.seen), boxes: kept.boxes, counted: Math.max(0, ...numbers) };
}
