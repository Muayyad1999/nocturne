/**
 * Stand-ins for the browser APIs local alerts use — Web Audio, speech, Web
 * Locks, `BroadcastChannel`, notifications — none of which Node or happy-dom
 * has. Tests only: every module takes the APIs it uses as parameters.
 */

/** A note an oscillator was asked to play: its frequency when it started, when, and when it was last told to stop. */
export interface ScheduledNote {
  frequency: number;
  at: number;
  until: number;
}

/**
 * An `AudioContext` stand-in. `allowed` says whether this browser lets a
 * context run: a context it allows starts on its own a moment after it is
 * made, and `resume` starts it at once; one it does not stays suspended and
 * its `resume` never settles, as Chromium's does.
 */
export function fakeAudio({ allowed }: { allowed: boolean }) {
  const made: FakeContext[] = [];
  const notes: ScheduledNote[] = [];
  /** A person's own sound: its length, when it started, and when it was told to stop (null: it plays to its end). */
  const buffers: { duration: number; at: number; until: number | null }[] = [];
  /** Called as each note starts: lets a test look at the page at that very moment. */
  let onNote: (note: ScheduledNote) => void = () => {};

  /** The gain of every node made for one, the screen's own first. */
  const gains: { value: number }[] = [];

  const param = () => ({
    value: 0,
    setValueAtTime() {},
    linearRampToValueAtTime() {},
    setTargetAtTime() {},
  });

  class FakeContext extends EventTarget {
    state: AudioContextState = 'suspended';
    /** When it began to run, on the test's clock; its own time counts from there, as a real one's does. */
    private ranAt = 0;
    destination = {};
    get currentTime(): number {
      return this.state === 'running' ? (Date.now() - this.ranAt) / 1000 : 0;
    }
    constructor() {
      super();
      made.push(this);
      if (allowed) setTimeout(() => this.run(), 0);
    }
    resume(): Promise<void> {
      if (!allowed) return new Promise(() => {});
      this.run();
      return Promise.resolve();
    }
    run() {
      if (this.state === 'running') return;
      this.state = 'running';
      this.ranAt = Date.now();
      this.dispatchEvent(new Event('statechange'));
    }
    suspendByBrowser() {
      this.state = 'suspended';
      this.dispatchEvent(new Event('statechange'));
    }
    createGain() {
      const gain = param();
      gains.push(gain);
      return { gain, connect() {}, disconnect() {} };
    }
    createOscillator() {
      const frequency = param();
      const note: ScheduledNote = { frequency: 0, at: 0, until: 0 };
      return {
        type: 'sine',
        frequency,
        onended: null,
        connect() {},
        disconnect() {},
        start(at: number) {
          note.frequency = frequency.value;
          note.at = at;
          notes.push(note);
          onNote(note);
        },
        stop(at: number) {
          note.until = at;
        },
      };
    }
    createBufferSource() {
      const played = { duration: 0, at: 0, until: null as number | null };
      return {
        buffer: null as { duration: number } | null,
        onended: null,
        connect() {},
        disconnect() {},
        start(at: number) {
          played.duration = this.buffer?.duration ?? 0;
          played.at = at;
          buffers.push(played);
        },
        stop(at: number) {
          played.until = at;
        },
      };
    }
    decodeAudioData(bytes: ArrayBuffer): Promise<{ duration: number }> {
      return Promise.resolve({ duration: bytes.byteLength / 1000 });
    }
  }

  return {
    made,
    notes,
    buffers,
    Context: FakeContext as unknown as new () => AudioContext,
    /** The frequencies scheduled so far. */
    frequencies: () => notes.map((note) => note.frequency),
    /** The gain everything goes through now: this screen's volume. */
    volume: () => gains[0]?.value,
    watchNotes(callback: (note: ScheduledNote) => void) {
      onNote = callback;
    },
  };
}

/** The user activation of a page nobody has used yet; `use()` is a click. */
export function fakeActivation() {
  const activation = {
    hasBeenActive: false,
    isActive: false,
    use() {
      activation.hasBeenActive = true;
      activation.isActive = true;
    },
  };
  return activation;
}

/**
 * A `speechSynthesis` stand-in that keeps the lines and says nothing. It ends
 * each at once, or — with `endless` — goes on saying it until it is cancelled.
 */
