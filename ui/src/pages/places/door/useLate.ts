import { useLayoutEffect, useRef } from 'react';

/**
 * For a form whose write failed and is still open when *Try again* in the
 * message succeeds: it is closed then, as it would have been the first time.
 * Not where something was typed in the meantime: that is not saved, and stays.
 *
 * Call what this answers when writing begins, and hand on its answer as `late`.
 */
export function useLate(typed: unknown, done: () => void): () => () => void {
  const now = useRef<{ typed: string; done: () => void } | null>(null);
  useLayoutEffect(() => {
    now.current = { typed: JSON.stringify(typed), done };
    return () => {
      now.current = null;
    };
  });
  return () => {
    const sent = now.current?.typed;
    return () => {
      if (now.current && now.current.typed === sent) now.current.done();
    };
  };
}
