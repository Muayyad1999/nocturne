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
const SWITCHES = ['sound', 'speech', 'browser_notifications', 'title_mark', 'start_without_click'] as const;

const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null;
const isStringArray = (value: unknown): value is string[] => Array.isArray(value) && value.every((entry) => typeof entry === 'string');

function isOwnSound(value: unknown): value is OwnSoundInfo {
  return (
    isRecord(value) &&
    typeof value.name === 'string' &&
    typeof value.bytes === 'number' &&
    typeof value.duration_ms === 'number' &&
    isStringArray(value.severities) &&
    value.severities.every((severity) => SEVERITY_NAMES.includes(severity))
  );
}

function isPrefs(value: unknown): value is ThisScreenPrefs {
  if (!isRecord(value) || value.v !== 1) return false;
  const { listen, volume, voice, own_sound, muted_until } = value;
  return (
    (listen === 'all' || isStringArray(listen)) &&
    SWITCHES.every((name) => typeof value[name] === 'boolean') &&
    typeof volume === 'number' &&
    volume >= 0 &&
    volume <= 100 &&
    (voice === null || typeof voice === 'string') &&
    (own_sound === null || isOwnSound(own_sound)) &&
    (muted_until === null || muted_until === 'manual' || typeof muted_until === 'number')
  );
}

/** This screen's choices from a stored value; the defaults for a value of any other shape. */
export function parsePrefs(value: unknown): ThisScreenPrefs {
  return isPrefs(value) ? value : { ...DEFAULT_PREFS };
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
  const next: ThisScreenPrefs = { ...current, ...(typeof change === 'function' ? change(current) : change), v: 1 };
  if (typeof next.volume === 'number') next.volume = Math.round(Math.min(100, Math.max(0, next.volume)));
  if (!isPrefs(next)) return;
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
