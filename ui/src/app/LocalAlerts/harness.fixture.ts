/**
 * A screen for tests: the real runtime, decisions, schedule, bursts, gate and
 * speaker, with stand-ins for the engine (events and `alerts.list`), the
 * browser's audio and speech, and the tabs' shared storage. Tests only.
 *
 * Alerts and channels are shaped as a running `nocturne-server` answered
 * them (`alerts.raise`, `notify.channels.list`; recorded for this delivery's
 * report); the values are synthetic.
 */

import { EventHub } from '@/api/events';
import type { Alert, AlertsChangedEvent, ChannelRow, QuietHours, ScreenSettings } from '@/api/types/monitor';
import type { BrowserNotifier } from './browserNotify';
import { createElection, type Election } from './election';
import { fakeActivation, fakeAudio, fakeSpeech, fakeStorage, LOCAL_VOICE } from './fakes.fixture';
import { createGate } from './gate';
import { DEFAULT_PREFS } from './prefs';
import { createRuntime, createStripStore, type StripStore } from './runtime';
import { createSpeaker } from './speech';
import type { ThisScreenPrefs } from './types';

/** 5 December 2026, 03:00 on the engine's clock. */
export const T0 = Date.UTC(2026, 11, 5, 3, 0, 0);

export const DEFAULT_SCREEN: ScreenSettings = {
  sounds: { critical: 'siren', high: 'alarm', medium: 'double', low: 'chime', info: 'none' },
  resolved: 'chime',
  repeat_every_s: 60,
  repeat_max: 10,
  repeat_min_severity: 'critical',
  speak: false,
  include_device: false,
  include_title: false,
  system_notification: 'away',
  quiet: null,
};

/** A screen channel as `notify.channels.list` answers it. */
export function screenChannel(id: string, patch: Partial<ChannelRow> = {}, screen: Partial<ScreenSettings> = {}): ChannelRow {
  return {
    id,
    name: id === 'builtin.screens' ? 'Nocturne screens' : id,
    kind: 'screen',
    enabled: true,
    min_severity: 'high',
    email: null,
    own_network: false,
    has_secret: false,
    last_sent_at: null,
    last_error: null,
    created_at: T0 - 86_400_000,
    updated_at: T0 - 86_400_000,
    builtin: id === 'builtin.screens',
    refused: null,
    locked: false,
    held: 0,
    ...patch,
    screen: { ...DEFAULT_SCREEN, ...screen },
  };
}

/** Quiet every day from half an hour before `T0` until half an hour after it, on this screen's own clock, whatever its time zone. */
export function quietAroundT0(keep: QuietHours['keep']): QuietHours {
  const clock = (at: number) => {
    const date = new Date(at);
    return `${String(date.getHours()).padStart(2, '0')}:${String(date.getMinutes()).padStart(2, '0')}`;
  };
  const half = 30 * 60_000;
  return { from: clock(T0 - half), to: clock(T0 + half), days: ['mon', 'tue', 'wed', 'thu', 'fri', 'sat', 'sun'], keep };
}

let counter = 0;

/** A firing alert announced to the built-in screen channel at `notified_at`. */
export function firing(patch: Partial<Alert> = {}): Alert {
  counter += 1;
  const at = patch.notified_at ?? Date.now();
  return {
    id: `alert${counter}`,
    rule_id: 'builtin.device_down',
    rule_name: 'Device down',
    device_id: `d${counter}`,
    device: `SW${counter}`,
    instance: null,
    severity: 'critical',
    state: 'firing',
    title: `SW${counter} is not answering`,
    detail: 'synthetic: no reply to 5 pings',
    value: null,
    started_at: at,
    last_seen_at: at,
    resolved_at: null,
    acked_at: null,
    acked_by: null,
    ack_note: null,
    snoozed_until: null,
    count: 1,
    muted_by_maintenance: false,
    notified_at: at,
    notify: null,
    lab: false,
    dedup_key: `rule:builtin.device_down:d${counter}:`,
    screens: ['builtin.screens'],
    ...patch,
  };
}

export interface HarnessOptions {
  desktop?: boolean;
  /** Whether this browser lets an audio context run (after a click, in a browser). */
  allowed?: boolean;
  prefs?: Partial<ThisScreenPrefs>;
  channels?: ChannelRow[];
  /** What `alerts.list {state: firing}` answers. */
  firing?: Alert[];
  election?: Election;
  /** Null: this browser offers none. */
  storage?: Storage | null;
  notifier?: BrowserNotifier | null;
  store?: StripStore;
  /** This screen's clock minus the engine's. */
  skewMs?: number;
  /** This screen's own sound, as its database answers it. */
  ownSound?: () => Promise<AudioBuffer | null>;
  /** The browser has no Web Audio at all. */
  noAudio?: boolean;
  /** Lines are said for as long as nobody stops them, instead of ending at once. */
  endlessSpeech?: boolean;
  /** Where the tabs hear of each other's writes to the storage. */
  window?: EventTarget;
}

