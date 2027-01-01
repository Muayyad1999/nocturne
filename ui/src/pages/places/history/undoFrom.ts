/** *Undo everything from here on*: one step after the other, the last one first. */

import type { HistoryRow, KeptRow } from '@/api/types/places/history';
import { settled } from '../door/question';
import { takeBack } from '../door/takeBack';
import { apart } from '../shared/text';

export interface TakenBack {
  done: HistoryRow[];
  /** The one that could not be, and why; those before it were not tried. */
  stopped?: { row: HistoryRow; why: string };
}

/**
 * Those of the steps that are to be taken back, so that everything is as it
 * was before `from`. A step and the one that took it back are nothing
 * together; taking back the second would do the first again. So each row of
 * steps that took back one another counts by its last one, and only where an
 * odd number of them is not older than `from`.
 */
export function toTakeBack(rows: readonly HistoryRow[], from: number): HistoryRow[] {
  const byStep = new Map(rows.map((row) => [row.step, row]));
  const isInForce = (last: HistoryRow): boolean => {
    let count = 0;
    for (let row: HistoryRow | undefined = last; row && row.step >= from; ) {
      count += 1;
      row = row.undoes === undefined ? undefined : byStep.get(row.undoes);
    }
    return count % 2 === 1;
  };
  return rows.filter((row) => row.undone_by === undefined && isInForce(row)).sort((a, b) => b.step - a.step);
}

export async function undoFrom(rows: readonly HistoryRow[], onDone: (done: number) => void): Promise<TakenBack> {
  const done: HistoryRow[] = [];
  for (const row of rows) {
    if (!row.can_undo) return { done, stopped: { row, why: row.why_not ?? 'It cannot be taken back' } };
    const outcome = await takeBack(row.step, row.title);
    settled();
    if (outcome.is !== 'done') {
      const kept = outcome.is === 'failed' ? (outcome.error.details as { kept?: KeptRow[] } | undefined)?.kept : undefined;
      const why = kept?.[0]
        ? `${apart(kept[0].name)}: ${kept[0].why}`
        : outcome.is === 'failed'
          ? outcome.error.message
          : outcome.is === 'left'
            ? 'You left it as it is'
            : outcome.text;
      return { done, stopped: { row, why } };
    }
    done.push(row);
    onDone(done.length);
  }
  return { done };
}
