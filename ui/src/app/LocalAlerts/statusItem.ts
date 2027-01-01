/**
 * The status bar's "Sound" item (`docs/dev/spec-local-alerts.md`, "What the
 * screen shows"): on the left, after the alert count. It is an ordinary
 * status item, a button: selecting it opens Settings → This screen — except
 * while it says "Sound waits for a click", when the click itself turns sound
 * on. It is hidden while this screen listens to no enabled channel. While the
 * event stream is closed no alert can arrive, whatever sound could do here, and
 * that is what it says: "Sound on" would read as being covered. Nor is a
 * network covered that nobody looks at, so it says when monitoring is
 * switched off.
 */

import { Moon, Unplug, Volume2, VolumeOff, VolumeX } from 'lucide-react';
import { useEffect, useRef } from 'react';
import { useNavigate } from 'react-router';
import { useConnection } from '@/api/connection';
import { useStatusItem, type StatusItem } from '@/app/StatusBar/statusItems';
import { formatTime } from '@/lib/time';
import { listenedChannels } from './decide';
import { noSound, type WaitReason } from './gate';
import { quietUntil } from './quiet';
import { useChannelRows, useGate, useIsDesktop, useSoundState, useThisScreen } from './thisScreen';
import type { SoundState, ThisScreenPrefs } from './types';

/** After Monitoring's alert count (30). */
export const SOUND_ITEM_ORDER = 31;
export const SCREEN_SETTINGS_PATH = '/settings/screen';

export const NOT_CONNECTED = 'No alerts: not connected';

const hhmm = (at: number) => formatTime(at).slice(0, 5);

export interface SoundItemInput {
  state: SoundState;
  /** The desktop application, where there is no browser to speak of. */
  desktop: boolean;
  /** The event stream is open: alerts can arrive. */
  connected: boolean;
  reason: WaitReason | null;
  prefs: Pick<ThisScreenPrefs, 'muted_until'>;
  /** The channels listened to that are in their quiet hours, and until when. */
  quiet: readonly { name: string; until: number }[];
  /** Says that monitoring is switched off and since when nobody looked, or null while it is on. */
  monitoringOff: string | null;
}

/** The item's words, or null when it is hidden. */
export function soundItem({ state, desktop, connected, reason, prefs, quiet, monitoringOff }: SoundItemInput): Omit<StatusItem, 'id' | 'onSelect'> | null {
  const quietNames = quiet.map((entry) => entry.name).join(', ');
  if (state === 'no_channel') return null;
  if (!connected) {
    return {
      label: NOT_CONNECTED,
      tone: 'warn',
      icon: Unplug,
      detail: 'This screen has no connection to Nocturne, so no new alert can be seen or heard here. It keeps trying, and shows what needs attention once it is back.',
    };
  }
  switch (state) {
    case 'on':
      if (monitoringOff) {
        return {
          label: 'Sound on, monitoring off',
          tone: 'warn',
          icon: Volume2,
          detail: `${monitoringOff}. Only what logs, detections, scripts and other features raise makes sound here.`,
        };
      }
      return {
        label: 'Sound on',
        icon: Volume2,
        detail: `Alerts on the screen channels this screen listens to make sound here.${quietNames && ` In their quiet hours: ${quietNames}.`}`,
      };
    case 'waiting_for_click':
      return {
        label:
          reason === 'policy'
            ? 'Sound waits for a click: this browser does not allow sound before a click here'
            : 'Sound waits for a click',
        tone: 'warn',
        icon: VolumeOff,
        detail: `${desktop ? 'This window can play sound only after you click or press a key in it.' : 'This browser lets a page play sound only after you click or press a key on it.'} Alerts are shown either way.`,
      };
    case 'muted':
      return {
        label: typeof prefs.muted_until === 'number' ? `Muted until ${hhmm(prefs.muted_until)}` : 'Muted',
        icon: VolumeX,
        detail: 'Sound and speech are off on this screen. The strip, the signs and system notifications go on.',
      };
    case 'quiet_hours': {
      const until = Math.min(...quiet.map((entry) => entry.until));
      return {
        label: Number.isFinite(until) ? `Quiet hours until ${hhmm(until)}` : 'Quiet hours',
        icon: Moon,
        detail: `In their quiet hours: ${quietNames}. Alerts are still shown.`,
      };
    }
    case 'off_here':
      return { label: 'Sound off here', icon: VolumeX, detail: "This screen's settings turn its sound off, or its volume is 0. Alerts are still shown." };
    case 'unavailable':
      return {
        label: noSound(desktop),
        icon: VolumeOff,
        detail: `${desktop ? 'This computer’s web view cannot play sound.' : 'This browser cannot play sound from a page.'} Alerts are shown either way.`,
      };
  }
}

/**
 * Whether the item asked for a click when the press now on it began. The gate
 * hears a press before the item does, at its very start, and turns sound on
 * inside it: by the time the click arrives the item says "Sound on", and would
 * take the press that turned sound on for one that asks for the settings. Read
 * on the window, which hears a press before anything on the page.
 */
function useAskedAtPress(asks: boolean): () => boolean {
  const now = useRef(asks);
  const atPress = useRef<boolean | null>(null);
  useEffect(() => {
    now.current = asks;
  });
  useEffect(() => {
    const press = () => {
      atPress.current = now.current;
    };
    const over = () => {
      atPress.current = null;
    };
    window.addEventListener('pointerdown', press, { capture: true, passive: true });
    window.addEventListener('keydown', press, { capture: true, passive: true });
    window.addEventListener('click', over);
    return () => {
      window.removeEventListener('pointerdown', press, { capture: true });
      window.removeEventListener('keydown', press, { capture: true });
      window.removeEventListener('click', over);
    };
  }, []);
  return () => atPress.current ?? now.current;
}

export function useSoundStatusItem(monitoringOff: string | null): void {
  const state = useSoundState();
  const connected = useConnection((connection) => connection.state === 'online');
  const askedAtPress = useAskedAtPress(connected && state === 'waiting_for_click');
  const gate = useGate();
  const [prefs] = useThisScreen();
  const desktop = useIsDesktop();
  const rows = useChannelRows();
  const navigate = useNavigate();

  const at = new Date();
  const quiet = listenedChannels(rows, prefs.listen, desktop).flatMap((channel) => {
    const until = quietUntil(channel.screen.quiet, at);
    return until ? [{ name: channel.name, until: until.getTime() }] : [];
  });
  const item = soundItem({ state, desktop, connected, reason: gate.reason, prefs, quiet, monitoringOff });

  useStatusItem(
    item
      ? {
          id: 'screen.sound',
          order: SOUND_ITEM_ORDER,
          ...item,
          onSelect: () => {
            // While sound waits for a click, this was it: the gate has heard it.
            if (!askedAtPress()) void navigate(SCREEN_SETTINGS_PATH);
          },
        }
      : null,
  );
}
