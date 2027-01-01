/**
 * What somebody is writing, kept in this browser until it has arrived.
 *
 * A handover is written over hours, between alerts. Looking at one of them,
 * a reload or a closed laptop must not cost a word of it, so every keystroke
 * goes to this browser's storage and is taken out again only when the engine
 * has answered that it has the text.
 */

import { useEffect, useEffectEvent, useRef, useState } from 'react';
import { readStored, removeStored, storageKey, writeStored } from '@/lib/storage';

export interface Kept<T> {
  value: T;
  /**
   * The browser did not take the last of it: its storage is full or switched
   * off. Then the words are on this page only, and it has to say so.
   */
  refused: boolean;
  /**
   * Shows it and keeps it. A function is given what is kept now, which is
   * what an "Undo" pressed a while later has to start from.
   */
  keep: (value: T | ((now: T) => T)) => void;
  /** It has arrived, or was thrown away: nothing is kept any more. */
  forget: () => void;
}

/** Everything in this window that shows the same kept thing. */
const showing = new Map<string, Set<() => void>>();

/**
 * A value that is kept under `name`. `fresh` is what there is when nothing
 * is kept.
 *
 * Wherever else it is shown, in this window or in another one of this
 * browser, it follows: otherwise the one that is saved second would take the
 * other's words away.
 */
export function useKept<T>(
  name: string,
  isValid: (value: unknown) => value is T,
  fresh: () => T,
): Kept<T> {
  const key = storageKey(name);
  const [value, setValue] = useState<T>(() => readStored(key, isValid) ?? fresh());
  const [refused, setRefused] = useState(false);
  const own = useRef<(() => void) | null>(null);
  // What is on this page when the browser stores nothing. Null as long as it does.
  const only = useRef<{ value: T } | null>(null);

  const readAgain = useEffectEvent(() => setValue(readStored(key, isValid) ?? fresh()));
  useEffect(() => {
    const again = () => readAgain();
    own.current = again;
    const all = showing.get(key) ?? new Set();
    showing.set(key, all);
    all.add(again);
    const elsewhere = (event: StorageEvent) => {
      if (event.key === null || event.key === key) again();
    };
    window.addEventListener('storage', elsewhere);
    return () => {
      all.delete(again);
      window.removeEventListener('storage', elsewhere);
    };
  }, [key]);

  const tellOthers = () => {
    for (const again of showing.get(key) ?? []) if (again !== own.current) again();
  };

  return {
    value,
    refused,
    keep: (change) => {
      const now = only.current ? only.current.value : (readStored(key, isValid) ?? value);
      const next = typeof change === 'function' ? (change as (now: T) => T)(now) : change;
      setValue(next);
      writeStored(key, next);
      // A full storage keeps what it had before, so it is not enough that
      // there is something.
      const stored = JSON.stringify(readStored(key, isValid)) === JSON.stringify(next);
      only.current = stored ? null : { value: next };
      setRefused(!stored);
      if (stored) tellOthers();
    },
    forget: () => {
      removeStored(key);
      only.current = null;
      setRefused(false);
      setValue(fresh());
      tellOthers();
    },
  };
}
