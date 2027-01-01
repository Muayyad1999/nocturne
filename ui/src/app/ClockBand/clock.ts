import { useQueryClient } from '@tanstack/react-query';
import { useEffect } from 'react';
import { rpcQueryKey, useRpc } from '@/api/hooks';
import type { ClockStatus } from '@/api/types/core';
import { setAppShift } from '@/lib/appTime';

/** While the clock is in doubt it may be set right, or wrong in another way, at any moment. */
const IN_DOUBT_MS = 60_000;
/**
 * Otherwise this is only about how much longer old records are kept. The day
 * somebody confirms has to be what the computer says at that moment, give or
 * take an hour, so a page that is open for a day must not show this morning's.
 */
const BELIEVED_MS = 10 * 60_000;

/** What the engine makes of its computer's clock, for the whole interface. */
export function useClock() {
  const queryClient = useQueryClient();
  const last = queryClient.getQueryData<ClockStatus>(rpcQueryKey('clock.status'));
  return useRpc<ClockStatus>('clock.status', undefined, {
    invalidateOn: ['clock.changed'],
    refetchInterval: last?.doubt ? IN_DOUBT_MS : BELIEVED_MS,
  });
}

/**
 * Whether nobody knows for sure what day it is. A form for a paper (a plan
 * sold, an invoice) then fills in no "today" of its own: the engine wants the
 * day typed, and a day that was filled in would pass for one.
 */
export function useDayInDoubt(): boolean {
  return Boolean(useClock().data?.doubt);
}

/** Puts every screen on the engine's count for as long as the clock is in doubt. Once, in the shell. */
export function useFollowEngineTime(status: ClockStatus | undefined, receivedAt: number): void {
  const counted = status?.doubt ? status.counted : null;
  useEffect(() => {
    // Nothing is counted on a new installation whose clock is surely wrong:
    // the engine stamps with that clock, and so does the browser beside it.
    setAppShift(counted === null ? 0 : counted - receivedAt);
  }, [counted, receivedAt]);
  useEffect(() => () => setAppShift(0), []);
}

const DAY = new Intl.DateTimeFormat('en-GB', { day: 'numeric', month: 'long', year: 'numeric' });

/** `14 February 2036`: read by somebody who is asked whether it is true. */
export function longDay(at: number): string {
  return DAY.format(at);
}
