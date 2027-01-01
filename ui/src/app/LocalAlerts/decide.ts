/**
 * Whether an alert is this screen's to ring, and with what
 * (`docs/dev/spec-local-alerts.md`, "The rule: only what the engine
 * announced, only with a sign").
 *
 * The engine decides who is told: an alert's `screens` are the screen
 * channels its firing notice went to, set once when it was announced. A
 * screen only picks, among those, the first one it listens to that is
 * switched on now — "the channel" of the alert here — which decides its
 * sound, repeats, speech, quiet hours and system notification. A change the
 * engine did not announce (`notification: null`) never makes a sound.
 */

import type {
  Alert,
  AlertsChangedEvent,
  ChannelRow,
  NotifyScreenTestedEvent,
  ScreenSettings,
  ScreenSound,
} from '@/api/types/monitor';
import { SEVERITIES } from './severity';
import type { ThisScreenPrefs } from './types';

/** A screen channel as the screen reads it: its settings are always there. */
export type ScreenChannel = ChannelRow & { kind: 'screen'; screen: ScreenSettings };

export interface ScreenContext {
  /** Every screen channel the engine listed, by id. */
  channels: ReadonlyMap<string, ScreenChannel>;
  /** This screen's choice of channels (a browser's; the desktop listens to every one). */
  listen: ThisScreenPrefs['listen'];
  desktop: boolean;
  /**
   * The alerts this screen would list on its Alerts tab. Today every screen
   * lists every alert — there are no accounts — but a screen plays only for
   * what it would list, so a scope added later that hides an alert from a
   * screen silences it there too.
   */
  lists: (alert: Alert) => boolean;
}

/** Every screen lists every alert. */
export const LISTS_EVERY_ALERT = (): boolean => true;

/** The screen channels of an answer of `notify.channels.list`, by id. */
export function screenChannels(rows: readonly ChannelRow[] | undefined): Map<string, ScreenChannel> {
  const channels = new Map<string, ScreenChannel>();
  for (const row of rows ?? []) {
    if (row.kind === 'screen' && row.screen) channels.set(row.id, row as ScreenChannel);
  }
  return channels;
}

/** Whether this screen listens to the channel: the desktop to every one, a browser by its choice. */
export function listensTo(channelId: string, listen: ThisScreenPrefs['listen'], desktop: boolean): boolean {
  return desktop || listen === 'all' || listen.includes(channelId);
}

/** The channels that can ring here now: switched on, and listened to. */
export function listenedChannels(rows: readonly ChannelRow[] | undefined, listen: ThisScreenPrefs['listen'], desktop: boolean): ScreenChannel[] {
  return [...screenChannels(rows).values()].filter((channel) => channel.enabled && listensTo(channel.id, listen, desktop));
}

/**
 * The channel of an alert on this screen: the first of its `screens`, in the
 * engine's order, that is a channel this screen knows, listens to and that is
 * switched on now. Null when there is none: the alert is not this screen's to
 * ring or to show.
 */
export function channelFor(alert: Pick<Alert, 'screens'>, context: ScreenContext): ScreenChannel | null {
  for (const id of alert.screens) {
    const channel = context.channels.get(id);
    if (channel && channel.enabled && listensTo(id, context.listen, context.desktop)) return channel;
  }
  return null;
}

/** Ids in `screens` this screen has not read: the channel list is behind the engine. */
export function unknownScreens(alert: Pick<Alert, 'screens'>, context: Pick<ScreenContext, 'channels'>): string[] {
  return alert.screens.filter((id) => !context.channels.has(id));
}

/**
 * Ringing: firing (not acknowledged, not resolved), listed by this screen,
 * and with a channel here. A snoozed alert still rings, silently.
 */
export function ringingChannel(alert: Alert, context: ScreenContext): ScreenChannel | null {
  if (alert.state !== 'firing' || !context.lists(alert)) return null;
  return channelFor(alert, context);
}

/** The channel's sound for the alert's severity as it is now — a later sighting can raise it. */
export function soundFor(alert: Pick<Alert, 'severity'>, settings: ScreenSettings): ScreenSound {
  return settings.sounds[alert.severity] ?? 'none';
}

export type NoticeDecision =
  | { kind: 'nothing' }
  | { kind: 'firing'; alert: Alert; channel: ScreenChannel; sound: ScreenSound }
  | { kind: 'resolved'; alert: Alert; channel: ScreenChannel; sound: ScreenSound };

/**
 * What a change of an alert asks of this screen. Only the two announcements
 * make a sound: `firing`, with the channel's sound for the alert's severity,
 * and `resolved`, with the channel's resolved sound. Anything else (counted,
 * acknowledged, snoozed, a notice the engine held back) only updates or stops
 * what is shown, which the caller does from the alert itself.
 */
export function decideNotice(event: AlertsChangedEvent, context: ScreenContext): NoticeDecision {
  const { alert, notification } = event;
  if (notification === null || !context.lists(alert)) return { kind: 'nothing' };
  const channel = channelFor(alert, context);
  if (!channel) return { kind: 'nothing' };
  if (notification === 'firing') {
    if (alert.state !== 'firing') return { kind: 'nothing' };
    return { kind: 'firing', alert, channel, sound: soundFor(alert, channel.screen) };
  }
  return { kind: 'resolved', alert, channel, sound: channel.screen.resolved };
}

/**
 * A test of a screen channel plays on every screen listening to it, whether
 * or not the channel is switched on, as a test of any other channel is sent
 * whether or not it is on. Null when this screen does not listen to it, or
 * does not know it yet.
 */
export function decideTest(event: NotifyScreenTestedEvent, context: ScreenContext): ScreenChannel | null {
  const channel = context.channels.get(event.channel_id);
  if (!channel || !listensTo(channel.id, context.listen, context.desktop)) return null;
  return channel;
}

/**
 * The sound a test plays: the channel's sound for the worst severity that has
 * one, so the room hears what the channel is loudest with.
 */
export function testSound(settings: ScreenSettings): ScreenSound {
  for (const severity of SEVERITIES) {
    const sound = settings.sounds[severity];
    if (sound && sound !== 'none') return sound;
  }
  return 'none';
}
