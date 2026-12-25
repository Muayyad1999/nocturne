/**
 * One tab plays (`docs/dev/spec-local-alerts.md`, "One tab plays"): a person
 * with three tabs open hears one sound.
 *
 * A tab asks for the Web Lock `nocturne.screen.speaker` once its audio runs —
 * a tab that cannot play yet must not hold the lock while another could. The
 * holder plays, speaks and shows browser notifications; every tab shows the
 * strip, the tab mark and the bell. A tab that has just been clicked takes
 * the lock over (`steal`), so the tab a person last used plays; the tab that
 * lost it asks again and waits. Web Locks exist only in a secure context;
 * over plain HTTP the tabs elect over a `BroadcastChannel` instead, and where
 * neither exists every tab plays. The desktop application has one window and
 * elects nothing.
 *
 * What has been played is shared between the tabs in `localStorage`, so a tab
 * that takes over does not play again what another tab played; so is what a
 * person silenced or dismissed here.
 */

import { useSyncExternalStore } from 'react';
import { useConnection } from '@/api/connection';
import type { Heard } from './schedule';

export const SPEAKER_LOCK = 'nocturne.screen.speaker';
export const ELECTION_CHANNEL = 'nocturne.screen';
export const HEARD_KEY = 'nocturne.screen.heard';
export const SILENCED_KEY = 'nocturne.screen.silenced';

/** How often a tab says it is there over a `BroadcastChannel`, and how long until one that stopped is forgotten. */
export const HEARTBEAT_MS = 1_000;
export const PEER_TIMEOUT_MS = 3_500;

/**
 * `locks`: the Web Lock; `broadcast`: a heartbeat over a `BroadcastChannel`
 * (plain HTTP); `every_tab`: neither exists, every tab plays; `desktop`: one
 * window, nothing to elect.
 */
export type ElectionMode = 'desktop' | 'locks' | 'broadcast' | 'every_tab';

export interface ElectionApis {
  desktop: boolean;
  /** `navigator.locks`: only in a secure context. */
  locks: LockManager | undefined;
  BroadcastChannel: typeof BroadcastChannel | undefined;
  /** This tab's id, for the heartbeat. */
  id: string;
  now: () => number;
}

export interface Election {
  readonly mode: ElectionMode;
  /** Whether this tab is the one that plays, speaks and notifies. */
  isSpeaker(): boolean;
  /** Whether any tab is (with the lock, a tab may hold none while no tab's audio runs). */
  speakerExists(): Promise<boolean>;
  /** This tab's audio runs (or stopped running). */
  setCanPlay(canPlay: boolean): void;
  /** This tab was just clicked or typed in. */
  clicked(): void;
  subscribe(listener: () => void): () => void;
  dispose(): void;
}

export function electionMode(apis: Pick<ElectionApis, 'desktop' | 'locks' | 'BroadcastChannel'>): ElectionMode {
  if (apis.desktop) return 'desktop';
  if (apis.locks) return 'locks';
  if (apis.BroadcastChannel) return 'broadcast';
  return 'every_tab';
}

export function createElection(apis: ElectionApis): Election {
  const mode = electionMode(apis);
  const listeners = new Set<() => void>();
  const notify = () => {
    for (const listener of [...listeners]) listener();
  };
  const common = {
    mode,
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
  };

  if (mode === 'desktop' || mode === 'every_tab') {
    return {
      ...common,
      isSpeaker: () => true,
      speakerExists: async () => true,
      setCanPlay() {},
      clicked() {},
      dispose() {},
    };
  }
  if (mode === 'locks') return { ...common, ...lockElection(apis.locks!, notify) };
  return { ...common, ...broadcastElection(apis.BroadcastChannel!, apis, notify) };
}

type Behaviour = Omit<Election, 'mode' | 'subscribe'>;

