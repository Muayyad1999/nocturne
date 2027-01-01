/**
 * The sound gate: whether this page may make sound yet
 * (`docs/dev/spec-local-alerts.md`, "Before the first click").
 *
 * Browsers refuse to play sound, and Chromium also to speak, until the person
 * has clicked or pressed a key on the page. Nocturne does not try to get
 * round that. In a browser no `AudioContext` exists before then — making one
 * makes Chromium log a warning — unless the browser already says the page has
 * been used (`navigator.userActivation.hasBeenActive`), or this screen asked
 * to play without waiting for a click and the browser's autoplay policy does
 * not say no. The first click, tap or key anywhere on the page, heard in the
 * capture phase and passively so no control loses it, makes or resumes the
 * context inside that event. In the desktop application the WebView allows
 * sound without a click, so the context is made at start; if it does not
 * run there either, the screen says so the same way.
 */

import { createOutput, setVolume, type Output } from './synth';

export type GateState = 'unavailable' | 'waiting' | 'running';

/**
 * Why sound waits: no click yet (`click`), or this browser would not let the
 * page play before one although this screen asked it to (`policy`).
 */
export type WaitReason = 'click' | 'policy';

export interface GateSnapshot {
  state: GateState;
  /** Set while `state` is `waiting`. */
  reason: WaitReason | null;
}

/** What the gate uses of the browser, passed in so tests can stand in for it. */
export interface GateApis {
  /** The constructor, or undefined where the browser has no Web Audio. */
  AudioContext: (new () => AudioContext) | undefined;
  /** `navigator.userActivation`, where the browser has it (not Firefox before 120). */
  userActivation: Pick<UserActivation, 'hasBeenActive' | 'isActive'> | undefined;
  /** `navigator.getAutoplayPolicy`, where the browser has it (Firefox). */
  getAutoplayPolicy: ((type: 'audiocontext') => string) | undefined;
  /** Where clicks and keys are heard: the document. */
  target: Pick<EventTarget, 'addEventListener' | 'removeEventListener'>;
}

export interface StartOptions {
  /** The desktop application, whose WebView allows sound without a click. */
  desktop: boolean;
  /** This screen's "Play sound without waiting for a click". */
  withoutClick: boolean;
}

export interface Gate {
  snapshot(): GateSnapshot;
  /** The page's audio context, once one has been made. */
  context(): AudioContext | null;
  /** The gain node every sound goes through, now at `volume` percent, while sound can play; otherwise null. */
  output(volume: number): Output | null;
  /** Decides, once, whether to make the context now or wait for a click. */
  start(options: StartOptions): void;
  /**
   * Makes or resumes the context. Call it from inside a click or a key press,
   * where the browser allows it; it answers the state that follows.
   */
  unlock(): Promise<GateState>;
  /**
   * Whether this browser refused sound when the page was loaded, although this
   * screen asked to play without a click. It stays so until the page is loaded
   * again: a click lets sound in, and the next load would wait for one again.
   */
  refusedAtLoad(): boolean;
  subscribe(listener: () => void): () => void;
}

/**
 * The events that can carry a user activation: a mouse's press, a touch's
 * release, a key — and a click alone, which is all there is when a screen
 * reader presses a button.
 */
const GESTURES = ['pointerdown', 'pointerup', 'keydown', 'click'] as const;

/** How long a context gets to report that it runs before the screen says it does not. */
export const SETTLE_MS = 1_000;

const settle = () => new Promise<void>((done) => setTimeout(done, SETTLE_MS));

