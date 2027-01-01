/**
 * Putting a conflict aside, in words. No React in here.
 *
 * Two things that cannot both be true stay that way when somebody knows about
 * it, so nothing here makes a conflict go away: it says until when nobody
 * wants to hear of it, who said so, and why. When somebody else turns up on
 * the address it is another conflict, and is back at once.
 */

import type { Conflict, Dismissed } from '@/api/types/ipam';
import { plural } from '@/lib/format';
import { formatDateTime, formatRelative } from '@/lib/time';

export interface AsideChoice {
  value: string;
  label: string;
  /** null = for good. */
  days: number | null;
}

export const ASIDE_CHOICES: readonly AsideChoice[] = [
  { value: '1', label: 'For a day', days: 1 },
  { value: '7', label: 'For a week', days: 7 },
  { value: '30', label: 'For 30 days', days: 30 },
  { value: 'good', label: 'For good', days: null },
];

/** What is chosen when nobody chooses: a week is over before anybody forgets why. */
export const ASIDE_DEFAULT = '7';

/** `Put aside until 2027-01-01 09:12 by Mara`. To the minute: nobody meant the second. */
export function asideText(aside: Dismissed): string {
  const until =
    aside.until === null ? 'for good' : `until ${formatDateTime(aside.until).slice(0, 16)}`;
  return `Put aside ${until}${aside.by ? ` by ${aside.by}` : ''}`;
}

/** The open ones, and those somebody has put aside. */
export function splitConflicts(conflicts: readonly Conflict[]): {
  open: Conflict[];
  aside: Conflict[];
} {
  return {
    open: conflicts.filter((conflict) => conflict.dismissed === undefined),
    aside: conflicts.filter((conflict) => conflict.dismissed !== undefined),
  };
}

/** How it goes back and forth, or null when it stands still. */
export function changesText(conflict: Conflict, now: number = Date.now()): string | null {
  if (!conflict.changes || conflict.last_change_at === undefined) return null;
  return `Changed hands ${plural(conflict.changes, 'time')} within a day, last ${formatRelative(conflict.last_change_at, now)}`;
}