function lockElection(locks: LockManager, notify: () => void): Behaviour {
  let canPlay = false;
  let holding = false;
  let disposed = false;
  /** A click that came before this tab's audio ran: it takes the lock once it can. */
  let clickedWhileUnable = false;
  /** The request in flight; a newer one makes an older one's outcome irrelevant. */
  let current: { abort: AbortController; release: () => void } | null = null;

  const ask = (steal: boolean) => {
    current?.abort.abort();
    current?.release();
    const abort = new AbortController();
    let release = () => {};
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    const mine = { abort, release: () => release() };
    current = mine;
    // `steal` and `signal` cannot be given together.
    const options: LockOptions = steal ? { steal: true } : { signal: abort.signal };
    locks
      .request(SPEAKER_LOCK, options, async () => {
        if (current !== mine) return;
        holding = true;
        notify();
        await held;
      })
      .then(
        () => {
          if (current !== mine) return;
          holding = false;
          current = null;
          notify();
        },
        () => {
          // Taken over by a tab that was clicked, or withdrawn: ask again and wait.
          if (current !== mine) return;
          holding = false;
          current = null;
          notify();
          if (canPlay && !disposed) ask(false);
        },
      );
  };

  const releaseAll = () => {
    const was = holding;
    current?.abort.abort();
    current?.release();
    current = null;
    holding = false;
    if (was) notify();
  };

  return {
    isSpeaker: () => holding,
    speakerExists: async () => {
      if (holding) return true;
      try {
        const state = await locks.query();
        return (state.held ?? []).some((lock) => lock.name === SPEAKER_LOCK);
      } catch {
        return false;
      }
    },
    setCanPlay(next) {
      if (next === canPlay) return;
      canPlay = next;
      if (!canPlay) {
        releaseAll();
        return;
      }
      ask(clickedWhileUnable);
      clickedWhileUnable = false;
    },
    clicked() {
      if (!canPlay) {
        clickedWhileUnable = true;
        return;
      }
      if (!holding) ask(true);
    },
    dispose() {
      disposed = true;
      releaseAll();
    },
  };
}

interface Beat {
  id: string;
  canPlay: boolean;
  clickedAt: number;
  gone?: boolean;
}

/**
 * Of the tabs whose audio runs, the one clicked last plays, else the one with
 * the lowest id; while none can play, the lowest id holds the role, so that
 * one tab still shows browser notifications.
 */
export function electFrom(tabs: readonly Omit<Beat, 'gone'>[]): string | null {
  const able = tabs.filter((tab) => tab.canPlay);
  const pool = able.length > 0 ? able : tabs;
  let best: Omit<Beat, 'gone'> | null = null;
  for (const tab of pool) {
    if (
      best === null ||
      tab.clickedAt > best.clickedAt ||
      (tab.clickedAt === best.clickedAt && tab.id < best.id)
    ) {
      best = tab;
    }
  }
  return best?.id ?? null;
}

function broadcastElection(
  Channel: typeof BroadcastChannel,
  apis: Pick<ElectionApis, 'id' | 'now'>,
  notify: () => void,
): Behaviour {
  const channel = new Channel(ELECTION_CHANNEL);
  const self: Beat = { id: apis.id, canPlay: false, clickedAt: 0 };
  const peers = new Map<string, Beat & { seen: number }>();
  let speaker: string | null = self.id;

  const recount = () => {
    const now = apis.now();
    for (const [id, peer] of peers) if (peer.seen < now - PEER_TIMEOUT_MS) peers.delete(id);
    const next = electFrom([self, ...peers.values()]);
    if (next !== speaker) {
      speaker = next;
      notify();
    }
  };
  const beat = () => channel.postMessage({ ...self });

  channel.onmessage = (event: MessageEvent) => {
    const data = event.data as Partial<Beat> | null;
    if (!data || typeof data.id !== 'string' || data.id === self.id) return;
    if (data.gone) peers.delete(data.id);
    else peers.set(data.id, { id: data.id, canPlay: Boolean(data.canPlay), clickedAt: Number(data.clickedAt) || 0, seen: apis.now() });
    recount();
  };
  const timer = setInterval(() => {
    beat();
    recount();
  }, HEARTBEAT_MS);
  beat();

  return {
    isSpeaker: () => speaker === self.id,
    speakerExists: async () => true,
    setCanPlay(canPlay) {
      if (self.canPlay === canPlay) return;
      self.canPlay = canPlay;
      beat();
      recount();
    },
    clicked() {
      self.clickedAt = apis.now();
      beat();
      recount();
    },
    dispose() {
      clearInterval(timer);
      channel.postMessage({ ...self, gone: true });
      channel.close();
    },
  };
}

