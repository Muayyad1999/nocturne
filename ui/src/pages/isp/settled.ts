/**
 * What somebody is typing, once they have stopped.
 *
 * A preview is worked out by the engine, so a description of twenty letters
 * would ask it twenty questions and show nineteen answers to half a word. A
 * choice made with one press is asked about at once: pass `ms` 0 for those.
 */

import { useEffect, useState } from 'react';

/**
 * `value` when it has stood still for `ms`, and null until then — never the
 * value from before, which would put last word's answer beside this one.
 */
export function useSettled<T>(value: T | null, ms: number): T | null {
  const key = JSON.stringify(value);
  const [settled, setSettled] = useState(key);
  useEffect(() => {
    if (ms <= 0) {
      setSettled(key);
      return;
    }
    const timer = setTimeout(() => setSettled(key), ms);
    return () => clearTimeout(timer);
  }, [key, ms]);
  return ms <= 0 || settled === key ? value : null;
}
