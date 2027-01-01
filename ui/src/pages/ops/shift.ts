/**
 * What a handover covers while it is being written, and what of it this
 * browser keeps.
 *
 * A shift begins where the last handover ended, so that nothing between two
 * of them is told by nobody, and it goes on until it is saved. Everything
 * else is a choice, and a choice is kept with the words: a look at an alert
 * must not move the beginning of a shift.
 */

import type { HandoverHead, SavedHandover } from '@/api/types/ops';
import { dayAndClock } from './moments';
import { PERIODS, periodChoice } from './ops';

const HOUR = 3_600_000;

/** Since the last handover: the first choice there is. */
export const LAST = 'last';
/** From one moment to another, as typed. */
export const EXACTLY = 'custom';

export interface Draft {
  notes: string;
  /** When a word of it was last typed. */
  typed_at: number | null;
  /** {@link LAST}, {@link EXACTLY} or one of the periods everybody has. */
  choice: string;
  /**
   * The beginning that was chosen. {@link LAST} asks for its own; with it this
   * is where the shift began when its first word was typed, and 0 before that.
   */
  since: number;
  /** `null`: it goes on until it is saved. */
  until: number | null;
  chosen_at: number;
}

export const freshDraft = (): Draft => ({
  notes: '',
  typed_at: null,
  choice: LAST,
  since: 0,
  until: null,
  chosen_at: 0,
});

const isTime = (value: unknown): value is number =>
  typeof value === 'number' && Number.isFinite(value);

export function isDraft(value: unknown): value is Draft {
  if (typeof value !== 'object' || value === null) return false;
  const draft = value as Record<string, unknown>;
  return (
    typeof draft.notes === 'string' &&
    (draft.typed_at === null || isTime(draft.typed_at)) &&
    typeof draft.choice === 'string' &&
    isTime(draft.since) &&
    (draft.until === null || isTime(draft.until)) &&
    isTime(draft.chosen_at)
  );
}

/** The draft with another period. The words stay. */
export function choose(draft: Draft, choice: string, now: number): Draft {
  const since =
    choice === LAST ? 0 : choice === EXACTLY ? draft.since : periodChoice(choice).since(now);
  return { ...draft, choice, since, until: null, chosen_at: now };
}

/**
 * How long "the last 8 hours" stay the ones that were chosen. The beginning
 * of a shift does not move while its handover is written, but yesterday's
 * last eight hours are not today's.
 */
const CHOICE_HOLDS_MS = 12 * HOUR;

/** Words this old were written on another shift. */
const FORGOTTEN_MS = 12 * HOUR;

/** They were typed that long ago and never saved. */
export function isForgotten(draft: Draft, now: number): boolean {
  return draft.typed_at !== null && now - draft.typed_at > FORGOTTEN_MS;
}

/** The draft with other words. `began` is where the shift on the page begins. */
export function written(draft: Draft, notes: string, began: number, now: number): Draft {
  const first = draft.choice === LAST && draft.notes === '';
  return { ...draft, notes, typed_at: now, ...(first ? { since: began } : {}) };
}

/**
 * Where the shift began when the first word was typed, if somebody else has
 * saved a handover since and it therefore begins later now. Either may be
 * right, so the person is asked: two people who write about the same night
 * want all of it, and whoever takes over wants what comes after.
 */
export function beganBefore(
  draft: Draft,
  last: HandoverHead | null | undefined,
  now: number,
): number | null {
  if (draft.choice !== LAST || draft.notes === '' || draft.since === 0 || !last) return null;
  return last.period.until > draft.since && !isForgotten(draft, now) ? draft.since : null;
}

/** The draft as it is when the page is opened again. */
export function reopened(draft: Draft, now: number): Draft {
  const rolls = draft.choice !== LAST && draft.choice !== EXACTLY;
  return rolls && now - draft.chosen_at >= CHOICE_HOLDS_MS
    ? choose(draft, draft.choice, now)
    : draft;
}

export interface Shift {
  since: number;
  until: number | null;
  /** The choice it comes from: {@link LAST} is none where there is no last one. */
  choice: string;
}

/**
 * The period a draft stands for. `last` is `undefined` while it is not known
 * whether there is a last handover; then neither is the period.
 */
export function shiftOf(
  draft: Draft,
  last: HandoverHead | null | undefined,
  opened: number,
): Shift | null {
  if (draft.choice !== LAST) {
    return { since: draft.since, until: draft.until, choice: draft.choice };
  }
  if (last === undefined) return null;
  if (last !== null) return { since: last.period.until, until: null, choice: LAST };
  const [first] = PERIODS;
  const choice = first?.id ?? EXACTLY;
  return { since: periodChoice(choice).since(opened), until: null, choice };
}

/** The choices, the first one naming the moment it means. */
export function choices(
  last: HandoverHead | null | undefined,
  now: number,
): { value: string; label: string }[] {
  return [
    ...(last
      ? [{ value: LAST, label: `Since the last handover (${dayAndClock(last.period.until, now)})` }]
      : []),
    ...PERIODS.map((period) => ({ value: period.id, label: period.label })),
    { value: EXACTLY, label: 'Exactly…' },
  ];
}

/** "Handover from Sara", also for one that was saved without a name. */
export function titleOf(handover: Pick<HandoverHead, 'author'>): string {
  return handover.author === '' ? 'Handover without a name' : `Handover from ${handover.author}`;
}

/**
 * Nobody has said that they took it over. An earlier version had no button
 * to say it with, so of what it saved nobody knows, and nobody is asked.
 */
export function isWaiting(saved: SavedHandover): boolean {
  return saved.taken_over === undefined && saved.data.happened !== undefined;
}
