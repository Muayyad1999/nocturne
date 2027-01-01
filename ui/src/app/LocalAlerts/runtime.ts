/**
 * What a screen does with what the engine announces: the one place that
 * listens, decides, schedules, plays, and says what it did
 * (`docs/dev/spec-local-alerts.md`, "What a screen does").
 *
 * Its inputs are the engine's events, `notify.channels.list`, `alerts.list`
 * (read at start, whenever the event stream opens and after `events.lagged`)
 * and this screen's own choices. It writes nothing to the engine:
 * acknowledging is the strip's dialog, through the existing, audited
 * `alerts.ack`.
 *
 * Every browser API it touches comes in through `RuntimeApis`, so the tests
 * drive it with stand-ins and the same code runs in the desktop's WebView and
 * in any browser.
 */

import { create, type StoreApi, type UseBoundStore } from 'zustand';
import { shallow } from 'zustand/shallow';
import type { AppEvent } from '@/api/events';
import type { Alert, AlertsChangedEvent, ChannelRow, NotifyScreenTestedEvent, ScreenSound, Severity } from '@/api/types/monitor';
import { formatDate, formatTime } from '@/lib/time';
import type { Attention } from './attention';
import type { BrowserNotifier } from './browserNotify';
import { BurstQueue, composeBurst, RATE_WINDOW_MS, RateLimit, soundRank, type BurstItem } from './burst';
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
import type { Election } from './election';
import { noSound, type Gate } from './gate';
import {
  HEARD_KEY,
  lastingMemory,
  markSilenced,
  pruneHeard,
  pruneSilenced,
  readHeard,
  readSilenced,
  recordHeard,
  rewriteHeard,
  SILENCED_KEY,
  type DoneSlot,
  type HeardMap,
  type SilenceMap,
  type SilenceMark,
} from './memory';
import { createPlayer } from './player';
import { DEFAULT_PREFS, mutedNow } from './prefs';
import { inQuietHours, quietHoldsBack } from './quiet';
import { dueSlot, heardOf, repeats, settleHeard, slotAt, slotCount, snoozedAt, soundStopped, type Heard } from './schedule';
import { severityRank, severityWord } from './severity';
import { spokenLine, testSpokenLine, type Speaker } from './speech';
import type { ThisScreenPrefs } from './types';

/** How long a resolved alert's line reads "Resolved", and a test takes the line. */
export const RESOLVED_LINE_MS = 10_000;
export const TEST_LINE_MS = 10_000;
/** How long a notice or a test of a channel this screen has not read yet waits for the channel list. */
const PENDING_MS = 10_000;
/** How long the strip must have named an alert before a sound for it may start at once, without a burst's two seconds. */
const NAMED_MS = 500;
const TICK_MS = 1_000;
/**
 * Up to this many alerts, each change is looked at as it comes. Beyond it at
 * most once in {@link GATHER_MS}: a look goes through every alert, so one for
 * each of two thousand that come in one after the other is four million.
 */
export const LOOKED_AT_ONCE = 50;
/** Below what a person sees, and well below the two seconds after which a burst sounds. */
export const GATHER_MS = 100;
/** Ticks further apart than this: the browser holds this page's timers back, as it does a hidden tab's. */
const LATE_TICK_MS = 3_000;
/** Ticks further apart than this, which no browser does to a page that is open: the computer slept. */
const SLEPT_MS = 90_000;
/** How long after that an alert known from before waits for `alerts.list` to say that it still rings. */
const WAKE_WAIT_MS = 10_000;
/** When `alerts.list` fails: how soon it is asked again, doubling up to the longest wait. */
export const RETRY_MIN_MS = 2_000;
export const RETRY_MAX_MS = 60_000;
/** How many answered alerts are remembered (see `answered`). */
const ANSWERED_KEPT = 5_000;

const clickFirst = (desktop: boolean) =>
  desktop ? 'No sound yet: this window plays sound only after you click in it.' : 'No sound yet: this browser plays sound only after you click on the page.';

export interface StripLine {
  /** The alert's id; `resolved:<id>` for a resolved line; `test:<channel id>` for a test. */
  key: string;
  kind: 'ringing' | 'resolved' | 'test';
  /** Null for a test. */
  alert: Alert | null;
  /** What this screen did and does about it, after the alert's own words. */
  status: string;
  /** For a test: why this screen makes no sound for it, which is what a test is there to find out. Null when it does. */
  silence: string | null;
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
  /** A test first, then what rings here, worst then newest, then what resolved a moment ago. */
  lines: StripLine[];
  /** How many alerts ring here: the tab mark's count. */
  ringing: number;
  /** Alerts that made no sound in the last minute because too many were due at once. */
  dropped: number;
  announcement: Announcement | null;
  /** Every alert that is firing, on this strip or not: the acknowledgement dialog asks whether its alert still is. */
  firing: ReadonlySet<string>;
}

export type StripStore = UseBoundStore<StoreApi<StripState>>;

const NOTHING: StripState = { lines: [], ringing: 0, dropped: 0, announcement: null, firing: new Set() };

export function createStripStore(): StripStore {
  return create<StripState>(() => NOTHING);
}

/** The strip the shell shows. */
export const useStrip = createStripStore();

