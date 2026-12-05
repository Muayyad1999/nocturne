/**
 * What a screen does with what the engine announces: the one place that
 * listens, decides, schedules, plays, and says what it did
 * (`docs/dev/spec-local-alerts.md`, "What a screen does").
 *
 * Its inputs are the engine's events, `notify.channels.list`, `alerts.list`
 * (read at start, on reconnect and after `events.lagged`) and this screen's
 * own choices. It writes nothing to the engine: acknowledging is the strip's
 * dialog, through the existing, audited `alerts.ack`.
 *
 * Every browser API it touches comes in through `RuntimeApis`, so the tests
 * drive it with stand-ins and the same code runs in the desktop's WebView and
 * in any browser.
 */

import { create, type StoreApi, type UseBoundStore } from 'zustand';
import type { AppEvent } from '@/api/events';
import type { Alert, AlertsChangedEvent, ChannelRow, NotifyScreenTestedEvent, Severity } from '@/api/types/monitor';
import { formatTime } from '@/lib/time';
import type { Attention } from './attention';
import type { BrowserNotifier } from './browserNotify';
import { BurstQueue, composeBurst, RateLimit, type BurstItem } from './burst';
import { EngineClock } from './clock';
import {
  decideNotice,
  decideTest,
  LISTS_EVERY_ALERT,
  ringingChannel,
  screenChannels,
  soundFor,
  testSound,
  unknownScreens,
  type ScreenChannel,
  type ScreenContext,
} from './decide';
import {
  HEARD_KEY,
  markSilenced,
  pruneHeard,
  pruneSilenced,
  readHeard,
  readSilenced,
  recordHeard,
  SILENCED_KEY,
  type Election,
  type HeardMap,
  type SilenceMark,
} from './election';
import type { Gate } from './gate';
import { mutedNow } from './prefs';
import { quietHoldsBack } from './quiet';
import { dueSlot, repeats, slotAt, slotCount, snoozedAt, soundStopped, type Heard } from './schedule';
import { severityRank, severityWord } from './severity';
import { scoreFor } from './sounds';
import { spokenLine, testSpokenLine, type Speaker } from './speech';
import { playBuffer, playScore, setVolume, type Output } from './synth';
import type { ThisScreenPrefs } from './types';

/** How long a resolved alert's line reads "Resolved", and a test takes the line. */
export const RESOLVED_LINE_MS = 10_000;
export const TEST_LINE_MS = 10_000;
/** How long a test of a channel this screen has not read yet waits for the channel list. */
const PENDING_TEST_MS = 10_000;
const TICK_MS = 1_000;

export interface StripLine {
  /** The alert's id; `resolved:<id>` for a resolved line; `test:<channel id>` for a test. */
  key: string;
  kind: 'ringing' | 'resolved' | 'test';
  /** Null for a test. */
  alert: Alert | null;
  channelName: string;
  /** What this screen did and does about it, after the alert's own words. */
  status: string;
  /** Sound waits for a click: the line offers "Turn on sound here". */
  heldBack: boolean;
  /** Silenced here: the line offers "Dismiss here". */
  silenced: boolean;
}

export interface Announcement {
  id: number;
  text: string;
  /** Critical and high are announced assertively, everything else politely. */
  assertive: boolean;
}

export interface StripState {
  /** A test first, then what rings here (and what resolved a moment ago), worst then newest. */
  lines: StripLine[];
  /** How many alerts ring here: the tab mark's count. */
  ringing: number;
  /** Alerts that made no sound in the last minute because too many were due at once. */
  dropped: number;
  announcement: Announcement | null;
}

export type StripStore = UseBoundStore<StoreApi<StripState>>;

export function createStripStore(): StripStore {
  return create<StripState>(() => ({ lines: [], ringing: 0, dropped: 0, announcement: null }));
}

/** The strip the shell shows. */
export const useStrip = createStripStore();

