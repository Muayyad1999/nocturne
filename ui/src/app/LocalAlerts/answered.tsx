/**
 * Two people who reach for one alert see each other
 * (`docs/dev/spec-local-alerts.md`, "What the screen shows"). A screen sends
 * with an acknowledgement what it showed of the alert (`alerts.ack {seen}`);
 * when somebody else's stands by then, the engine refuses with whose it is,
 * and the person decides whether theirs goes on top.
 */

import type { Alert, AlertAckParams, AlertAckStands } from '@/api/types/monitor';
import { confirm } from '@/design/Dialog';
import { formatDate, formatTime } from '@/lib/time';
import { useNow } from '@/lib/useNow';
import { onThisClock, readFiringAgain } from './reach';

/** What `alerts.ack` takes of a name and of a note, in characters. */
export const AUTHOR_MAX = 64;
export const NOTE_MAX = 2_000;

/** A name as `alerts.ack` takes it. Operations keeps one of any length, and the alert must not wait for a shorter one. */
export function fittingAuthor(name: string): string {
  return [...name.trim()].slice(0, AUTHOR_MAX).join('').trim();
}

const text = (value: unknown): string => (typeof value === 'string' ? value.trim() : '');

/** Whose acknowledgement an error says stands, or null for any other error. A refusal that does not say when is none. */
export function standsFirst(error: unknown): AlertAckStands | null {
  const { code, details } = (error ?? {}) as { code?: unknown; details?: unknown };
  if (code !== 'conflict') return null;
  const { by, at, note } = (details ?? {}) as Record<keyof AlertAckStands, unknown>;
  return typeof at === 'number' ? { by: text(by) || null, at, note: text(note) || null } : null;
}

/** The acknowledgement an alert has, or null. */
export function acknowledgementOf(alert: Pick<Alert, 'state' | 'acked_at' | 'acked_by' | 'ack_note'> | undefined): AlertAckStands | null {
  if (alert?.state !== 'acknowledged' || alert.acked_at === null) return null;
  return { by: text(alert.acked_by) || null, at: alert.acked_at, note: text(alert.ack_note) || null };
}

/** "just now", "3 seconds ago", "12 minutes ago"; beyond an hour "at 14:30", with its day when that is not today. Both on this computer's clock. */
export function whenWords(at: number, now: number): string {
  const seconds = Math.floor((now - at) / 1000);
  const ago = (count: number, unit: string) => `${count} ${unit}${count === 1 ? '' : 's'} ago`;
  if (seconds < 1) return 'just now';
  if (seconds < 60) return ago(seconds, 'second');
  if (seconds < 3600) return ago(Math.floor(seconds / 60), 'minute');
  const day = formatDate(at);
  return `at ${formatTime(at).slice(0, 5)}${day === formatDate(now) ? '' : ` on ${day}`}`;
}

/** 'Sara acknowledged this 3 seconds ago: “on my way”.' */
export function standsWords({ by, at, note }: AlertAckStands, now: number): string {
  return `${by ?? 'Somebody'} acknowledged this ${whenWords(onThisClock(at), now)}${note ? `: “${note}”` : ''}.`;
}

/** The same, kept true while it is looked at. */
export function Stands({ first }: { first: AlertAckStands }) {
  useNow(1_000);
  return <>{standsWords(first, Date.now())}</>;
}

/**
 * Acknowledges an alert for a page that shows it as `alert`. When somebody
 * else's stands by then, says whose and asks; a third may come while it is
 * being read, and is said the same way. Answers null when the person left
 * theirs out, and rejects with any other error.
 */
export async function acknowledgeAsSeen(
  send: (params: AlertAckParams) => Promise<Alert>,
  alert: Pick<Alert, 'id' | 'acked_at'>,
  { note, author }: { note?: string; author: string },
): Promise<Alert | null> {
  const who = fittingAuthor(author);
  let seen: NonNullable<AlertAckParams['seen']> | null = alert.acked_at === null ? null : { at: alert.acked_at };
  for (;;) {
    try {
      return await send({ id: alert.id, ...(note ? { note } : {}), ...(who ? { author: who } : {}), seen });
    } catch (error) {
      const first = standsFirst(error);
      if (!first) throw error;
      // It rings no more, whatever this screen has heard.
      readFiringAgain();
      const onTop = await confirm({
        title: 'Already acknowledged',
        description: <Stands first={first} />,
        confirmLabel: 'Put mine on top',
        cancelLabel: 'Close',
        unexpected: true,
      });
      if (!onTop) return null;
      seen = { at: first.at };
    }
  }
}
