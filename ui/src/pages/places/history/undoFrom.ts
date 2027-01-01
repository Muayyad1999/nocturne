/** *Undo everything from here on*: one step after the other, the last one first. */

import type { HistoryRow, KeptRow, Undone } from '@/api/types/places/history';
import { write } from '../door/write';
import { apart } from '../shared/text';

export interface TakenBack {
  done: HistoryRow[];
  /** The one that could not be, and why; those before it were not tried. */
  stopped?: { row: HistoryRow; why: string };
}

/**
 * Those of the steps that are to be taken back: none that was already, nor
 * one that only took back another, for that other one is not in force either.
 */
export function toTakeBack(rows: readonly HistoryRow[], from: number): HistoryRow[] {
  return rows
    .filter((row) => row.step >= from && row.undone_by === undefined)
    .sort((a, b) => b.step - a.step);
}

export async function undoFrom(rows: readonly HistoryRow[], onDone: (done: number) => void): Promise<TakenBack> {
  const done: HistoryRow[] = [];
  for (const row of rows) {
    if (!row.can_undo) return { done, stopped: { row, why: row.why_not ?? 'It cannot be taken back' } };
    const outcome = await write<Undone>('places.undo', { step: row.step } as object);
    if (outcome.is !== 'done') {
      const kept = outcome.is === 'failed' ? (outcome.error.details as { kept?: KeptRow[] } | undefined)?.kept : undefined;
      const why = kept?.[0]
        ? `${apart(kept[0].name)}: ${kept[0].why}`
        : outcome.is === 'failed'
          ? outcome.error.message
          : outcome.is === 'left'
            ? 'It was left'
            : outcome.text;
      return { done, stopped: { row, why } };
    }
    done.push(row);
    onDone(done.length);
  }
  return { done };
}