export interface RuntimeApis {
  rpc: <T>(method: string, params?: unknown) => Promise<T>;
  subscribe: (topic: string, handler: (event: AppEvent) => void) => () => void;
  /** Calls back each time the event stream comes back after a break. */
  onReconnect: (callback: () => void) => () => void;
  /** Asks for `notify.channels.list` again: an alert or a test named a channel this screen has not read. */
  refreshChannels: () => void;
  localNow: () => number;
  desktop: boolean;
  gate: Gate;
  speaker: Speaker;
  election: Election;
  /** The tab's sign; null in the desktop, whose shell marks the taskbar and the tray. */
  attention: Attention | null;
  /** Browser notifications; null in the desktop, whose shell shows its own. */
  notifier: BrowserNotifier | null;
  /** `localStorage`: what this browser's tabs share. */
  storage: Storage | undefined;
  ownSound: (context: BaseAudioContext) => Promise<AudioBuffer | null>;
  /** Puts a line in the bell for an alert that rang here. */
  bell: (alert: Alert) => void;
  /** Where clicks and keys are heard: the tab clicked last plays. */
  target: Pick<EventTarget, 'addEventListener' | 'removeEventListener'>;
  /** Where other tabs' writes to `localStorage` are heard. */
  window: Pick<EventTarget, 'addEventListener' | 'removeEventListener'> | null;
}

export interface Runtime {
  start(prefs: ThisScreenPrefs): void;
  setChannels(rows: readonly ChannelRow[] | undefined): void;
  setPrefs(prefs: ThisScreenPrefs): void;
  /** Stops an alert's repeats on this screen only, until it resolves. */
  silence(alertId: string): void;
  /** Takes a silenced alert off this screen's strip, until it resolves. */
  dismiss(alertId: string): void;
  /** Ends the test's line before its ten seconds are up. */
  dismissTest(): void;
  dispose(): void;
}

/** "just now", "1 min ago", "4 min ago", "2 h ago". */
export function agoText(ms: number): string {
  const minutes = Math.floor(Math.max(0, ms) / 60_000);
  if (minutes < 1) return 'just now';
  if (minutes < 60) return `${minutes} min ago`;
  return `${Math.floor(minutes / 60)} h ago`;
}

/** What the live regions say for a line: the strip's own words, never the detail. */
export function announcementOf(line: StripLine): string {
  if (line.kind === 'test') return `Test of ${line.channelName}, no device is in trouble`;
  const alert = line.alert;
  if (!alert) return '';
  const device = alert.device ? `, ${alert.device}${alert.lab ? ' (lab)' : ''}` : '';
  const lead = line.kind === 'resolved' ? 'Resolved' : `${severityWord(alert.severity)} alert`;
  return `${lead}: ${alert.title}${device}`;
}

function byWorstThenNewest(a: StripLine, b: StripLine): number {
  const severity = severityRank(a.alert?.severity ?? 'info') - severityRank(b.alert?.severity ?? 'info');
  if (severity !== 0) return severity;
  const newest = (line: StripLine) => line.alert?.notified_at ?? line.alert?.started_at ?? 0;
  return newest(b) - newest(a);
}