export function fakeSpeech(voices: { voiceURI: string; lang: string; localService: boolean }[], { endless = false } = {}) {
  const lines: string[] = [];
  const utterances: SpeechSynthesisUtterance[] = [];
  let cancelled = 0;
  return {
    lines,
    utterances,
    get cancelled() {
      return cancelled;
    },
    apis: {
      synthesis: {
        speak(utterance: SpeechSynthesisUtterance) {
          lines.push(utterance.text);
          utterances.push(utterance);
          if (!endless) queueMicrotask(() => utterance.onend?.(new Event('end') as SpeechSynthesisEvent));
        },
        cancel() {
          cancelled += 1;
        },
        getVoices: () => voices as SpeechSynthesisVoice[],
      },
      Utterance: class {
        text: string;
        voice: SpeechSynthesisVoice | null = null;
        lang = '';
        volume = 1;
        onend: ((event: SpeechSynthesisEvent) => void) | null = null;
        onerror: ((event: SpeechSynthesisErrorEvent) => void) | null = null;
        constructor(text: string) {
          this.text = text;
        }
      } as unknown as new (text: string) => SpeechSynthesisUtterance,
    },
  };
}

/** One local English voice, as the end-to-end spy offers. */
export const LOCAL_VOICE = { voiceURI: 'Test English', lang: 'en-GB', localService: true };

/**
 * Web Locks for several tabs of one browser: requests queue per name, a
 * `steal` takes the lock from its holder (whose request then rejects with an
 * `AbortError`), and an aborted signal withdraws a waiting request — not one
 * whose lock has been given to it a moment before its callback runs.
 */
export function fakeLocks() {
  interface Request {
    callback: (lock: { name: string }) => Promise<unknown>;
    resolve: (value: unknown) => void;
    reject: (reason: unknown) => void;
  }
  const holders = new Map<string, Request>();
  const queues = new Map<string, Request[]>();

  const grant = (name: string) => {
    if (holders.has(name)) return;
    const next = queues.get(name)?.shift();
    if (!next) return;
    holders.set(name, next);
    /** Its lock may have been stolen meanwhile; it was told so then. */
    const end = (settle: () => void) => {
      if (holders.get(name) !== next) return;
      holders.delete(name);
      settle();
      grant(name);
    };
    void Promise.resolve()
      .then(() => next.callback({ name }))
      .then(
        (value) => end(() => next.resolve(value)),
        (error: unknown) => end(() => next.reject(error)),
      );
  };

  const manager = {
    request(
      name: string,
      optionsOrCallback: LockOptions | ((lock: { name: string }) => Promise<unknown>),
      maybeCallback?: (lock: { name: string }) => Promise<unknown>,
    ): Promise<unknown> {
      const options = typeof optionsOrCallback === 'function' ? {} : optionsOrCallback;
      const callback = typeof optionsOrCallback === 'function' ? optionsOrCallback : maybeCallback!;
      return new Promise((resolve, reject) => {
        const request: Request = { callback, resolve, reject };
        if (options.signal?.aborted) {
          reject(new DOMException('aborted', 'AbortError'));
          return;
        }
        options.signal?.addEventListener('abort', () => {
          const queue = queues.get(name) ?? [];
          const index = queue.indexOf(request);
          if (index >= 0) {
            queue.splice(index, 1);
            reject(new DOMException('aborted', 'AbortError'));
          }
        });
        if (options.steal) {
          const holder = holders.get(name);
          if (holder) {
            holders.delete(name);
            holder.reject(new DOMException('stolen', 'AbortError'));
          }
          queues.set(name, [request, ...(queues.get(name) ?? [])]);
        } else {
          queues.set(name, [...(queues.get(name) ?? []), request]);
        }
        grant(name);
      });
    },
    async query() {
      return { held: [...holders.keys()].map((name) => ({ name })), pending: [] };
    },
  };
  return { manager: manager as unknown as LockManager, holders, waiting: (name: string) => queues.get(name)?.length ?? 0 };
}

/**
 * `BroadcastChannel` between the tabs of one test: a message reaches every
 * other channel of the same name, at once or, as in a browser, a moment
 * `later`.
 */
