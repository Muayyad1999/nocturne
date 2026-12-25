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
 * neither exists, or the browser refuses both, every tab plays. The desktop
 * application has one window and elects nothing.
 *
 * What has been played is shared between the tabs too (`memory.ts`), so a tab
 * that takes over does not play again what another tab played.
 */

import { create } from 'zustand';
import { useConnection } from '@/api/connection';

export const SPEAKER_LOCK = 'nocturne.screen.speaker';
export const ELECTION_CHANNEL = 'nocturne.screen';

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
  /** Calls back when this tab is closed or left, so that the others need not wait to find out. */
  onLeave?: (callback: () => void) => () => void;
}

export interface Election {
  /** How the tabs decide. It can change once: a browser may have an API and refuse to let the page use it. */
  readonly mode: ElectionMode;
  /** Whether this tab is the one that plays, speaks and notifies. */
  isSpeaker(): boolean;
  /** Whether any tab is (with the lock, a tab may hold none while no tab's audio runs). */
  speakerExists(): Promise<boolean>;
  /** Whether another tab of this browser is the one, and its audio runs: then nothing waits for a click on this one. */
  playsElsewhere(): Promise<boolean>;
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

type Behaviour = Omit<Election, 'mode' | 'subscribe'>;

/** Nothing is elected: this tab plays. */
const PLAYS: Behaviour = {
  isSpeaker: () => true,
  speakerExists: async () => true,
  playsElsewhere: async () => false,
  setCanPlay() {},
  clicked() {},
  dispose() {},
};

export function createElection(apis: ElectionApis): Election {
  const listeners = new Set<() => void>();
  const notify = () => {
    for (const listener of [...listeners]) listener();
  };
  let mode = electionMode(apis);
  let canPlay = false;

  const withoutLocks = (): Behaviour => {
    mode = electionMode({ ...apis, locks: undefined });
    if (!apis.BroadcastChannel) return PLAYS;
    try {
      return broadcastElection(apis.BroadcastChannel, apis, notify);
    } catch {
      mode = 'every_tab';
      return PLAYS;
    }
  };

  let behaviour: Behaviour = PLAYS;
  if (mode === 'broadcast') behaviour = withoutLocks();
  else if (mode === 'locks') {
    behaviour = lockElection(apis.locks as LockManager, notify, () => {
      behaviour = withoutLocks();
      behaviour.setCanPlay(canPlay);
      notify();
    });
  }

  return {
    get mode() {
      return mode;
    },
    isSpeaker: () => behaviour.isSpeaker(),
    speakerExists: () => behaviour.speakerExists(),
    playsElsewhere: () => behaviour.playsElsewhere(),
    setCanPlay(next) {
      canPlay = next;
      behaviour.setCanPlay(next);
    },
    clicked: () => behaviour.clicked(),
    subscribe(listener) {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
    dispose: () => behaviour.dispose(),
  };
}

/** Whether a lock request ended because it was withdrawn or its lock was taken over, and not because locks are refused. */
function takenOver(error: unknown): boolean {
  return error instanceof DOMException && error.name === 'AbortError';
}

function lockElection(locks: LockManager, notify: () => void, onRefused: () => void): Behaviour {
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
        (error: unknown) => {
          if (current !== mine) return;
          holding = false;
          current = null;
          if (disposed) return;
          if (!takenOver(error)) {
            // The browser has locks and does not let this page use them (site
            // data blocked). Asking again would be refused again, at once and
            // for ever; the tabs elect without.
            onRefused();
            return;
          }
          notify();
          // Taken over by a tab that was clicked: ask again and wait.
          if (canPlay) ask(false);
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

  /** Only a tab whose audio runs asks for the lock, so whoever holds it plays. */
  const held = async () => {
    try {
      const state = await locks.query();
      return (state.held ?? []).some((lock) => lock.name === SPEAKER_LOCK);
    } catch {
      return false;
    }
  };

  return {
    isSpeaker: () => holding,
    speakerExists: async () => holding || held(),
    playsElsewhere: async () => !holding && held(),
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

/**
 * The tabs tell each other that they are there. A tab hidden for some minutes
 * has its timers run once a minute, so its own heartbeat falls silent while
 * it is as much there as ever, and may be the one that plays; a message from
 * another tab still reaches it at once. So a tab answers a heartbeat unless
 * it has just sent one, and a tab is taken for gone only when it did neither
 * around this one's last. By time alone, two hidden tabs would each forget
 * the other every minute, and both would play.
 */
function broadcastElection(
  Channel: typeof BroadcastChannel,
  apis: Pick<ElectionApis, 'id' | 'now' | 'onLeave'>,
  notify: () => void,
): Behaviour {
  const channel = new Channel(ELECTION_CHANNEL);
  const self: Beat = { id: apis.id, canPlay: false, clickedAt: 0 };
  const peers = new Map<string, Beat & { seen: number }>();
  let speaker: string | null = self.id;
  let beatAt = 0;

  const recount = () => {
    const next = electFrom([self, ...peers.values()]);
    if (next === speaker) return;
    speaker = next;
    notify();
  };

  const beat = () => {
    beatAt = apis.now();
    channel.postMessage({ ...self });
  };

  const forgetTheGone = () => {
    const now = apis.now();
    for (const [id, peer] of peers) {
      if (peer.seen < beatAt - HEARTBEAT_MS && peer.seen < now - PEER_TIMEOUT_MS) peers.delete(id);
    }
  };

  const leave = () => channel.postMessage({ ...self, gone: true });

  channel.onmessage = (event: MessageEvent) => {
    const data = event.data as Partial<Beat> | null;
    if (!data || typeof data.id !== 'string' || data.id === self.id) return;
    if (data.gone) peers.delete(data.id);
    else {
      const now = apis.now();
      peers.set(data.id, { id: data.id, canPlay: Boolean(data.canPlay), clickedAt: Number(data.clickedAt) || 0, seen: now });
      if (now - beatAt >= HEARTBEAT_MS) beat();
    }
    recount();
  };
  const timer = setInterval(() => {
    // Judged by what came back for the last heartbeat, before the next is sent.
    forgetTheGone();
    beat();
    recount();
  }, HEARTBEAT_MS);
  const stopLeaving = apis.onLeave?.(leave);
  beat();

  return {
    isSpeaker: () => speaker === self.id,
    speakerExists: async () => true,
    playsElsewhere: async () => speaker !== null && Boolean(peers.get(speaker)?.canPlay),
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
      stopLeaving?.();
      leave();
      channel.close();
    },
  };
}

function browserApis() {
  const scope = globalThis as { navigator?: Navigator; BroadcastChannel?: typeof BroadcastChannel };
  return {
    locks: (scope.navigator as { locks?: LockManager } | undefined)?.locks,
    BroadcastChannel: scope.BroadcastChannel,
  };
}

/** How the page's own election works, once there is one. */
const usePageMode = create<{ mode: ElectionMode | null }>(() => ({ mode: null }));

/** This browser's own election. */
export function browserElection(desktop: boolean): Election {
  const election = createElection({
    desktop,
    ...browserApis(),
    // `randomUUID` exists only in a secure context, which plain HTTP is not.
    id: globalThis.crypto?.randomUUID?.() ?? `${Date.now()}-${Math.random()}`,
    now: Date.now,
    onLeave: (callback) => {
      window.addEventListener('pagehide', callback);
      return () => window.removeEventListener('pagehide', callback);
    },
  });
  const say = () => usePageMode.setState({ mode: election.mode });
  say();
  election.subscribe(say);
  return election;
}

/** How the tabs of this browser decide which one plays; the settings say when every tab does. */
export function useElectionMode(): ElectionMode {
  const desktop = useConnection((connection) => connection.transport === 'tauri');
  const page = usePageMode((state) => state.mode);
  return page ?? electionMode({ desktop, ...browserApis() });
}