export interface RuntimeApis {
  rpc: <T>(method: string, params?: unknown) => Promise<T>;
  subscribe: (topic: string, handler: (event: AppEvent) => void) => () => void;
  /** Calls back each time the event stream opens: the first time, and after every break. */
  onOnline: (callback: () => void) => () => void;
  /** Asks for `notify.channels.list` again: it may have changed unheard, or an alert or a test named a channel this screen has not read. */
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
  /**
   * Whether monitoring is switched on for the whole installation, and since
   * when if it was off before. Off, the alerts of its rules are not repeated
   * here: every ring says "it is still so", and nobody has looked. Nor are
   * they after the switch, until the engine has found them to hold and
   * announces them again.
   */
  setMonitored(on: boolean, onAgainAt: number | null): void;
  /** Stops an alert's repeats on this screen only, until it resolves. */
  silence(alertId: string): void;
  /** Takes a silenced alert off this screen's strip, until it resolves. */
  dismiss(alertId: string): void;
  /**
   * The engine has taken this screen's acknowledgement. Its event says so too,
   * but the event stream can be down while calls are answered, and whoever has
   * just acknowledged an alert must not go on hearing it until the stream is back.
   */
  acknowledged(alertId: string): void;
  /** Reads again what is firing: something the engine answered says that this screen is behind. */
  readAgain(): void;
  /** A moment of the engine's on this screen's clock. */
  toLocal(engineTime: number): number;
  /** Ends the test's line before its ten seconds are up. */
  dismissTest(): void;
  dispose(): void;
}

/** "just now", "1 min ago", "4 min ago", "2 h ago", "3 d ago". */
export function agoText(ms: number): string {
  const minutes = Math.floor(Math.max(0, ms) / 60_000);
  if (minutes < 1) return 'just now';
  if (minutes < 60) return `${minutes} min ago`;
  const hours = Math.floor(minutes / 60);
  return hours < 48 ? `${hours} h ago` : `${Math.floor(hours / 24)} d ago`;
}

/** "03:12", with its date when that was not today: on Monday, Saturday's 03:12 is not this morning's. */
function clockTime(at: number, today: number): string {
  const time = formatTime(at).slice(0, 5);
  return formatDate(at) === formatDate(today) ? time : `${time} on ${formatDate(at)}`;
}

/** What the live regions say for a line: the strip's own words, never the detail. */
export function announcementOf(line: StripLine): string {
  const { alert } = line;
  if (!alert) return line.status;
  const device = alert.device ? `, ${alert.device}${alert.lab ? ' (lab)' : ''}` : '';
  const lead = line.kind === 'resolved' ? 'Resolved' : `${severityWord(alert.severity)} alert`;
  return `${lead}: ${alert.title}${device}`;
}

/** "1 more needs attention", "3 more need attention". */
export function moreText(count: number): string {
  return count === 1 ? '1 more needs attention' : `${count} more need attention`;
}

/** More new lines than this at once are counted, as the strip counts them, not read out one by one. */
const LINES_ANNOUNCED = 3;

/** What is announced for the lines that are new, first things first. */
export function announce(fresh: readonly StripLine[]): string {
  const read = fresh.length <= LINES_ANNOUNCED ? fresh : fresh.slice(0, 1);
  const counted = fresh.slice(read.length);
  const ringing = counted.filter((line) => line.kind === 'ringing').length;
  const resolved = counted.length - ringing;
  return [
    ...read.map(announcementOf),
    ...(ringing > 0 ? [moreText(ringing)] : []),
    ...(resolved > 0 ? [`${resolved} more resolved`] : []),
  ].join('. ');
}

type RingingLine = StripLine & { alert: Alert };

function byWorstThenNewest(a: RingingLine, b: RingingLine): number {
  return severityRank(a.alert.severity) - severityRank(b.alert.severity) || (b.alert.notified_at ?? 0) - (a.alert.notified_at ?? 0);
}

function sameLines(a: readonly StripLine[], b: readonly StripLine[]): boolean {
  return a.length === b.length && a.every((line, index) => shallow(line, b[index]));
}

/** Whether something shown for `length` until `until` is still up: also when this screen's clock was set back meanwhile. */
function stillUp(until: number, length: number, now: number): boolean {
  return now < until && until - now <= length;
}

const slotKey = (alertId: string, slot: number) => `${alertId}:${slot}`;

