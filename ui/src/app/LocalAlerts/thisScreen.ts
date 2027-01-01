/**
 * This screen: what Settings → This screen and the screen-channel editor use
 * (`docs/dev/spec-local-alerts.md`, "TypeScript types").
 *
 * Nothing here writes to the engine. These choices belong to one browser
 * profile on one computer — in the desktop, to the installation — and change
 * nothing for anybody else.
 */

import type { UseQueryResult } from '@tanstack/react-query';
import { useEffect, useState, useSyncExternalStore } from 'react';
import type { RpcError } from '@/api/client';
import { useConnection } from '@/api/connection';
import { useRpc } from '@/api/hooks';
import type { ChannelRow, ScreenSound } from '@/api/types/monitor';
import { useNow } from '@/lib/useNow';
import { listenedChannels } from './decide';
import { pageGate, type GateSnapshot } from './gate';
import { ownSoundBuffer } from './ownSound';
import { getThisScreen, LONGEST_MUTE_MS, mutedNow, setThisScreen, usePrefsStore, type PrefsChange } from './prefs';
import { inQuietHours } from './quiet';
import { scoreFor } from './sounds';
import { isLocalVoice } from './speech';
import { playBuffer, playScore, type Playing } from './synth';
import type { SampleResult, SoundState, ThisScreenPrefs } from './types';

export { DEFAULT_PREFS, PREFS_KEY, getThisScreen, mutedNow, parsePrefs, setThisScreen, type PrefsChange } from './prefs';

/** This screen's choices, and the function that changes them (and keeps them in this browser). */
export function useThisScreen(): [ThisScreenPrefs, (change: PrefsChange) => void] {
  const prefs = usePrefsStore((state) => state.prefs);
  return [prefs, setThisScreen];
}

/**
 * The desktop application, told by the connection's transport and never by
 * feature detection: its WebView puts a stand-in for `Notification` in the
 * page whose commands the page may not use.
 */
export function useIsDesktop(): boolean {
  return useConnection((connection) => connection.transport === 'tauri');
}

export function isDesktop(): boolean {
  return useConnection.getState().transport === 'tauri';
}

/** The channel list, from the same cached query Monitoring uses. */
export function useChannelQuery(): UseQueryResult<ChannelRow[], RpcError> {
  return useRpc<ChannelRow[]>('notify.channels.list', undefined, { invalidateOn: ['monitor.status_changed'] });
}

/** Its rows, or undefined while the engine has not answered. */
export function useChannelRows(): ChannelRow[] | undefined {
  return useChannelQuery().data;
}

/** The mutes a person can choose, as the strip, the palette and the settings offer them. */
export const MUTE_CHOICES: readonly { label: string; ms: number | 'manual' }[] = [
  { label: 'For 15 minutes', ms: 15 * 60_000 },
  { label: 'For an hour', ms: 60 * 60_000 },
  { label: 'For four hours', ms: LONGEST_MUTE_MS },
  { label: 'Until unmuted', ms: 'manual' },
];

/** Mutes this screen's sound and speech, for four hours at most or until unmuted; the strip, the signs and system notifications go on. */
export function muteThisScreen(ms: number | 'manual'): void {
  setThisScreen({ muted_until: ms === 'manual' ? 'manual' : Date.now() + Math.min(ms, LONGEST_MUTE_MS) });
}

export function unmuteThisScreen(): void {
  setThisScreen({ muted_until: null });
}

/** The gate's state, re-rendering when it changes. */
export function useGate(): GateSnapshot {
  const gate = pageGate();
  return useSyncExternalStore(gate.subscribe, gate.snapshot, gate.snapshot);
}

/**
 * Whether this browser refused sound when the page was loaded, although this
 * screen asked to play without a click. Known to every part of the page, also
 * to one opened long after the click that turned sound on.
 */
export function useSoundRefusedAtLoad(): boolean {
  const gate = pageGate();
  return useSyncExternalStore(gate.subscribe, gate.refusedAtLoad, gate.refusedAtLoad);
}

export interface SoundStateInput {
  prefs: Pick<ThisScreenPrefs, 'sound' | 'volume' | 'muted_until' | 'listen'>;
  desktop: boolean;
  gate: GateSnapshot;
  /** The engine's channel list; undefined while it has not answered. */
  channels: readonly ChannelRow[] | undefined;
  /** This screen's clock. */
  now: number;
}

/**
 * What this screen's sound is doing, most telling first. With no enabled
 * channel to listen to — or none known yet — nothing would ring here.
 */
export function soundState({ prefs, desktop, gate, channels, now }: SoundStateInput): SoundState {
  const listened = listenedChannels(channels, prefs.listen, desktop);
  if (listened.length === 0) return 'no_channel';
  if (gate.state === 'unavailable') return 'unavailable';
  if (!prefs.sound || prefs.volume === 0) return 'off_here';
  if (mutedNow(prefs, now)) return 'muted';
  if (gate.state === 'waiting') return 'waiting_for_click';
  const at = new Date(now);
  if (listened.every((channel) => inQuietHours(channel.screen.quiet, at))) return 'quiet_hours';
  return 'on';
}

