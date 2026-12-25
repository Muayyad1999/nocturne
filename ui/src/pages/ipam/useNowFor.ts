import { relativeRefreshInterval } from '@/lib/time';
import { useNow } from '@/lib/useNow';

/**
 * The clock for a sentence about `at` ("read 7s ago"), ticking as often as
 * the sentence can change.
 *
 * `useNow` rounds down to its interval, so a slow clock is up to a minute
 * behind, and a table read just now was read "in 31s". For the same reason a
 * server that is a little ahead of this computer never read anything in the
 * future.
 */
export function useNowFor(at: number | null | undefined): number {
  const now = useNow(at == null ? 60_000 : relativeRefreshInterval(at, Date.now()));
  return at == null ? now : Math.max(now, at);
}
