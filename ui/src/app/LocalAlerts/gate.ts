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

import { createOutput, type Output } from './synth';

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
  /** The gain node every sound goes through, while sound can play; otherwise null. */
  output(volume: number): Output | null;
  /** Decides, once, whether to make the context now or wait for a click. */
  start(options: StartOptions): void;
  /**
   * Makes or resumes the context. Call it from inside a click or a key press,
   * where the browser allows it; it answers the state that follows.
   */
  unlock(): Promise<GateState>;
  /** Speech was refused (`not-allowed`): treated as a context that will not run. */
  refused(): void;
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

function waitFor(context: AudioContext, ms: number): Promise<void> {
  return new Promise((done) => {
    if (context.state === 'running') {
      done();
      return;
    }
    const timer = setTimeout(finish, ms);
    function finish() {
      clearTimeout(timer);
      context.removeEventListener('statechange', onChange);
      done();
    }
    function onChange() {
      if (context.state === 'running') finish();
    }
    context.addEventListener('statechange', onChange);
  });
}

export function createGate(apis: GateApis): Gate {
  let context: AudioContext | null = null;
  let output: Output | null = null;
  let snapshot: GateSnapshot = apis.AudioContext
    ? { state: 'waiting', reason: 'click' }
    : { state: 'unavailable', reason: null };
  let listening = false;
  let started = false;
  const listeners = new Set<() => void>();

  const set = (next: GateSnapshot) => {
    if (next.state === snapshot.state && next.reason === snapshot.reason) return;
    snapshot = next;
    for (const listener of [...listeners]) listener();
  };

  const onGesture = () => {
    // A key such as Escape is not an activation; trying then would only earn
    // the console warning a test fails on.
    if (apis.userActivation && !apis.userActivation.isActive) return;
    void unlock();
  };

  const listen = () => {
    if (listening) return;
    listening = true;
    for (const type of GESTURES) apis.target.addEventListener(type, onGesture, { capture: true, passive: true });
  };

  const stopListening = () => {
    if (!listening) return;
    listening = false;
    for (const type of GESTURES) apis.target.removeEventListener(type, onGesture, { capture: true });
  };

  /** Reads the context's own state; `reason` is used when it does not run. */
  const sync = (reason: WaitReason) => {
    if (!context) return;
    if (context.state === 'running') {
      stopListening();
      set({ state: 'running', reason: null });
    } else {
      listen();
      set({ state: 'waiting', reason });
    }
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

  /** Makes the context without a click and gives it a moment to start. */
  const tryWithoutClick = async (reason: WaitReason) => {
    const made = make();
    if (!made) return;
    await waitFor(made, SETTLE_MS);
    sync(reason);
  };

  async function unlock(): Promise<GateState> {
    if (!apis.AudioContext) return snapshot.state;
    // Outside a click or a key the browser would refuse, and say so in the
    // console; where it can tell, nothing is tried then.
    if (apis.userActivation && !apis.userActivation.isActive && context?.state !== 'running') return snapshot.state;
    const made = make();
    if (made && made.state !== 'running') {
      // `resume` inside the gesture is what starts it; a context that may not
      // start keeps its promise waiting, so the wait is bounded.
      await Promise.race([made.resume().catch(() => undefined), waitFor(made, SETTLE_MS)]);
    }
    sync('click');
    return snapshot.state;
  }

  return {
    snapshot: () => snapshot,
    context: () => context,
    output(volume) {
      if (!context || snapshot.state !== 'running') return null;
      output ??= createOutput(context, volume);
      return output;
    },
    start({ desktop, withoutClick }) {
      if (started) return;
      started = true;
      if (!apis.AudioContext) {
        set({ state: 'unavailable', reason: null });
        return;
      }
      if (desktop) {
        void tryWithoutClick('click');
        return;
      }
      if (withoutClick) {
        // Where the browser can say in advance (Firefox), a "no" is taken
        // without making a context that would only be refused.
        const policy = apis.getAutoplayPolicy?.('audiocontext');
        if (policy !== undefined && policy !== 'allowed') {
          listen();
          set({ state: 'waiting', reason: 'policy' });
          return;
        }
        void tryWithoutClick('policy');
        return;
      }
      if (apis.userActivation?.hasBeenActive) {
        void tryWithoutClick('click');
        return;
      }
      listen();
      set({ state: 'waiting', reason: 'click' });
    },
    unlock,
    refused() {
      listen();
      set({ state: 'waiting', reason: 'click' });
    },
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
}

/** What the gate uses of this browser. */
export function browserGateApis(): GateApis {
  const scope = globalThis as {
    AudioContext?: new () => AudioContext;
    webkitAudioContext?: new () => AudioContext;
    navigator?: Navigator & { getAutoplayPolicy?: (type: 'audiocontext') => string };
    document?: Document;
  };
  const navigator = scope.navigator;
  const policy = navigator?.getAutoplayPolicy;
  return {
    AudioContext: scope.AudioContext ?? scope.webkitAudioContext,
    // Declared as always there; Firefox before 120 has none.
    userActivation: (navigator as { userActivation?: UserActivation } | undefined)?.userActivation,
    getAutoplayPolicy: policy ? (type) => policy.call(navigator, type) : undefined,
    target: scope.document ?? new EventTarget(),
  };
}

let page: Gate | null = null;

/** The page's one gate: one audio context per page, however many parts ask. */
export function pageGate(): Gate {
  page ??= createGate(browserGateApis());
  return page;
}
