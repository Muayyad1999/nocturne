/**
 * A list that does not move under the pointer.
 *
 * What is in it is renewed in place. What arrives while somebody points at it
 * or moves in it waits, and is counted ("3 new") until it is asked for or
 * nobody is there any more.
 */

import { useEffect, useRef, useState, type FocusEvent, type PointerEvent } from 'react';
import { create } from 'zustand';

/**
 * How often this window wrote something and read it again. What one did
 * oneself is no surprise: it is shown at once, wherever the pointer is.
 */
export const useOwnWrites = create<{ count: number }>(() => ({ count: 0 }));
export const wroteMyself = () => useOwnWrites.setState(({ count }) => ({ count: count + 1 }));

/** The rows to show now, in the order they were shown before. */
export function hold<T>(
  order: readonly string[] | null,
  rows: readonly T[],
  keyOf: (row: T) => string,
): { rows: readonly T[]; waiting: number } {
  if (!order) return { rows, waiting: 0 };
  const now = new Map(rows.map((row) => [keyOf(row), row]));
  const known = new Set(order);
  const waiting = rows.filter((row) => !known.has(keyOf(row))).length;
  // What is gone goes: a row of something that is no more is a trap.
  const kept = order.map((key) => now.get(key)).filter((row) => row !== undefined);
  return { rows: kept, waiting };
}

export interface Held<T> {
  rows: readonly T[];
  /** How many arrived and wait. */
  waiting: number;
  show: () => void;
  /** For the element the list is in. */
  busy: {
    onPointerEnter: (event: PointerEvent) => void;
    onPointerLeave: () => void;
    onFocus: () => void;
    onBlur: (event: FocusEvent<HTMLElement>) => void;
  };
}

/**
 * `asked` is what the list was asked for (search, filter, sort): when that
 * changes the person changed it, and everything is shown at once.
 */
export function useHeld<T>(rows: readonly T[], keyOf: (row: T) => string, asked: string): Held<T> {
  const why = `${useOwnWrites((state) => state.count)} ${asked}`;
  const [pointed, setPointed] = useState(false);
  const [focused, setFocused] = useState(false);
  const [held, setHeld] = useState<{ why: string; order: readonly string[] | null }>({ why, order: null });
  const isBusy = pointed || focused;

  const order = held.why === why && isBusy ? held.order : null;
  const shown = hold(order, rows, keyOf);

  // The order in which the rows were last shown freely is the one to keep.
  const keys = shown.rows.map(keyOf);
  const last = useRef('');
  const text = `${why}\n${keys.join('\n')}`;
  useEffect(() => {
    if (last.current === text) return;
    last.current = text;
    if (order === null) setHeld({ why, order: keys });
  });

  return {
    ...shown,
    show: () => setHeld({ why, order: null }),
    busy: {
      // A finger points only while it presses; it holds nothing back.
      onPointerEnter: (event) => setPointed(event.pointerType === 'mouse'),
      onPointerLeave: () => setPointed(false),
      onFocus: () => setFocused(true),
      onBlur: (event) => {
        if (!event.currentTarget.contains(event.relatedTarget)) setFocused(false);
      },
    },
  };
}
