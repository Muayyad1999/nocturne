/**
 * What was chosen and not saved, kept on this computer: a page closed by
 * mistake at the thirty-ninth switch must not cost thirty-eight.
 *
 * Names of things and places only, nothing that is a secret.
 */

import { readStored, removeStored, storageKey, writeStored } from '@/lib/storage';
import type { Choice } from '../pick/choice';
import { countOf, type Box, EMPTY_SHEET, type Sheet } from './sheet';

const KEY = storageKey('places.set');

interface Kept {
  v: 1;
  at: number;
  chosen: [string, Choice | null][];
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

function isKept(value: unknown): value is Kept {
  if (typeof value !== 'object' || value === null) return false;
  const kept = value as Partial<Kept>;
  return (
    kept.v === 1 &&
    typeof kept.at === 'number' &&
    Array.isArray(kept.chosen) &&
    kept.chosen.every((entry) => Array.isArray(entry) && isText(entry[0]) && isChoice(entry[1])) &&
    Array.isArray(kept.boxes) &&
    kept.boxes.every((box) => isText(box?.key) && isText(box.name) && isText(box.ports) && isText(box.on))
  );
}

export function keepDraft(sheet: Sheet, now: number = Date.now()): void {
  if (countOf(sheet) === 0) removeStored(KEY);
  else writeStored(KEY, { v: 1, at: now, chosen: [...sheet.chosen], boxes: [...sheet.boxes] } satisfies Kept);
}

/** What was left here, and when; nothing where nothing was. */
export function readDraft(): { sheet: Sheet; at: number } | null {
  const kept = readStored(KEY, isKept);
  if (!kept) return null;
  const numbers = kept.boxes.map((box) => Number(box.key.slice('box:'.length)) || 0);
  return {
    at: kept.at,
    sheet: { ...EMPTY_SHEET, chosen: new Map(kept.chosen), boxes: kept.boxes, counted: Math.max(0, ...numbers) },
  };
}