export function fakeBroadcast({ later = false } = {}) {
  const open = new Set<FakeChannel>();
  class FakeChannel {
    onmessage: ((event: MessageEvent) => void) | null = null;
    constructor(readonly name: string) {
      open.add(this);
    }
    postMessage(data: unknown) {
      const arrive = () => {
        for (const other of open) {
          if (other !== this && other.name === this.name) other.onmessage?.({ data } as MessageEvent);
        }
      };
      if (later) setTimeout(arrive, 0);
      else arrive();
    }
    close() {
      open.delete(this);
    }
  }
  return FakeChannel as unknown as typeof BroadcastChannel;
}

/** Storage of a browser that lets the page read and keeps nothing it writes: site data blocked, or no room left. */
export function fullStorage(): Storage {
  return {
    ...fakeStorage(),
    setItem() {
      throw new DOMException('The quota has been exceeded.', 'QuotaExceededError');
    },
  };
}

/** `localStorage` shared by the tabs of one test. */
export function fakeStorage(): Storage {
  const values = new Map<string, string>();
  return {
    get length() {
      return values.size;
    },
    clear: () => values.clear(),
    getItem: (key) => values.get(key) ?? null,
    key: (index) => [...values.keys()][index] ?? null,
    removeItem: (key) => void values.delete(key),
    setItem: (key, value) => void values.set(key, String(value)),
  };
}

/**
 * An `indexedDB` that keeps what it is given, as much of it as a page that
 * keeps one thing uses: a request succeeds in one task, and its transaction
 * completes in a later one. `refuses`: the database does not open (`open`),
 * another page holds it open (`blocked`), a request to write fails
 * (`request`), or what was written is not kept in the end (`commit`: no room
 * left).
 */
export function fakeIndexedDb(refuses: 'open' | 'blocked' | 'request' | 'commit' | null = null) {
  const stores = new Map<string, Map<unknown, unknown>>();
  const count = { opened: 0, closed: 0 };
  /** The name and version of each database opened, once each. */
  const databases = new Set<string>();

  const transactionOn = (name: string, mode: IDBTransactionMode) => {
    const kept = stores.get(name);
    if (!kept) throw new DOMException(`There is no object store ${name}.`, 'NotFoundError');
    const draft = new Map(kept);
    const transaction = {
      error: null as DOMException | null,
      oncomplete: null as (() => void) | null,
      onabort: null as (() => void) | null,
      objectStore: () => ({
        put: (value: unknown, key: unknown) => {
          if (typeof key !== 'string') throw new DOMException('The store has no keys of its own, and none was given.', 'DataError');
          return request(() => void draft.set(key, structuredClone(value)));
        },
        get: (key: unknown) => request(() => draft.get(key)),
        delete: (key: unknown) => request(() => void draft.delete(key)),
      }),
    };
    const end = () => {
      if (refuses === 'commit' && mode === 'readwrite') {
        transaction.error = new DOMException('There is no room left.', 'QuotaExceededError');
        transaction.onabort?.();
        return;
      }
      stores.set(name, draft);
      transaction.oncomplete?.();
    };
    const request = (work: () => unknown) => {
      const asked = {
        result: undefined as unknown,
        error: null as DOMException | null,
        onsuccess: null as (() => void) | null,
        onerror: null as (() => void) | null,
      };
      setTimeout(() => {
        if (refuses === 'request' && mode === 'readwrite') {
          asked.error = new DOMException('The disk could not be written.', 'UnknownError');
          asked.onerror?.();
          transaction.onabort?.();
          return;
        }
        asked.result = work();
        asked.onsuccess?.();
        setTimeout(end);
      });
      return asked;
    };
    return transaction;
  };

  const open = (name: string, version: number) => {
    const asked = {
      result: {
        createObjectStore: (name: string) => void stores.set(name, new Map()),
        transaction: transactionOn,
        close: () => void (count.closed += 1),
      },
      error: null as DOMException | null,
      onupgradeneeded: null as (() => void) | null,
      onsuccess: null as (() => void) | null,
      onerror: null as (() => void) | null,
      onblocked: null as (() => void) | null,
    };
    setTimeout(() => {
      if (refuses === 'blocked') asked.onblocked?.();
      else if (refuses === 'open') {
        asked.error = new DOMException('The page may not keep anything.', 'SecurityError');
        asked.onerror?.();
      } else {
        count.opened += 1;
        databases.add(`${name} ${version}`);
        if (stores.size === 0) asked.onupgradeneeded?.();
        asked.onsuccess?.();
      }
    });
    return asked;
  };

  return { count, databases, stores, indexedDB: { open } as unknown as IDBFactory };
}