/** This browser's own election. */
export function browserElection(desktop: boolean): Election {
  const scope = globalThis as { navigator?: Navigator; BroadcastChannel?: typeof BroadcastChannel; crypto?: Crypto };
  return createElection({
    desktop,
    locks: (scope.navigator as { locks?: LockManager } | undefined)?.locks,
    BroadcastChannel: scope.BroadcastChannel,
    id: scope.crypto?.randomUUID?.() ?? `${Date.now()}-${Math.random()}`,
    now: Date.now,
  });
}

/** How the tabs of this browser decide which one plays; the settings say when every tab does. */
export function useElectionMode(): ElectionMode {
  const desktop = useConnection((connection) => connection.transport === 'tauri');
  const browser = useSyncExternalStore(
    () => () => {},
    () => {
      const scope = globalThis as { navigator?: Navigator; BroadcastChannel?: typeof BroadcastChannel };
      return electionMode({
        desktop: false,
        locks: (scope.navigator as { locks?: LockManager } | undefined)?.locks,
        BroadcastChannel: scope.BroadcastChannel,
      });
    },
  );
  return desktop ? 'desktop' : browser;
}

// ------------------------------------------------- shared between the tabs

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value);

function readJson(storage: Storage | undefined, key: string): Record<string, unknown> {
  try {
    const raw = storage?.getItem(key);
    const value: unknown = raw == null ? null : JSON.parse(raw);
    return isRecord(value) ? value : {};
  } catch {
    return {};
  }
}

function writeJson(storage: Storage | undefined, key: string, value: unknown): void {
  try {
    storage?.setItem(key, JSON.stringify(value));
  } catch {
    // Storage full or switched off: this tab still knows; others may play it again.
  }
}

/** Alert id → what this screen has done about it. */
export type HeardMap = Record<string, Heard>;

export function readHeard(storage: Storage | undefined): HeardMap {
  const heard: HeardMap = {};
  for (const [id, value] of Object.entries(readJson(storage, HEARD_KEY))) {
    if (!isRecord(value)) continue;
    const { slot, rang, at } = value;
    if (typeof slot !== 'number' || typeof rang !== 'number' || !(at === null || typeof at === 'number')) continue;
    heard[id] = { slot, rang, at };
  }
  return heard;
}

/**
 * Records that this screen is done with slot `slot` of an alert — `played`
 * if it sounded, otherwise passed in silence. Read and written in one go, so
 * what another tab recorded in the meantime is kept.
 */
export function recordHeard(storage: Storage | undefined, id: string, slot: number, played: boolean, at: number): Heard {
  const heard = readHeard(storage);
  const before = heard[id];
  const next: Heard = {
    slot: Math.max(before?.slot ?? -1, slot),
    rang: (before?.rang ?? 0) + (played ? 1 : 0),
    at: played ? at : (before?.at ?? null),
  };
  heard[id] = next;
  writeJson(storage, HEARD_KEY, heard);
  return next;
}

/** Forgets alerts that no longer ring. */
export function pruneHeard(storage: Storage | undefined, ringing: ReadonlySet<string>): void {
  const heard = readHeard(storage);
  const kept = Object.fromEntries(Object.entries(heard).filter(([id]) => ringing.has(id)));
  if (Object.keys(kept).length !== Object.keys(heard).length) writeJson(storage, HEARD_KEY, kept);
}

/** `silenced`: its repeats stop here; `dismissed`: it also left this screen's strip. Until it resolves. */
export type SilenceMark = 'silenced' | 'dismissed';

export function readSilenced(storage: Storage | undefined): Record<string, SilenceMark> {
  const marks: Record<string, SilenceMark> = {};
  for (const [id, value] of Object.entries(readJson(storage, SILENCED_KEY))) {
    if (value === 'silenced' || value === 'dismissed') marks[id] = value;
  }
  return marks;
}

export function markSilenced(storage: Storage | undefined, id: string, mark: SilenceMark | null): void {
  const marks = readSilenced(storage);
  if (mark === null) delete marks[id];
  else marks[id] = mark;
  writeJson(storage, SILENCED_KEY, marks);
}

/** Forgets the marks of alerts that are no longer firing. */
export function pruneSilenced(storage: Storage | undefined, firing: ReadonlySet<string>): void {
  const marks = readSilenced(storage);
  const kept = Object.fromEntries(Object.entries(marks).filter(([id]) => firing.has(id)));
  if (Object.keys(kept).length !== Object.keys(marks).length) writeJson(storage, SILENCED_KEY, kept);
}