export function screenHarness(options: HarnessOptions = {}) {
  const desktop = options.desktop ?? false;
  const hub = new EventHub();
  const audio = fakeAudio({ allowed: options.allowed ?? true });
  const activation = fakeActivation();
  const target = new EventTarget();
  const gate = createGate({
    AudioContext: options.noAudio ? undefined : audio.Context,
    userActivation: desktop ? undefined : activation,
    getAutoplayPolicy: undefined,
    target,
  });
  const speech = fakeSpeech([LOCAL_VOICE], { endless: options.endlessSpeech });
  const store = options.store ?? createStripStore();
  const storage = options.storage === undefined ? fakeStorage() : options.storage;
  const bells: Alert[] = [];
  const calls: { method: string; params: unknown }[] = [];
  let list = options.firing ?? [];
  let listFails = false;
  let listTakes = 0;
  let refreshes = 0;
  let online: () => void = () => {};
  let skew = options.skewMs ?? 0;
  const prefs: ThisScreenPrefs = { ...DEFAULT_PREFS, ...options.prefs };
  let channels = options.channels ?? [screenChannel('builtin.screens')];
  const election =
    options.election ??
    createElection({ desktop, locks: undefined, BroadcastChannel: undefined, id: 'tab', now: () => Date.now() });

  const runtime = createRuntime(
    {
      rpc: async <T,>(method: string, params?: unknown): Promise<T> => {
        calls.push({ method, params });
        if (method === 'alerts.list') {
          if (listFails) throw new Error('the engine is busy');
          const answer = list as T;
          if (listTakes > 0) await new Promise((resolve) => setTimeout(resolve, listTakes));
          return answer;
        }
        throw new Error(`the harness has no answer for ${method}`);
      },
      subscribe: (topic, handler) => hub.subscribe(topic, handler),
      onOnline: (callback) => {
        online = callback;
        return () => {};
      },
      refreshChannels: () => {
        refreshes += 1;
      },
      // This screen's clock runs `skew` ahead of the engine's.
      localNow: () => Date.now() + skew,
      desktop,
      gate,
      speaker: createSpeaker(speech.apis),
      election,
      attention: null,
      notifier: options.notifier ?? null,
      storage: storage ?? undefined,
      ownSound: options.ownSound ?? (async () => null),
      bell: (alert) => void bells.push(alert),
      target,
      window: options.window ?? null,
    },
    store,
  );

  const emit = (topic: string, payload: unknown) => hub.dispatch({ topic, payload, at: Date.now() });

  return {
    hub,
    audio,
    activation,
    target,
    gate,
    speech,
    store,
    /** The storage given, or the one made for this screen. */
    storage: storage as Storage,
    bells,
    calls,
    runtime,
    election,
    prefs,
    get refreshes() {
      return refreshes;
    },
    /** Starts the screen with its channels; the caller lets timers run. */
    start(): void {
      runtime.start({ ...prefs });
      runtime.setChannels(channels);
    },
    /** Starts the screen before the engine has answered which channels there are. */
    startWithoutChannels(): void {
      runtime.start({ ...prefs });
      runtime.setChannels(undefined);
    },
    /** What `alerts.list` answers from now on, and how long that takes; null: it fails. */
    setList(alerts: Alert[] | null, takes = 0) {
      listFails = alerts === null;
      list = alerts ?? [];
      listTakes = takes;
    },
    /** What `notify.channels.list` answers from now on. */
    setChannels(rows: ChannelRow[]) {
      channels = rows;
      runtime.setChannels(rows);
    },
    setPrefs(patch: Partial<ThisScreenPrefs>) {
      Object.assign(prefs, patch);
      runtime.setPrefs({ ...prefs });
    },
    /** The event stream opens again after a break. */
    reconnect: () => online(),
    /** Somebody, or a time server, sets this screen's clock: it is now this far ahead of the engine's. */
    setSkew(ms: number) {
      skew = ms;
    },
    emit,
    /** The engine announces `alert` (its firing notice). */
    announce(alert: Alert) {
      emit('alerts.changed', { alert, notification: 'firing' } satisfies AlertsChangedEvent);
    },
    change(alert: Alert, notification: AlertsChangedEvent['notification'] = null) {
      emit('alerts.changed', { alert, notification } satisfies AlertsChangedEvent);
    },
    /** A click anywhere on the page. */
    click() {
      activation.use();
      target.dispatchEvent(new Event('pointerdown'));
    },
    lines: () => store.getState().lines,
    status: (alertId: string) => store.getState().lines.find((line) => line.key === alertId)?.status,
    /** The frequencies scheduled so far. */
    frequencies: () => audio.frequencies(),
    /** How many sounds have started, counted by their first notes. */
    sirens: () => audio.frequencies().filter((frequency, index, all) => frequency === 960 && all[index + 1] === 770).length / 4,
  };
}

export type Harness = ReturnType<typeof screenHarness>;