export function createRuntime(apis: RuntimeApis, store: StripStore = useStrip): Runtime {
  const clock = new EngineClock(apis.localNow);
  const memory = lastingMemory(apis.storage);
  const rate = new RateLimit();
  const burst = new BurstQueue((items) => flush(items));
  const player = createPlayer(apis);
  let prefs: ThisScreenPrefs = DEFAULT_PREFS;

  /** What is firing, by id: `alerts.list`'s answer kept current by `alerts.changed`. */
  let alerts = new Map<string, Alert>();
  /** The ids of `alerts` as the strip's state has them; null once one came or went, until the next look. */
  let firing: ReadonlySet<string> | null = new Set();
  /**
   * Alerts seen acknowledged or resolved. The engine takes neither back, but
   * it publishes a change after it has stored it, so a sighting stored just
   * before an acknowledgement can arrive just after it, still saying
   * "firing": without this it would set an answered alert ringing again.
   */
  const answered = new Set<string>();
  /** Alerts whose firing notice arrived while this page was open, and which notice (`notified_at`). */
  const arrived = new Map<string, number | null>();
  /** Alerts the bell has a line for, and for which notice. */
  const inBell = new Map<string, number | null>();

  let channels = new Map<string, ScreenChannel>();
  let channelsKnown = false;
  let monitored = true;
  /** When monitoring was last switched on again, in engine time; null if it never was off. */
  let onAgainAt: number | null = null;
  /** Channel ids that were not in the list, for which it was asked for again: one still not in it then was deleted. */
  const asked = new Set<string>();
  /** Notices and tests about channels this screen has not read yet. Each says whether it could be decided. */
  let pending: { decide: () => boolean; until: number }[] = [];

  /** Alerts whose sound waited for a click, and the slot that was due then. */
  const heldBack = new Map<string, number>();
  /** Another tab of this browser plays, as last asked: nothing waits for a click on this one. */
  let elsewhere = false;
  const resolved = new Map<string, { alert: Alert; until: number }>();
  /** The test on the strip; `owed` while its sound waits for a click. */
  let test: { channel: ScreenChannel; until: number; owed: boolean } | null = null;
  /** Which alerts the rate limit held back, and when, for the strip's count. */
  let dropped: { at: number; ids: string[] }[] = [];
  /**
   * Since when each line is on the strip, on this screen's clock: each new one
   * is announced once, and no sound starts before its alert has been named.
   */
  let shownSince = new Map<string, number>();
  let announcementId = 0;

  /** Bumped by every `alerts.list` read; events that arrive during one are kept over its answer. */
  let generation = 0;
  const touched = new Set<string>();
  let retry: ReturnType<typeof setTimeout> | undefined;
  let retryMs = RETRY_MIN_MS;
  /** Set when the computer wakes, until the list has been read or the wait for it is over. */
  let wakingUntil: number | null = null;

  /** When everything was last looked at, and the look still to come for what changed since (`lookSoon`). */
  let lookedAt = -Infinity;
  let gathering: ReturnType<typeof setTimeout> | undefined;
  let ticker: ReturnType<typeof setInterval> | undefined;
  let tickedAt = 0;
  let disposed = false;
  const stops: (() => void)[] = [];

  const context = (): ScreenContext => ({ channels, listen: prefs.listen, desktop: apis.desktop, lists: LISTS_EVERY_ALERT });
  const canPlay = () => apis.gate.snapshot().state === 'running' && apis.election.isSpeaker();
  /** Sound here waits for a click, and no other tab makes it meanwhile. */
  const waits = () => apis.gate.snapshot().state === 'waiting' && !elsewhere;
  const forgotten = (alertId: string) => answered.has(alertId);

  /** Why this screen is silent whatever happens, by its own choice; or null. */
  const screenSilent = (): string | null => {
    if (!prefs.sound) return 'Sound is off on this screen';
    if (prefs.volume === 0) return 'The volume is 0 on this screen';
    return mutedNow(prefs, apis.localNow()) ? 'Muted on this screen' : null;
  };

  /** Why a sound for an alert is held back by somebody's choice, this screen's or the channel's; or null. */
  const heldByChoice = (severity: Severity, channel: ScreenChannel, sound: ScreenSound): string | null => {
    const silent = screenSilent();
    if (silent) return silent;
    if (quietHoldsBack(channel.screen.quiet, severity, new Date(apis.localNow()))) return 'Quiet hours';
    return sound === 'none' ? `${channel.name} makes no sound for ${severityWord(severity).toLowerCase()} alerts` : null;
  };

  /** Why an alert makes no sound and says nothing on this screen now, or null when nothing stops it. */
  const silentBecause = (severity: Severity, channel: ScreenChannel, sound: ScreenSound): string | null =>
    apis.gate.snapshot().state === 'unavailable' ? noSound(apis.desktop) : heldByChoice(severity, channel, sound);

  /**
   * Whether nobody has looked since the alert was announced: monitoring is
   * switched off, or is on again and has not come to it yet, so whether its
   * rule still holds is not known. What another feature or a person raised
   * does not depend on monitoring.
   */
  const unlooked = (alert: Alert) =>
    alert.rule_id !== null && (!monitored || (onAgainAt !== null && alert.notified_at !== null && alert.notified_at < onAgainAt));

  /** Whether an alert's slot is a repeat nobody can answer for. Its notice was true when it went out, and sounds. */
  const unconfirmed = (alert: Alert, slot: number) => slot > 0 && unlooked(alert);

  /** Whether `alert` has been announced once more since `before`: to this screen it is news again. */
  const announcedAgain = (before: Alert | undefined, alert: Alert) =>
    before !== undefined && before.notified_at !== null && before.notified_at !== alert.notified_at;

  const speaks = (channel: ScreenChannel) => channel.screen.speak && prefs.speech;

  /**
   * An alert's slot as something to play. `news` when it is the first this
   * room hears of the alert — its notice, or a notice that waited for a click
   * — and is said as well; repeats are sound only.
   */
  const slotItem = (alert: Alert, channel: ScreenChannel, slot: number, news: boolean, held = false): BurstItem => ({
    key: slotKey(alert.id, slot),
    alertId: alert.id,
    slot,
    kind: news ? 'firing' : 'repeat',
    severity: alert.severity,
    sound: soundFor(alert, channel.screen),
    stage: 'firing',
    own: Boolean(prefs.own_sound?.severities.includes(alert.severity)),
    line: news && speaks(channel) ? spokenLine(alert, channel.screen, 'firing') : null,
    heldBack: held,
  });

  /** One key a channel: "Test" pressed twice in a row is one sound, and is said once. */
  const testItem = (channel: ScreenChannel): BurstItem => ({
    key: `test:${channel.id}`,
    alertId: null,
    slot: null,
    kind: 'test',
    severity: null,
    sound: testSound(channel.screen),
    stage: 'firing',
    own: false,
    line: speaks(channel) ? testSpokenLine(channel.name) : null,
  });

  /** Nothing more of an alert sounds here for now, from this moment on; what gathers in a burst is looked at again when it plays (`asItIsNow`). */
  const hush = (alertId: string): void => {
    heldBack.delete(alertId);
    player.answered(alertId);
  };

  const named = (key: string, local: number) => local - (shownSince.get(key) ?? local) >= NAMED_MS;

  /** Finds out whether another tab makes the sound this one cannot make yet. */
  const lookElsewhere = (): void => {
    if (apis.gate.snapshot().state !== 'waiting' || (heldBack.size === 0 && !test?.owed)) return;
    void apis.election.playsElsewhere().then((plays) => {
      if (plays === elsewhere) return;
      elsewhere = plays;
      // The other tab plays the test, so no click here is waited for.
      if (plays && test) test.owed = false;
      evaluate();
    });
  };

  const ring = (alert: Alert): void => {
    if (inBell.get(alert.id) === alert.notified_at) return;
    inBell.set(alert.id, alert.notified_at);
    apis.bell(alert);
  };

  // --------------------------------------------------------------- showing

  const statusOf = (alert: Alert, channel: ScreenChannel, now: number, heard: Heard | undefined, mark: SilenceMark | undefined) => {
    if (mark === 'silenced') return { status: 'Silenced here', held: false };
    const heldSlot = heldBack.get(alert.id);
    if (heldSlot !== undefined && (heard?.slot ?? -1) < heldSlot && waits()) return { status: clickFirst(apis.desktop), held: true };
    const settings = channel.screen;
    const why = silentBecause(alert.severity, channel, soundFor(alert, settings));
    if (why) return { status: why, held: false };
    if (!heard || heard.rang === 0) {
      const due = dueSlot(alert, settings, now, heard);
      if (due !== null && !unconfirmed(alert, due)) return { status: 'Ringing', held: false };
      const at = alert.notified_at === null ? '' : ` at ${clockTime(clock.toLocal(alert.notified_at), apis.localNow())}`;
      // Said only when it is so: a screen that was muted, or too busy, was
      // open, and whoever reads this wants to know which of the two it was.
      const open = heard !== undefined || arrived.get(alert.id) === alert.notified_at;
      return { status: open ? `Announced${at}, made no sound here` : `Announced${at} while this screen was closed`, held: false };
    }
    const total = slotCount(alert, settings);
    // While nobody looks it is not known to be still firing.
    if (!unlooked(alert) && soundStopped(alert, settings, now, heard)) {
      // Slots pass in silence too: a mute, quiet hours, a computer asleep.
      const rings = heard.rang >= total ? `the channel's ${total} rings` : `${heard.rang} of the channel's ${total} rings here`;
      return { status: `Sound stopped after ${rings}; still firing, not acknowledged`, held: false };
    }
    const ago = heard.at === null ? '' : ` · ${agoText(now - heard.at)}`;
    const count = repeats(alert, settings) ? ` ${heard.rang} of ${total} times` : '';
    return { status: `Rang here${count}${ago}`, held: false };
  };

  const testLine = ({ channel, owed: unplayed }: NonNullable<typeof test>): StripLine => {
    const owed = unplayed && waits();
    const unavailable = apis.gate.snapshot().state === 'unavailable' ? noSound(apis.desktop) : null;
    const none = testSound(channel.screen) === 'none' ? `${channel.name} has no sound for any severity` : null;
    const silence = unavailable ?? screenSilent() ?? none;
    return {
      key: `test:${channel.id}`,
      kind: 'test',
      alert: null,
      status: `Test of ${channel.name} — no device is in trouble`,
      silence: silence ?? (owed ? clickFirst(apis.desktop) : null),
      heldBack: owed && silence === null,
      silenced: false,
    };
  };

  /**
   * Looks at everything again: what is due goes into a burst, and the strip,
   * the live regions and the tab say what is so now. Run on every change and,
   * while anything rings, every second. `timersLate`: this look is a tick that
   * came late, and so would any timer it sets.
   */
  function evaluate(timersLate = false): void {
    if (disposed) return;
    clearTimeout(gathering);
    gathering = undefined;
    const local = apis.localNow();
    lookedAt = local;
    const now = clock.now();
    const here = context();
    const heard = readHeard(memory);
    const marks = readSilenced(memory);
    const previous = store.getState();
    const settled: HeardMap = {};
    const passed: DoneSlot[] = [];
    const late: BurstItem[] = [];
    const ringing: RingingLine[] = [];
    let watch = false;

    /** Puts the slot that is due for an alert in the burst, or records why it passes in silence. */
    const consider = (alert: Alert, channel: ScreenChannel, known: Heard | undefined): void => {
      if (inDoubt(alert.id)) return;
      const slot = dueSlot(alert, channel.screen, now, known);
      if (slot === null || burst.has(slotKey(alert.id, slot))) return;
      if (unconfirmed(alert, slot)) {
        // One whose notice still waits for a click is owed that one sound.
        if (!heldBack.has(alert.id)) passed.push({ id: alert.id, slot, of: alert.notified_at });
        return;
      }
      if (silentBecause(alert.severity, channel, soundFor(alert, channel.screen)) !== null) {
        passed.push({ id: alert.id, slot, of: alert.notified_at });
        // Nor is one owed any more that waited for a click before the quiet began.
        heldBack.delete(alert.id);
        return;
      }
      if (apis.gate.snapshot().state !== 'running') {
        heldBack.set(alert.id, slot);
        return;
      }
      // Another tab plays it, and records it for this one.
      if (!apis.election.isSpeaker()) return;
      const item = slotItem(alert, channel, slot, slot === 0);
      // The two seconds of a burst gather what falls due together, and let
      // the strip name the alert before its first tone. A tab hidden for
      // minutes has no two seconds to give: its timers run once a minute, so
      // a burst set off by one of them would come a minute later, when the
      // slot is over. That one look finds all there is to gather, and the
      // strip is written before the first tone all the same.
      if (timersLate) late.push(item);
      else burst.add(item);
    };

    if (channelsKnown) {
      for (const alert of alerts.values()) {
        const channel = ringingChannel(alert, here);
        if (!channel) continue;
        // Watched even while it is snoozed or dismissed: a snooze ends, and
        // a slot begins, with no event.
        watch = true;
        const mark = marks[alert.id];
        if (snoozedAt(alert, now) || mark === 'dismissed') continue;
        const before = heardOf(alert, heard[alert.id]);
        // Not before this tab knows engine time: a tab that has just been
        // opened would put right by its own wrong clock what another tab has
        // recorded by the engine's.
        const known = clock.known ? settleHeard(alert, channel.screen, now, before) : before;
        if (known && known !== before) settled[alert.id] = known;
        if (!mark) consider(alert, channel, known);
        const { status, held } = statusOf(alert, channel, now, known, mark);
        ringing.push({
          key: alert.id,
          kind: 'ringing',
          alert,
          status,
          silence: null,
          heldBack: held,
          silenced: mark === 'silenced',
        });
      }
    }
    rewriteHeard(memory, settled);
    recordHeard(memory, passed, false, now, forgotten);

    const over: StripLine[] = [];
    for (const [id, entry] of resolved) {
      if (!stillUp(entry.until, RESOLVED_LINE_MS, local)) {
        resolved.delete(id);
        continue;
      }
      over.unshift({
        key: `resolved:${id}`,
        kind: 'resolved',
        alert: entry.alert,
        status: 'Resolved',
        silence: null,
        heldBack: false,
        silenced: false,
      });
    }
    if (test && !stillUp(test.until, TEST_LINE_MS, local)) test = null;
    dropped = dropped.filter((entry) => entry.at > local - RATE_WINDOW_MS && entry.at <= local);

    // What rings comes before what is over, whatever its severity was: the
    // line says what needs somebody, and a glance at it must not see green
    // while something waits behind it.
    const lines = [...(test ? [testLine(test)] : []), ...ringing.sort(byWorstThenNewest), ...over];
    watch ||= lines.length > 0 || dropped.length > 0;

    const fresh = lines.filter((line) => !shownSince.has(line.key));
    shownSince = new Map(lines.map((line) => [line.key, shownSince.get(line.key) ?? local]));
    const announcement =
      fresh.length > 0
        ? {
            id: ++announcementId,
            text: announce(fresh),
            assertive: fresh.some((line) => line.kind === 'ringing' && (line.alert?.severity === 'critical' || line.alert?.severity === 'high')),
          }
        : previous.announcement;
    firing ??= new Set(alerts.keys());
    const next: StripState = {
      lines: sameLines(lines, previous.lines) ? previous.lines : lines,
      ringing: ringing.length,
      dropped: new Set(dropped.flatMap((entry) => entry.ids)).size,
      announcement,
      firing,
    };
    if ((Object.keys(next) as (keyof StripState)[]).some((key) => next[key] !== previous[key])) store.setState(next);

    apis.attention?.update(ringing.length, prefs.title_mark);
    lookElsewhere();

    if (!watch) {
      clearInterval(ticker);
      ticker = undefined;
    } else if (ticker === undefined) {
      tickedAt = local;
      ticker = setInterval(tick, TICK_MS);
    }

    if (late.length === 0) return;
    if (burst.collecting) for (const item of late) burst.add(item);
    else flush(late);
  }

  /**
   * The look a change of one alert asks for: at once while there are few, or
   * none for a while; otherwise one look for all that changes in the next
   * tenth of a second. Nothing that has to stop waits for it (`hush`).
   */
  function lookSoon(): void {
    const since = apis.localNow() - lookedAt;
    // Less than nothing: this screen's clock was set back.
    if (alerts.size <= LOOKED_AT_ONCE || since >= GATHER_MS || since < 0) evaluate();
    else gathering ??= setTimeout(() => evaluate(), GATHER_MS - since);
  }

  function tick(): void {
    const local = apis.localNow();
    const timersLate = local - tickedAt > LATE_TICK_MS;
    noticeSleep();
    tickedAt = local;
    evaluate(timersLate);
  }

  /** Whatever comes first after a sleep — a tick, an event, a burst that was gathering — finds out that there was one. */
  function noticeSleep(): void {
    const local = apis.localNow();
    if (ticker === undefined || local - tickedAt <= SLEPT_MS) return;
    tickedAt = local;
    wakingUntil = local + WAKE_WAIT_MS;
    void rebuild();
  }

  /**
   * Somebody may have answered an alert while this computer slept: whoever
   * opens the lid must not be met by the siren of what a colleague has had in
   * hand for an hour. What an event has told of since is known.
   */
  const inDoubt = (alertId: string) => wakingUntil !== null && stillUp(wakingUntil, WAKE_WAIT_MS, apis.localNow()) && !touched.has(alertId);

  // --------------------------------------------------------------- playing

  /**
   * An item as it is to play now that its burst has come, or null when it is
   * not to play any more: two seconds can change a lot, the alert's severity
   * and with it its sound and its words among them.
   */
  const asItIsNow = (item: BurstItem, now: number, marks: SilenceMap, heard: HeardMap): BurstItem | null => {
    if (item.alertId === null || item.slot === null) return screenSilent() === null ? item : null;
    const alert = alerts.get(item.alertId);
    const channel = alert && ringingChannel(alert, context());
    if (!alert || !channel || inDoubt(alert.id) || snoozedAt(alert, now) || marks[alert.id]) return null;
    if (silentBecause(alert.severity, channel, soundFor(alert, channel.screen)) !== null) return null;
    if (!item.heldBack && dueSlot(alert, channel.screen, now, heardOf(alert, heard[alert.id])) !== item.slot) return null;
    // A sound held back and played late stands for the slot it is in now,
    // which must not ring again a moment later.
    const slot = item.heldBack ? Math.max(item.slot, slotAt(alert, channel.screen, now) ?? 0) : item.slot;
    // Switched off while a repeat was gathering; a notice that waited for a click is still news.
    if (item.kind === 'repeat' && unconfirmed(alert, slot)) return null;
    return slotItem(alert, channel, slot, item.kind === 'firing', item.heldBack);
  };

  function flush(items: readonly BurstItem[]): void {
    noticeSleep();
    const now = clock.now();
    const local = apis.localNow();
    const marks = readSilenced(memory);
    const heard = readHeard(memory);
    const wanted = canPlay() ? items.flatMap((item) => asItIsNow(item, now, marks, heard) ?? []) : [];
    const composed = composeBurst(wanted);
    const played = composed.sound === null || rate.allow(local, soundRank(composed.sound));
    /** The slots its alerts are done with, whether it was played or dropped. */
    const done: DoneSlot[] = wanted.flatMap(({ alertId, slot }) => {
      const alert = alertId === null ? undefined : alerts.get(alertId);
      return !alert || slot === null ? [] : [{ id: alert.id, slot, of: alert.notified_at }];
    });
    if (played) {
      player.play(composed, prefs);
      for (const { id } of done) {
        const alert = alerts.get(id);
        if (alert) ring(alert);
      }
    } else {
      dropped.push({ at: local, ids: wanted.flatMap(({ alertId }) => alertId ?? []) });
    }
    recordHeard(memory, done, played, now, forgotten);
    // Whatever changed in the meantime — a mute, a tab that took over, sound
    // that stopped running — is looked at again from the start.
    evaluate();
  }

  /** Once sound runs and this tab plays: each alert held back that still rings sounds once, and so does a test. */
  const flushHeldBack = (): void => {
    if (!canPlay() || (heldBack.size === 0 && !test?.owed)) return;
    const local = apis.localNow();
    // The strip has said for a while that sound waits, and somebody clicked:
    // it comes at once. Sound that began to run by itself, a moment after the
    // page did, may find a strip nobody has seen yet, and waits like any other.
    let atOnce = true;
    const heard = readHeard(memory);
    const items: BurstItem[] = [];
    for (const [id, slot] of heldBack) {
      const alert = alerts.get(id);
      const channel = alert && ringingChannel(alert, context());
      // It does not ring here any more, or another tab of this browser played it meanwhile.
      const known = alert && heardOf(alert, heard[id]);
      if (!alert || !channel || (known?.slot ?? -1) >= slot) continue;
      items.push(slotItem(alert, channel, slot, !known?.rang, true));
      atOnce &&= named(id, local);
    }
    heldBack.clear();
    if (test?.owed) {
      test.owed = false;
      const item = testItem(test.channel);
      // Not when it was announced so short a time ago that its burst is still to come.
      if (!burst.has(item.key)) items.push(item);
      atOnce &&= named(item.key, local);
    }
    if (atOnce) flush(items);
    else for (const item of items) burst.add(item);
  };

  /** Shows a system notification from the tab that plays — or, while no tab can play, from each (one per alert by its tag). */
  const fromSpeaker = (show: () => void) => {
    if (apis.election.isSpeaker()) {
      show();
      return;
    }
    void apis.election.speakerExists().then((exists) => {
      if (!exists && !disposed) show();
    });
  };

  // ------------------------------------------------------------- listening

  /** Asks for the channel list again for ids this screen has not read, once each. */
  const lookUp = (ids: Iterable<string>): void => {
    // The first list is on its way already.
    if (!channelsKnown) return;
    const unread = [...new Set(ids)].filter((id) => !channels.has(id) && !asked.has(id));
    if (unread.length === 0) return;
    for (const id of unread) asked.add(id);
    apis.refreshChannels();
  };

  /** Runs `decide` now and, if it cannot decide yet, again when the channels have been read. */
  const whenKnown = (decide: () => boolean): void => {
    if (decide()) return;
    const local = apis.localNow();
    pending = [...pending.filter((entry) => stillUp(entry.until, PENDING_MS, local)), { decide, until: local + PENDING_MS }];
  };

  const everyScreen = () => [...alerts.values()].flatMap((alert) => alert.screens);

  /** What an announcement asks of this screen besides its sound, which the schedule plays. */
  const notice = (event: AlertsChangedEvent, mark: SilenceMark | undefined): boolean => {
    const { alert } = event;
    if (event.notification === 'firing' && !alerts.has(alert.id)) return true;
    const decision = decideNotice(event, context());
    if (decision.kind === 'nothing') return event.notification === null || unknownScreens(alert, { channels }).length === 0;
    if (decision.kind === 'firing') {
      ring(alert);
      const silent = heldByChoice(alert.severity, decision.channel, decision.sound) !== null;
      // Somebody can have answered it while this tab found out whether another shows it.
      // Nor does one a person silenced or dismissed here call them back when
      // it is announced again.
      if (!mark) fromSpeaker(() => alerts.has(alert.id) && apis.notifier?.firing(alert, decision.channel, prefs, silent));
      return true;
    }
    if (mark === 'dismissed') return true;
    resolved.set(alert.id, { alert, until: apis.localNow() + RESOLVED_LINE_MS });
    // Nothing remembers for the other tabs that an end or a test was heard, as
    // it does for an alert's slots. So each tab gathers it, and the one that
    // has the role once its burst has come is heard: also when another tab
    // was clicked in between.
    // Critical alerts may sound in quiet hours where the channel keeps them;
    // that one is over is no reason to wake somebody a second time.
    const quiet = inQuietHours(decision.channel.screen.quiet, new Date(apis.localNow()));
    if (!mark && !quiet && silentBecause(alert.severity, decision.channel, decision.sound) === null) {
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
    return true;
  };

  /** An alert was announced once more: its line is named again, and no click is waited for on account of the earlier notice. */
  const startOver = (alertId: string): void => {
    shownSince.delete(alertId);
    heldBack.delete(alertId);
  };

  /** An alert was acknowledged or has resolved: nothing of it rings here any more. */
  const forget = (alertId: string): void => {
    if (alerts.delete(alertId)) firing = null;
    answered.add(alertId);
    if (answered.size > ANSWERED_KEPT) answered.delete(answered.values().next().value as string);
    arrived.delete(alertId);
    inBell.delete(alertId);
    hush(alertId);
    apis.notifier?.over(alertId);
  };

  const onAlertsChanged = (event: AlertsChangedEvent): void => {
    const { alert } = event;
    if (alert.state === 'firing' && answered.has(alert.id)) return;
    touched.add(alert.id);
    // Read before anything is forgotten: how the alert was left here decides
    // whether its end is shown and heard.
    const mark = readSilenced(memory)[alert.id];
    if (alert.state === 'firing') {
      if (!alerts.has(alert.id)) firing = null;
      if (announcedAgain(alerts.get(alert.id), alert)) startOver(alert.id);
      alerts.set(alert.id, alert);
      if (event.notification === 'firing') arrived.set(alert.id, alert.notified_at);
      if (snoozedAt(alert, clock.now())) hush(alert.id);
    } else {
      forget(alert.id);
    }
    lookUp(alert.screens);
    whenKnown(() => notice(event, mark));
    lookSoon();
  };

  const onTested = (event: NotifyScreenTestedEvent): void => {
    lookUp([event.channel_id]);
    whenKnown(() => {
      const channel = decideTest(event, context());
      if (!channel) return channels.has(event.channel_id);
      test = { channel, until: apis.localNow() + TEST_LINE_MS, owed: apis.gate.snapshot().state === 'waiting' && !elsewhere };
      fromSpeaker(() => apis.notifier?.test(channel, prefs, screenSilent() !== null));
      // A test is a person's deliberate act, so a channel's quiet hours do
      // not hold it back; this screen's mute does, when its burst has come.
      burst.add(testItem(channel));
      return true;
    });
    evaluate();
  };

  /** Reads what is firing and starts over from it. */
  const rebuild = async (): Promise<void> => {
    const mine = ++generation;
    clearTimeout(retry);
    touched.clear();
    let list: Alert[];
    try {
      list = await apis.rpc<Alert[]>('alerts.list', { state: 'firing', limit: 2000 });
    } catch {
      if (disposed || mine !== generation) return;
      // What is firing is not known, which is not the same as nothing. What
      // events say in the meantime stands, and the list is asked for again.
      retry = setTimeout(() => void rebuild(), retryMs);
      retryMs = Math.min(retryMs * 2, RETRY_MAX_MS);
      return;
    }
    if (disposed || mine !== generation) return;
    retryMs = RETRY_MIN_MS;
    wakingUntil = null;
    const next = new Map<string, Alert>();
    for (const alert of list) if (!answered.has(alert.id)) next.set(alert.id, alert);
    // An event that arrived while the list was on its way is newer than the
    // list. One that answered its alert is in `answered` already.
    for (const id of touched) {
      const fromEvent = alerts.get(id);
      if (fromEvent) next.set(id, fromEvent);
    }
    for (const id of alerts.keys()) {
      if (next.has(id)) continue;
      // It was answered or is over, and the event that said so was missed.
      hush(id);
      apis.notifier?.over(id);
    }
    for (const [id, alert] of next) if (announcedAgain(alerts.get(id), alert)) startOver(id);
    alerts = next;
    const ids = new Set(alerts.keys());
    firing = ids;
    pruneHeard(memory, ids);
    pruneSilenced(memory, ids);
    lookUp(everyScreen());
    evaluate();
  };

  /** Reads a person's own sound before it is needed, so that it is ready, and so that the settings can say when it does not play. */
  const readOwnSound = (): void => {
    const audio = apis.gate.context();
    if (audio && prefs.own_sound && apis.gate.snapshot().state === 'running') apis.ownSound(audio).catch(() => null);
  };

  const onGate = () => {
    apis.election.setCanPlay(apis.gate.snapshot().state === 'running');
    readOwnSound();
    flushHeldBack();
    evaluate();
  };

  const onElection = () => {
    flushHeldBack();
    evaluate();
  };

  const onStorage = (event: Event) => {
    const key = (event as StorageEvent).key;
    // Silenced in another tab, while this one is in the middle of its sound.
    if (key === SILENCED_KEY) for (const id of Object.keys(readSilenced(memory))) hush(id);
    // `key` is null when the whole storage was cleared.
    if (key === HEARD_KEY || key === SILENCED_KEY || key === null) evaluate();
  };

  /** Listens to a topic whose events are judged by engine time. */
  const judged = <T,>(topic: string, handler: (payload: T) => void) =>
    apis.subscribe(topic, (event) => {
      // This event's own time counts for judging it. Which listener hears an
      // event first depends on which page was open before this started.
      clock.observe(event.at);
      noticeSleep();
      handler(event.payload as T);
    });

  const onPress = () => apis.election.clicked();

  return {
    start(initial) {
      prefs = initial;
      stops.push(apis.subscribe('*', (event) => clock.observe(event.at)));
      stops.push(judged<AlertsChangedEvent>('alerts.changed', onAlertsChanged));
      stops.push(judged<NotifyScreenTestedEvent>('notify.screen_tested', onTested));
      stops.push(apis.subscribe('events.lagged', () => void rebuild()));
      stops.push(
        apis.onOnline(() => {
          apis.refreshChannels();
          void rebuild();
        }),
      );
      stops.push(apis.gate.subscribe(onGate));
      stops.push(apis.election.subscribe(onElection));
      if (apis.window) {
        apis.window.addEventListener('storage', onStorage);
        stops.push(() => apis.window?.removeEventListener('storage', onStorage));
      }
      if (!apis.desktop) {
        // `click` as well: a screen reader presses a button with nothing else.
        for (const type of ['pointerdown', 'keydown', 'click'] as const) {
          apis.target.addEventListener(type, onPress, { capture: true, passive: true });
          stops.push(() => apis.target.removeEventListener(type, onPress, { capture: true }));
        }
      }
      apis.gate.start({ desktop: apis.desktop, withoutClick: !apis.desktop && initial.start_without_click });
      apis.election.setCanPlay(apis.gate.snapshot().state === 'running');
      readOwnSound();
      void rebuild();
    },
    setChannels(rows) {
      if (rows === undefined) return;
      channels = screenChannels(rows);
      channelsKnown = true;
      lookUp(everyScreen());
      const local = apis.localNow();
      pending = pending.filter((entry) => stillUp(entry.until, PENDING_MS, local) && !entry.decide());
      evaluate();
    },
    setPrefs(next) {
      const before = prefs;
      prefs = next;
      if (screenSilent() !== null) player.hush();
      else if (before.speech && !next.speech) player.hushSpeech();
      apis.notifier?.settings(next, screenSilent() !== null);
      // Heard while the slider moves, not only from the next sound on.
      apis.gate.output(next.volume);
      if (before.own_sound !== next.own_sound) readOwnSound();
      evaluate();
    },
    setMonitored(on, again) {
      if (on === monitored && again === onAgainAt) return;
      monitored = on;
      onAgainAt = again;
      evaluate();
    },
    silence(alertId) {
      markSilenced(memory, alertId, 'silenced', forgotten);
      hush(alertId);
      evaluate();
    },
    dismiss(alertId) {
      markSilenced(memory, alertId, 'dismissed', forgotten);
      evaluate();
    },
    acknowledged(alertId) {
      forget(alertId);
      evaluate();
    },
    readAgain: () => void rebuild(),
    toLocal: (engineTime) => clock.toLocal(engineTime),
    dismissTest() {
      test = null;
      evaluate();
    },
    dispose() {
      disposed = true;
      for (const stop of stops.splice(0)) stop();
      burst.dispose();
      clearInterval(ticker);
      clearTimeout(gathering);
      clearTimeout(retry);
      player.hush();
      apis.attention?.dispose();
      apis.notifier?.dispose();
      apis.election.dispose();
      store.setState(NOTHING);
    },
  };
}