/** This screen's sound state, kept current as time, choices, channels and the gate move. */
export function useSoundState(): SoundState {
  const prefs = usePrefsStore((state) => state.prefs);
  const desktop = useIsDesktop();
  const gate = useGate();
  const channels = useChannelRows();
  // A mute's end and quiet hours are times of day: this is the heartbeat.
  useNow(15_000);
  return soundState({ prefs, desktop, gate, channels, now: Date.now() });
}

function localVoices(): SpeechSynthesisVoice[] | null {
  const synthesis = (globalThis as { speechSynthesis?: SpeechSynthesis }).speechSynthesis;
  return synthesis ? synthesis.getVoices().filter(isLocalVoice) : null;
}

/**
 * The local voices this platform offers; `null` where the browser has no
 * speech at all, `[]` where it has no local voice (yet: voices load late).
 * An online voice is never listed.
 */
export function useLocalVoices(): readonly SpeechSynthesisVoice[] | null {
  const [voices, setVoices] = useState(localVoices);
  useEffect(() => {
    const synthesis = (globalThis as { speechSynthesis?: SpeechSynthesis }).speechSynthesis;
    if (!synthesis) return;
    const update = () => setVoices(localVoices());
    // Called as optional: some WebKits have speech and no such event, and
    // their voices are there from the start.
    synthesis.addEventListener?.('voiceschanged', update);
    update();
    return () => synthesis.removeEventListener?.('voiceschanged', update);
  }, []);
  return voices;
}

/**
 * "Turn on sound here". Call it from a click, which is what lets a browser
 * start its audio; it answers whether this page can make sound now.
 */
export async function turnOnSound(): Promise<boolean> {
  return (await pageGate().unlock()) === 'running';
}

/** The sample started last. */
let sample: Playing | null = null;

/**
 * "Play a sample here": plays `sound` — or this screen's own sound — on this
 * screen only, at this screen's volume, and calls nothing. Call it from a
 * click: the click is what lets a browser start its audio. Mute and the
 * choice of channels do not apply to a sample a person asked for.
 */
export async function playSample(sound: ScreenSound | 'own'): Promise<SampleResult> {
  const gate = pageGate();
  // Called before anything is awaited, so it runs inside the click.
  const state = await gate.unlock();
  const output = gate.output(getThisScreen().volume);
  if (!output) return state === 'unavailable' ? 'unavailable' : 'waiting_for_click';
  const play = (start: () => Playing): SampleResult => {
    // Pressed again, it starts over instead of sounding on top of itself: a
    // person's own sound can last fifteen seconds.
    sample?.stop();
    sample = start();
    return 'played';
  };
  if (sound !== 'own') return play(() => playScore(output, scoreFor(sound)));
  const buffer = await ownSoundBuffer(output.context);
  return buffer ? play(() => playBuffer(output, buffer)) : 'unavailable';
}

/**
 * What stands between this screen and a browser notification, for the
 * settings to say: `desktop` (the shell shows its own, and the page neither
 * asks nor looks), `insecure` (plain HTTP on a network, where browsers offer
 * none), `unsupported`, or the permission a person gave or refused — which
 * they can take back in the browser at any time.
 */
export type NotificationAccess = 'desktop' | 'insecure' | 'unsupported' | NotificationPermission;

function notificationAccess(): NotificationAccess {
  if (isDesktop()) return 'desktop';
  const scope = globalThis as { isSecureContext?: boolean; Notification?: typeof Notification };
  if (!scope.isSecureContext) return 'insecure';
  return scope.Notification?.permission ?? 'unsupported';
}

const accessListeners = new Set<() => void>();

function subscribeToAccess(listener: () => void): () => void {
  accessListeners.add(listener);
  // The browser's own prompt and its site settings take the focus from the
  // page: when it is back, the answer may be another.
  window.addEventListener('focus', listener);
  document.addEventListener('visibilitychange', listener);
  return () => {
    accessListeners.delete(listener);
    window.removeEventListener('focus', listener);
    document.removeEventListener('visibilitychange', listener);
  };
}

/** {@link NotificationAccess}, kept current. */
export function useNotificationAccess(): NotificationAccess {
  return useSyncExternalStore(subscribeToAccess, notificationAccess, notificationAccess);
}

/**
 * Asks this browser for permission to show notifications — only from the
 * settings' button, never on load — and, when granted, turns this screen's
 * browser notifications on. `unavailable` in the desktop, where the browser
 * has no notifications, and outside a secure context.
 */
export async function askForBrowserNotifications(): Promise<NotificationPermission | 'unavailable'> {
  const access = notificationAccess();
  if (access === 'desktop' || access === 'insecure' || access === 'unsupported') return 'unavailable';
  const answer = await globalThis.Notification.requestPermission();
  if (answer === 'granted') setThisScreen({ browser_notifications: true });
  for (const listener of [...accessListeners]) listener();
  return answer;
}