export function createGate(apis: GateApis): Gate {
  let context: AudioContext | null = null;
  let output: Output | null = null;
  let snapshot: GateSnapshot = apis.AudioContext
    ? { state: 'waiting', reason: 'click' }
    : { state: 'unavailable', reason: null };
  let started = false;
  let refusedAtLoad = false;
  /** Somebody has clicked or pressed a key, or the gate was asked to open from a click. */
  let pressed = false;
  const listeners = new Set<() => void>();

  const set = (next: GateSnapshot) => {
    if (next.state === snapshot.state && next.reason === snapshot.reason) return;
    snapshot = next;
    for (const listener of [...listeners]) listener();
  };

  const onGesture = () => void unlock();

  /** Waits for the next click or key (heard once, however often this is called). */
  const wait = (reason: WaitReason) => {
    for (const type of GESTURES) apis.target.addEventListener(type, onGesture, { capture: true, passive: true });
    if (reason === 'policy') refusedAtLoad = true;
    set({ state: 'waiting', reason });
  };

  /** Reads the context's own state; `reason` is used when it does not run. */
  const sync = (reason: WaitReason) => {
    if (context?.state !== 'running') {
      wait(reason);
      return;
    }
    for (const type of GESTURES) apis.target.removeEventListener(type, onGesture, { capture: true });
    // Nobody had to press anything: it was slow to start, not refused.
    if (!pressed) refusedAtLoad = false;
    set({ state: 'running', reason: null });
  };

  const make = (): AudioContext | null => {
    if (context || !apis.AudioContext) return context;
    try {
      context = new apis.AudioContext();
    } catch {
      // Out of audio hardware contexts, for one: the next click tries again.
      return null;
    }
    // The browser can suspend a running context (another tab took the audio
    // device, an interruption on a phone); the screen then waits again.
    context.addEventListener('statechange', () => sync('click'));
    return context;
  };

  /** Makes the context without a click and gives it a moment to start; `statechange` says when it has. */
  const tryWithoutClick = async (reason: WaitReason) => {
    const made = make();
    if (made && made.state !== 'running') await settle();
    sync(made ? reason : 'click');
  };

  async function unlock(): Promise<GateState> {
    // Outside a click, or with a key that does not count as one (Escape), the
    // browser would refuse and say so in the console; where it can tell,
    // nothing is tried then.
    if (!apis.AudioContext || (apis.userActivation && !apis.userActivation.isActive)) return snapshot.state;
    pressed = true;
    const made = make();
    // `resume` inside the gesture is what starts it; a context that may not
    // start keeps its promise waiting, so the wait is bounded.
    if (made && made.state !== 'running') await Promise.race([made.resume().catch(() => undefined), settle()]);
    sync('click');
    return snapshot.state;
  }

  return {
    snapshot: () => snapshot,
    context: () => context,
    output(volume) {
      if (!context || snapshot.state !== 'running') return null;
      output ??= createOutput(context);
      setVolume(output, volume);
      return output;
    },
    start({ desktop, withoutClick }) {
      if (started || !apis.AudioContext) return;
      started = true;
      if (desktop) {
        void tryWithoutClick('click');
      } else if (withoutClick) {
        // Where the browser can say in advance (Firefox), a "no" is taken
        // without making a context that would only be refused.
        const policy = apis.getAutoplayPolicy?.('audiocontext') ?? 'allowed';
        if (policy === 'allowed') void tryWithoutClick('policy');
        else wait('policy');
      } else if (apis.userActivation?.hasBeenActive) {
        void tryWithoutClick('click');
      } else {
        wait('click');
      }
    },
    unlock,
    refusedAtLoad: () => refusedAtLoad,
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
}

/** Where nothing can play, whatever anybody presses. The desktop application is no browser to the person in front of it. */
export const noSound = (desktop: boolean) => `No sound in this ${desktop ? 'window' : 'browser'}`;

/** What the gate uses of this browser. */
export function browserGateApis(): GateApis {
  const { AudioContext } = globalThis as { AudioContext?: new () => AudioContext };
  // Declared as always there; Firefox before 120 has no `userActivation`, and only Firefox can say its policy.
  const navigator = globalThis.navigator as Partial<Pick<Navigator, 'userActivation'>> & {
    getAutoplayPolicy?: (type: 'audiocontext') => string;
  };
  return {
    AudioContext,
    userActivation: navigator.userActivation,
    getAutoplayPolicy: navigator.getAutoplayPolicy?.bind(navigator),
    target: document,
  };
}

let page: Gate | null = null;

/** The page's one gate: one audio context per page, however many parts ask. */
export function pageGate(): Gate {
  page ??= createGate(browserGateApis());
  return page;
}
