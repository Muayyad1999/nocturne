/**
 * This screen's own choices, kept in `localStorage` under `nocturne.screen`.
 *
 * In a browser that is the browser profile on this computer, shared by its
 * tabs and by nothing else, so a change made in one tab reaches the others
 * through the `storage` event. A stored value of any other shape — an older
 * build's, a hand edit — is replaced by the defaults as a whole rather than
 * patched field by field into something nobody chose.
 */

import { create } from 'zustand';
import type { Severity } from '@/api/types/monitor';
import type { OwnSoundInfo, ThisScreenPrefs } from './types';

export const PREFS_KEY = 'nocturne.screen';

export const DEFAULT_PREFS: Readonly<ThisScreenPrefs> = Object.freeze({
  v: 1,
  listen: 'all',
  sound: true,
  // A channel's own `speak` is off by default, so nothing is said until a channel asks.
  speech: true,
  browser_notifications: false,
  title_mark: true,
  start_without_click: false,
  volume: 70,
  voice: null,
  own_sound: null,
  muted_until: null,
});

const SEVERITY_NAMES: readonly string[] = ['critical', 'high', 'medium', 'low', 'info'];

const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null && !Array.isArray(value);
const isStringArray = (value: unknown): value is string[] => Array.isArray(value) && value.every((entry) => typeof entry === 'string');

function isOwnSound(value: unknown): value is OwnSoundInfo {
  if (!isRecord(value)) return false;
  return (
    typeof value.name === 'string' &&
    typeof value.bytes === 'number' &&
    Number.isFinite(value.bytes) &&
    typeof value.duration_ms === 'number' &&
    Number.isFinite(value.duration_ms) &&
    Array.isArray(value.severities) &&
    value.severities.every((severity) => typeof severity === 'string' && SEVERITY_NAMES.includes(severity))
  );
}

/** This screen's choices from a stored value; the defaults for a value of any other shape. */
export function parsePrefs(value: unknown): ThisScreenPrefs {
  return validPrefs(value) ?? { ...DEFAULT_PREFS };
}

/** A clean copy of `value` when it has exactly the shape of this screen's choices, else null. */
function validPrefs(value: unknown): ThisScreenPrefs | null {
  if (!isRecord(value) || value.v !== 1) return null;
  const { listen, sound, speech, browser_notifications, title_mark, start_without_click, volume, voice, own_sound, muted_until } = value;
  const valid =
    (listen === 'all' || isStringArray(listen)) &&
    typeof sound === 'boolean' &&
    typeof speech === 'boolean' &&
    typeof browser_notifications === 'boolean' &&
    typeof title_mark === 'boolean' &&
    typeof start_without_click === 'boolean' &&
    typeof volume === 'number' &&
    Number.isFinite(volume) &&
    volume >= 0 &&
    volume <= 100 &&
    (voice === null || typeof voice === 'string') &&
    (own_sound === null || isOwnSound(own_sound)) &&
    (muted_until === null || muted_until === 'manual' || (typeof muted_until === 'number' && Number.isFinite(muted_until)));
  if (!valid) return null;
  return {
    v: 1,
    listen: listen === 'all' ? 'all' : [...(listen as string[])],
    sound: sound as boolean,
    speech: speech as boolean,
    browser_notifications: browser_notifications as boolean,
    title_mark: title_mark as boolean,
    start_without_click: start_without_click as boolean,
    volume: volume as number,
    voice: voice as string | null,
    own_sound: own_sound === null ? null : { ...(own_sound as OwnSoundInfo), severities: [...(own_sound as OwnSoundInfo).severities] as Severity[] },
    muted_until: muted_until as ThisScreenPrefs['muted_until'],
  };
}

function storage(): Storage | undefined {
  try {
    return globalThis.localStorage;
  } catch {
    return undefined;
  }
}

function readPrefs(): ThisScreenPrefs {
  try {
    const raw = storage()?.getItem(PREFS_KEY);
    return raw == null ? { ...DEFAULT_PREFS } : parsePrefs(JSON.parse(raw));
  } catch {
    return { ...DEFAULT_PREFS };
  }
}

function writePrefs(prefs: ThisScreenPrefs): void {
  try {
    storage()?.setItem(PREFS_KEY, JSON.stringify(prefs));
  } catch {
    // Storage full or switched off: the choice holds until the page closes.
  }
}

export const usePrefsStore = create<{ prefs: ThisScreenPrefs }>(() => ({ prefs: readPrefs() }));

/** A change of this screen's choices: some fields, or a function of the current ones. */
export type PrefsChange =
  | Partial<Omit<ThisScreenPrefs, 'v'>>
  | ((prefs: ThisScreenPrefs) => Partial<Omit<ThisScreenPrefs, 'v'>>);

export function getThisScreen(): ThisScreenPrefs {
  return usePrefsStore.getState().prefs;
}

/**
 * Changes this screen's choices and keeps them. The volume is held to 0–100;
 * a change that would leave a shape `parsePrefs` refuses is not made.
 */
export function setThisScreen(change: PrefsChange): void {
  const current = getThisScreen();
  const patch = typeof change === 'function' ? change(current) : change;
  const merged: ThisScreenPrefs = { ...current, ...patch, v: 1 };
  if (typeof patch.volume === 'number') merged.volume = Math.round(Math.min(100, Math.max(0, patch.volume)));
  const next = validPrefs(merged);
  if (!next) return;
  usePrefsStore.setState({ prefs: next });
  writePrefs(next);
}

/** Reads the choices again: another tab of this browser changed them. */
export function reloadThisScreen(): void {
  usePrefsStore.setState({ prefs: readPrefs() });
}

if (typeof window !== 'undefined' && typeof window.addEventListener === 'function') {
  window.addEventListener('storage', (event) => {
    // `key` is null when the whole storage was cleared.
    if (event.key === PREFS_KEY || event.key === null) reloadThisScreen();
  });
}

/** The longest mute that ends by itself. */
export const LONGEST_MUTE_MS = 4 * 60 * 60_000;

/**
 * Whether this screen is muted at `now` (this screen's clock). A mute with
 * more than the longest one left was chosen on a clock that has been put
 * right since — a computer whose battery is empty starts in another year —
 * and is over: until that clock came round again, nothing would ring here.
 */
export function mutedNow({ muted_until: until }: Pick<ThisScreenPrefs, 'muted_until'>, now: number): boolean {
  return until === 'manual' || (until !== null && now < until && until - now <= LONGEST_MUTE_MS);
}
