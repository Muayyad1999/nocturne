/**
 * What one screen keeps for itself: its own choices about sound, speech and
 * signs (`docs/dev/spec-local-alerts.md`, "TypeScript types"). Kept in this
 * browser's `localStorage` under `nocturne.screen` — in the desktop, by the
 * installation — and never sent anywhere: none of it changes what anybody
 * else hears or is told.
 */

import type { Severity } from '@/api/types/monitor';

export interface ThisScreenPrefs {
  v: 1;
  /** Browser only: the screen channel ids this screen listens to, or every one. The desktop listens to every one. */
  listen: 'all' | string[];
  sound: boolean;
  speech: boolean;
  /** Browser only, and only once permission was granted from the settings. */
  browser_notifications: boolean;
  /** Browser only: mark the tab's title and icon while the page is hidden. */
  title_mark: boolean;
  /** Browser only: make the audio context when the page loads, for a browser whose policy allows sound before a click. */
  start_without_click: boolean;
  /** 0–100. */
  volume: number;
  /** `voiceURI` of a local voice; null = the first local English one. */
  voice: string | null;
  own_sound: OwnSoundInfo | null;
  /** Until when this screen is muted (ms, this screen's clock); `manual` = until unmuted by hand. */
  muted_until: number | 'manual' | null;
}

export interface OwnSoundInfo {
  name: string;
  bytes: number;
  duration_ms: number;
  severities: Severity[];
  /** How often a file of the same name, size and length has taken its place; the tabs of a browser could not tell them apart otherwise. */
  again?: number;
}

export type SoundState =
  | 'on'
  | 'waiting_for_click'
  | 'muted'
  | 'quiet_hours'
  | 'off_here'
  | 'unavailable'
  | 'no_channel';

/** What `playSample` says happened. */
export type SampleResult = 'played' | 'waiting_for_click' | 'unavailable';