export function createRuntime(apis: RuntimeApis, store: StripStore = useStrip): Runtime {
  const clock = new EngineClock(apis.localNow);
  const rate = new RateLimit();
  const burst = new BurstQueue((items) => flush(items));
  /** What is firing, by id: `alerts.list`'s answer kept current by `alerts.changed`. */
  let alerts = new Map<string, Alert>();
  let channels = new Map<string, ScreenChannel>();
  let channelsKnown = false;
  let prefs: ThisScreenPrefs | null = null;
  /** Alerts whose sound waited for a click, and the slot that was due then. */
  const heldBack = new Map<string, number>();
  const resolved = new Map<string, { alert: Alert; channel: ScreenChannel; until: number }>();
  let test: { channel: ScreenChannel; until: number } | null = null;
  const pendingTests: { event: NotifyScreenTestedEvent; until: number }[] = [];
  /** Alerts held back by the rate limit, by when, for the strip's count. */
  const dropped: { at: number; count: number }[] = [];
  /** Lines already announced, so each new one is announced once. */
  const announced = new Set<string>();
  let announcementId = 0;
  /** Bumped by every `alerts.list` read; events that arrive during one are kept over its answer. */
  let generation = 0;
  const touched = new Set<string>();
  let ticker: ReturnType<typeof setInterval> | undefined;
  let disposed = false;
  let started = false;
  const stops: (() => void)[] = [];

  const context = (): ScreenContext => ({
    channels,
    listen: prefs?.listen ?? 'all',
    desktop: apis.desktop,
    lists: LISTS_EVERY_ALERT,
  });

  const speaks = (channel: ScreenChannel) => channel.screen.speak && Boolean(prefs?.speech) && apis.speaker.available();

  /** Why an alert makes no sound and says nothing on this screen now, or null when nothing stops it. */
  const silentBecause = (severity: Severity, channel: ScreenChannel, sound: string): string | null => {
    if (!prefs) return 'no choices yet';
    if (apis.gate.snapshot().state === 'unavailable') return 'No sound in this browser';
    if (!prefs.sound) return 'Sound is off on this screen';
    if (mutedNow(prefs, apis.localNow())) return 'Muted on this screen';
    if (quietHoldsBack(channel.screen.quiet, severity, new Date(apis.localNow()))) return 'Quiet hours';
    if (sound === 'none') return `${channel.name} makes no sound for ${severityWord(severity).toLowerCase()} alerts`;
    return null;
  };

  const ownReplaces = (severity: Severity) => Boolean(prefs?.own_sound?.severities.includes(severity));

  const slotItem = (alert: Alert, channel: ScreenChannel, slot: number, held = false): BurstItem => ({
    key: `${alert.id}:${slot}`,
    alertId: alert.id,
    slot,
    kind: slot === 0 ? 'firing' : 'repeat',
    severity: alert.severity,
    sound: soundFor(alert, channel.screen),
    stage: 'firing',
    own: ownReplaces(alert.severity),
    // Repeats are sound only.
    line: slot === 0 && speaks(channel) ? spokenLine(alert, channel.screen, 'firing') : null,
    heldBack: held,
  });

  // ------------------------------------------------------------- deciding

  /** Puts the slot that is due for an alert in the burst, or records why it passes in silence. */
  const considerSlot = (alert: Alert, channel: ScreenChannel, now: number, heard: HeardMap): void => {
    const slot = dueSlot(alert, channel.screen, now, heard[alert.id]);
    if (slot === null || burst.has(`${alert.id}:${slot}`)) return;
    if (silentBecause(alert.severity, channel, soundFor(alert, channel.screen))) {
      heard[alert.id] = recordHeard(apis.storage, alert.id, slot, false, now);
      return;
    }
    if (apis.gate.snapshot().state !== 'running') {
      heldBack.set(alert.id, Math.max(slot, heldBack.get(alert.id) ?? 0));
      return;
    }
    // Another tab plays it, and records it for this one.
    if (!apis.election.isSpeaker()) return;
    burst.add(slotItem(alert, channel, slot));
  };

  const statusOf = (alert: Alert, channel: ScreenChannel, now: number, heard: Heard | undefined, mark: SilenceMark | undefined) => {
    if (mark === 'silenced') return { status: 'Silenced here', held: false };
    const heldSlot = heldBack.get(alert.id);
    if (heldSlot !== undefined && (heard?.slot ?? -1) < heldSlot) {
      return { status: 'No sound yet: this browser plays sound only after you click on the page.', held: true };
    }
    const why = silentBecause(alert.severity, channel, soundFor(alert, channel.screen));
    if (why) return { status: why, held: false };
    const settings = channel.screen;
    const total = slotCount(alert, settings);
    if (!heard || heard.rang === 0) {
      if (dueSlot(alert, settings, now, heard) !== null) return { status: 'Ringing', held: false };
      const at = alert.notified_at === null ? '' : ` at ${formatTime(clock.toLocal(alert.notified_at)).slice(0, 5)}`;
      return { status: `Announced${at} while this screen was closed`, held: false };
    }
    if (soundStopped(alert, settings, now, heard)) {
      return { status: `Sound stopped after the channel's ${total} rings; still firing, not acknowledged`, held: false };
    }
    const ago = heard.at === null ? '' : ` · ${agoText(now - heard.at)}`;
    const count = repeats(alert, settings) ? ` ${heard.rang} of ${total} times` : '';
    return { status: `Rang here${count}${ago}`, held: false };
  };

  const evaluate = (): void => {
    if (disposed || !started) return;
    const local = apis.localNow();
    const now = clock.now();
    const ctx = context();
    const heard = readHeard(apis.storage);
    const marks = readSilenced(apis.storage);
    const lines: StripLine[] = [];
    let ringing = 0;
    let watch = false;

    if (channelsKnown && prefs) {
      for (const alert of alerts.values()) {
        const channel = ringingChannel(alert, ctx);
        if (!channel) continue;
        // A snoozed alert still needs watching: its snooze ends with no event.
        watch = true;
        if (snoozedAt(alert, now)) continue;
        const mark = marks[alert.id];
        if (mark === 'dismissed') continue;
        ringing += 1;
        if (!mark) considerSlot(alert, channel, now, heard);
        const { status, held } = statusOf(alert, channel, now, heard[alert.id], mark);
        lines.push({ key: alert.id, kind: 'ringing', alert, channelName: channel.name, status, heldBack: held, silenced: mark === 'silenced' });
      }
    }
    for (const [id, entry] of resolved) {
      if (entry.until <= local) {
        resolved.delete(id);
        continue;
      }
      watch = true;
      lines.push({
        key: `resolved:${id}`,
        kind: 'resolved',
        alert: entry.alert,
        channelName: entry.channel.name,
        status: 'Resolved',
        heldBack: false,
        silenced: false,
      });
    }
    lines.sort(byWorstThenNewest);
    if (test && test.until <= local) test = null;
    if (test) {
      watch = true;
      lines.unshift({
        key: `test:${test.channel.id}`,
        kind: 'test',
        alert: null,
        channelName: test.channel.name,
        status: 'Test of ' + test.channel.name + ' — no device is in trouble',
        heldBack: false,
        silenced: false,
      });
    }
    while (dropped.length > 0 && (dropped[0]?.at ?? 0) <= local - 60_000) dropped.shift();
    if (dropped.length > 0) watch = true;
    const droppedCount = dropped.reduce((sum, entry) => sum + entry.count, 0);

    const fresh = lines.filter((line) => !announced.has(line.key));
    for (const line of fresh) announced.add(line.key);
    for (const key of [...announced]) if (!lines.some((line) => line.key === key)) announced.delete(key);

    const previous = store.getState();
    const announcement =
      fresh.length > 0
        ? {
            id: ++announcementId,
            text: fresh.map(announcementOf).join('. '),
            assertive: fresh.some((line) => line.kind === 'ringing' && (line.alert?.severity === 'critical' || line.alert?.severity === 'high')),
          }
        : previous.announcement;
    if (
      announcement !== previous.announcement ||
      ringing !== previous.ringing ||
      droppedCount !== previous.dropped ||
      JSON.stringify(lines) !== JSON.stringify(previous.lines)
    ) {
      store.setState({ lines, ringing, dropped: droppedCount, announcement });
    }

    apis.attention?.update(ringing, Boolean(prefs?.title_mark));

    if (watch && ticker === undefined) ticker = setInterval(evaluate, TICK_MS);
    if (!watch && ticker !== undefined) {
      clearInterval(ticker);
      ticker = undefined;
    }
  };

  // -------------------------------------------------------------- playing

  /** Whether an item may still play when its burst comes: two seconds can change a lot. */
  const stillWanted = (item: BurstItem, now: number, marks: Record<string, SilenceMark>, heard: HeardMap): boolean => {
    if (item.kind === 'test' || item.kind === 'resolved') return true;
    const alert = item.alertId ? alerts.get(item.alertId) : undefined;
    const channel = alert ? ringingChannel(alert, context()) : null;
    if (!alert || !channel || snoozedAt(alert, now) || (item.alertId && marks[item.alertId])) return false;
    if (item.heldBack) return true;
    return item.slot !== null && dueSlot(alert, channel.screen, now, heard[alert.id]) === item.slot;
  };

  const play = (output: Output, item: BurstItem): void => {
    const volume = prefs?.volume ?? 70;
    setVolume(output, volume);
    const score = () => playScore(output, scoreFor(item.sound, item.stage));
    if (!item.own) {
      score();
      return;
    }
    void apis.ownSound(output.context).then((buffer) => {
      if (disposed) return;
      if (buffer) playBuffer(output, buffer);
      else score();
    });
  };

  const record = (items: readonly BurstItem[], played: boolean, now: number) => {
    for (const item of items) {
      if (!item.alertId || item.slot === null || (item.kind !== 'firing' && item.kind !== 'repeat')) continue;
      let slot = item.slot;
      // A sound held back and played late stands for the slot it is in now,
      // which must not ring again a moment later.
      const alert = alerts.get(item.alertId);
      const channel = alert ? ringingChannel(alert, context()) : null;
      if (item.heldBack && alert && channel) slot = Math.max(slot, slotAt(alert, channel.screen, now) ?? slot);
      recordHeard(apis.storage, item.alertId, slot, played, now);
    }
  };

  function flush(items: BurstItem[]): void {
    if (disposed || !prefs) return;
    const now = clock.now();
    const local = apis.localNow();
    const marks = readSilenced(apis.storage);
    const heard = readHeard(apis.storage);
    const wanted = items.filter((item) => stillWanted(item, now, marks, heard));
    const output = apis.gate.output(prefs.volume);
    if (wanted.length === 0 || !output || !apis.election.isSpeaker() || mutedNow(prefs, local) || !prefs.sound) {
      // Whatever changed (a mute, a tab that took over, sound that stopped
      // running) is looked at again from the start.
      evaluate();
      return;
    }
    if (!rate.allow(local)) {
      record(wanted, false, now);
      const alertsHeld = new Set(wanted.filter((item) => item.alertId && item.kind !== 'test').map((item) => item.alertId));
      if (alertsHeld.size > 0) dropped.push({ at: local, count: alertsHeld.size });
      evaluate();
      return;
    }
    const composed = composeBurst(wanted);
    if (composed.sound) play(output, composed.sound);
    if (composed.line) apis.speaker.say(composed.line, { voice: prefs.voice, volume: prefs.volume });
    record(wanted, true, now);
    evaluate();
  }

  /** Once sound runs and this tab plays: each alert held back that still rings sounds once. */
  const flushHeldBack = (): void => {
    if (heldBack.size === 0 || !prefs) return;
    if (apis.gate.snapshot().state !== 'running' || !apis.election.isSpeaker()) return;
    const now = clock.now();
    const heard = readHeard(apis.storage);
    const marks = readSilenced(apis.storage);
    const items: BurstItem[] = [];
    for (const [id, slot] of heldBack) {
      const alert = alerts.get(id);
      const channel = alert ? ringingChannel(alert, context()) : null;
      if (!alert || !channel || snoozedAt(alert, now) || marks[id]) continue;
      // Another tab of this browser played it meanwhile.
      if ((heard[id]?.slot ?? -1) >= slot) continue;
      if (silentBecause(alert.severity, channel, soundFor(alert, channel.screen))) continue;
      items.push(slotItem(alert, channel, slot, true));
    }
    heldBack.clear();
    if (items.length > 0) flush(items);
    else evaluate();
  };

  /** Shows a notice's system notification from the tab that plays — or, while no tab can play, from each (one per alert by its tag). */
  const fromSpeaker = (show: () => void) => {
    if (apis.election.isSpeaker()) {
      show();
      return;
    }
    void apis.election.speakerExists().then((exists) => {
      if (!exists && !disposed) show();
    });
  };

  // ------------------------------------------------------------ listening

  const onAlertsChanged = (event: AlertsChangedEvent): void => {
    const { alert } = event;
    touched.add(alert.id);
    if (alert.state === 'firing') alerts.set(alert.id, alert);
    else {
      alerts.delete(alert.id);
      heldBack.delete(alert.id);
      burst.cancel(alert.id);
    }
    if (alert.snoozed_until !== null && snoozedAt(alert, clock.now())) burst.cancel(alert.id);
    if (unknownScreens(alert, { channels }).length > 0) apis.refreshChannels();

    const decision = channelsKnown && prefs ? decideNotice(event, context()) : { kind: 'nothing' as const };
    if (decision.kind === 'firing') {
      apis.bell(alert);
      const notifier = apis.notifier;
      const current = prefs;
      if (notifier && current) fromSpeaker(() => notifier.firing(alert, decision.channel, current));
    } else if (decision.kind === 'resolved') {
      const mark = readSilenced(apis.storage)[alert.id];
      // A silence here lasts until the alert resolves.
      if (mark) markSilenced(apis.storage, alert.id, null);
      if (mark !== 'dismissed') {
        resolved.set(alert.id, { alert, channel: decision.channel, until: apis.localNow() + RESOLVED_LINE_MS });
        const quiet = silentBecause(alert.severity, decision.channel, decision.sound);
        if (!mark && !quiet && apis.gate.snapshot().state === 'running' && apis.election.isSpeaker()) {
          burst.add({
            key: `resolved:${alert.id}`,
            alertId: alert.id,
            slot: null,
            kind: 'resolved',
            severity: alert.severity,
            sound: decision.sound,
            stage: 'resolved',
            own: false,
            line: speaks(decision.channel) ? spokenLine(alert, decision.channel.screen, 'resolved') : null,
          });
        }
      }
    }
    evaluate();
  };

  const onTested = (event: NotifyScreenTestedEvent): void => {
    const channel = channelsKnown ? decideTest(event, context()) : null;
    if (!channel) {
      if (!channels.has(event.channel_id)) {
        pendingTests.push({ event, until: apis.localNow() + PENDING_TEST_MS });
        apis.refreshChannels();
      }
      return;
    }
    test = { channel, until: apis.localNow() + TEST_LINE_MS };
    const notifier = apis.notifier;
    const current = prefs;
    if (notifier && current) fromSpeaker(() => notifier.test(channel, current));
    // A test is a person's deliberate act, so a channel's quiet hours do not hold it back; this screen's mute does.
    const sound = testSound(channel.screen);
    const playable =
      current !== null &&
      current.sound &&
      !mutedNow(current, apis.localNow()) &&
      apis.gate.snapshot().state === 'running' &&
      apis.election.isSpeaker();
    if (playable) {
      burst.add({
        key: `test:${channel.id}:${apis.localNow()}`,
        alertId: null,
        slot: null,
        kind: 'test',
        severity: null,
        sound,
        stage: 'firing',
        own: false,
        line: speaks(channel) ? testSpokenLine(channel.name) : null,
      });
    }
    evaluate();
  };

  /** Reads what is firing and starts over from it. */
  const rebuild = async (): Promise<void> => {
    const mine = ++generation;
    touched.clear();
    let list: Alert[];
    try {
      list = await apis.rpc<Alert[]>('alerts.list', { state: 'firing', limit: 2000 });
    } catch {
      // The next reconnect reads again; what events said in the meantime stands.
      return;
    }
    if (disposed || mine !== generation) return;
    const next = new Map(list.filter((alert) => alert.state === 'firing').map((alert) => [alert.id, alert]));
    // An event that arrived while the list was on its way is newer than the list.
    for (const id of touched) {
      const fromEvent = alerts.get(id);
      if (fromEvent) next.set(id, fromEvent);
      else next.delete(id);
    }
    alerts = next;
    const firing = new Set(alerts.keys());
    pruneHeard(apis.storage, firing);
    pruneSilenced(apis.storage, firing);
    evaluate();
  };

  const onGate = () => {
    apis.election.setCanPlay(apis.gate.snapshot().state === 'running');
    flushHeldBack();
    evaluate();
  };

  const onElection = () => {
    flushHeldBack();
    evaluate();
  };

  const onStorage = (event: Event) => {
    const key = (event as StorageEvent).key;
    if (key === HEARD_KEY || key === SILENCED_KEY || key === null) evaluate();
  };

  const onPress = () => apis.election.clicked();

  return {
    start(initial) {
      if (started) return;
      started = true;
      prefs = initial;
      stops.push(apis.subscribe('*', (event) => clock.observe(event.at)));
      stops.push(apis.subscribe('alerts.changed', (event) => onAlertsChanged(event.payload as AlertsChangedEvent)));
      stops.push(apis.subscribe('notify.screen_tested', (event) => onTested(event.payload as NotifyScreenTestedEvent)));
      stops.push(apis.subscribe('events.lagged', () => void rebuild()));
      stops.push(apis.onReconnect(() => void rebuild()));
      stops.push(apis.gate.subscribe(onGate));
      stops.push(apis.election.subscribe(onElection));
      if (apis.window) {
        apis.window.addEventListener('storage', onStorage);
        stops.push(() => apis.window?.removeEventListener('storage', onStorage));
      }
      if (!apis.desktop) {
        for (const type of ['pointerdown', 'keydown'] as const) {
          apis.target.addEventListener(type, onPress, { capture: true, passive: true });
          stops.push(() => apis.target.removeEventListener(type, onPress, { capture: true }));
        }
      }
      apis.gate.start({ desktop: apis.desktop, withoutClick: !apis.desktop && initial.start_without_click });
      apis.election.setCanPlay(apis.gate.snapshot().state === 'running');
      void rebuild();
    },
    setChannels(rows) {
      if (rows === undefined) return;
      channels = screenChannels(rows);
      channelsKnown = true;
      const local = apis.localNow();
      const waiting = pendingTests.splice(0);
      for (const pending of waiting) if (pending.until > local) onTested(pending.event);
      evaluate();
    },
    setPrefs(next) {
      prefs = next;
      evaluate();
    },
    silence(alertId) {
      markSilenced(apis.storage, alertId, 'silenced');
      heldBack.delete(alertId);
      burst.cancel(alertId);
      evaluate();
    },
    dismiss(alertId) {
      markSilenced(apis.storage, alertId, 'dismissed');
      evaluate();
    },
    dismissTest() {
      test = null;
      evaluate();
    },
    dispose() {
      if (disposed) return;
      disposed = true;
      for (const stop of stops.splice(0)) stop();
      burst.dispose();
      clearInterval(ticker);
      ticker = undefined;
      apis.attention?.dispose();
      apis.election.dispose();
      apis.speaker.stop();
      store.setState({ lines: [], ringing: 0, dropped: 0, announcement: null });
    },
  };
}
