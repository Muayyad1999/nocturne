/**
 * Notices that an event stream is dead although nobody closed it.
 *
 * A network path can end without a word: a VPN that went, a laptop that
 * changed its Wi-Fi, a firewall that forgot the connection. The browser then
 * keeps the socket open for minutes, and the page goes on saying "online"
 * while nothing can arrive. The server sends a frame whenever nothing else was
 * sent for a while (`events.heartbeat`, docs/dev/spec-server.md), and says in
 * it how often; silence for a bit more than two of those intervals is the end.
 *
 * Silence is only counted while this page was there to hear. A timer that
 * fires late means that the computer slept or was too busy, and then the
 * stream is asked before it is given up.
 */

/** How many intervals of silence are too many. */
export const SILENT_INTERVALS = 2.5;

/** How long the server may take to answer a page that asks for a sign of life. */
export const ANSWER_MS = 5_000;

/**
 * A timer later than this was held up, and with it the frames that came
 * meanwhile: they may be waiting right behind it.
 */
const LATE_MS = 500;

/**
 * Browsers run the timers of a hidden page once a second, and after a while
 * once a minute. Frames are not held back, so that much delay there is no reason to
 * doubt the silence.
 */
const HIDDEN_LATE_MS = 65_000;

/** What the slowest line worth waiting for brings in a millisecond (8 kbit/s). */
const SLOWEST_BYTES_PER_MS = 1;

/**
 * While something large is on its way, what the page would answer the server's
 * pings with is held up behind it, and the server drops a client it has not
 * heard for a minute. So the page speaks up by itself this often.
 */
const SPEAK_UP_MS = 20_000;

/** Starting a timer anew for every event of a busy terminal would be work for nothing. */
const REARM_MS = 1_000;

/** An interval outside this is not one a server of ours sends. */
const INTERVAL_MS = { min: 1_000, max: 300_000 };

export interface Heartbeat {
  /** Something arrives at least this often. */
  intervalMs: number;
  /** The size of the event right behind this frame, when it is a large one. */
  nextBytes: number;
}

/** The heartbeat in the payload of `events.heartbeat`, or null when it says nothing this page understands. */
export function parseHeartbeat(payload: unknown): Heartbeat | null {
  if (typeof payload !== 'object' || payload === null) return null;
  const { interval_ms: intervalMs, next_bytes: nextBytes } = payload as Record<string, unknown>;
  if (typeof intervalMs !== 'number' || !(intervalMs >= INTERVAL_MS.min && intervalMs <= INTERVAL_MS.max)) return null;
  return { intervalMs, nextBytes: typeof nextBytes === 'number' && nextBytes > 0 ? nextBytes : 0 };
}

export interface StreamWatch {
  /** A frame came; `heartbeat` when it was one. */
  heard(heartbeat?: Heartbeat): void;
  /** There is reason to doubt the stream: it has {@link ANSWER_MS} to show that it lives. */
  ask(): void;
  /** The same, unless something came within the last interval. */
  askUnlessJustHeard(): void;
  stop(): void;
}

export interface StreamWatchOptions {
  /** Sends the question to the server. */
  sendQuestion(): void;
  /**
   * When the last byte came of an answer to one of the page's calls, if that
   * answer has been on its way for long and was asked for before `before`. The
   * stream shares the line with it and has to wait behind it.
   */
  lastByteOfLongAnswer?(before: number): number;
  /** The stream is dead: nothing has come for `silentMs`. Called once. */
  onDead(silentMs: number): void;
}

/**
 * Watches one socket. Until it has heard a heartbeat there is no limit at all:
 * a server from before they existed sends none, and its silence says nothing.
 */
export function watchStream({ sendQuestion, lastByteOfLongAnswer, onDead }: StreamWatchOptions): StreamWatch {
  // `performance.now()` and not the clock on the wall, which people and time
  // servers set.
  const now = () => performance.now();

  let intervalMs: number | null = null;
  let heardAt = now();
  /** More time, while a large event is on its way over a line that may be slow. */
  let allowanceMs = 0;
  /** Until when the stream may be silent because a long answer fills the line. */
  let busyUntil = 0;
  let askedAt: number | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let armedAt = 0;
  let due = 0;

  const deadline = (interval: number) =>
    Math.max(
      busyUntil,
      allowanceMs + (askedAt === null ? heardAt + interval * SILENT_INTERVALS : askedAt + ANSWER_MS),
    );

  const arm = (interval: number) => {
    clearTimeout(timer);
    armedAt = now();
    due = deadline(interval);
    if (allowanceMs > 0) due = Math.min(due, armedAt + SPEAK_UP_MS);
    timer = setTimeout(() => expired(interval), Math.max(0, due - armedAt));
  };

  const expired = (interval: number) => {
    const at = now();
    if (at < deadline(interval)) {
      if (allowanceMs > 0) sendQuestion();
      arm(interval);
      return;
    }
    // Only answers asked for before the silence was long enough: a page that
    // goes on asking over other connections would keep a dead stream for ever.
    const patience = interval * SILENT_INTERVALS;
    const lastByte = lastByteOfLongAnswer?.(heardAt + patience) ?? -Infinity;
    if (lastByte + patience > at) {
      busyUntil = lastByte + patience;
      sendQuestion();
      arm(interval);
      return;
    }
    const late = at - due;
    if (late <= LATE_MS || (document.hidden && late <= HIDDEN_LATE_MS)) {
      onDead(at - heardAt);
      return;
    }
    question(interval);
  };

  const question = (interval: number) => {
    askedAt = now();
    sendQuestion();
    arm(interval);
  };

  return {
    heard(heartbeat) {
      heardAt = now();
      askedAt = null;
      busyUntil = 0;
      allowanceMs = (heartbeat?.nextBytes ?? 0) / SLOWEST_BYTES_PER_MS;
      const first = intervalMs === null;
      if (heartbeat) intervalMs = heartbeat.intervalMs;
      if (intervalMs === null) return;
      // Armed from the arrival of a frame and not only from the timer before
      // it: browsers slow down a hidden page's timers when each was started by
      // the last, and one started by a message is not.
      if (first || heardAt - armedAt >= REARM_MS || deadline(intervalMs) < due) arm(intervalMs);
    },
    ask() {
      if (intervalMs !== null && askedAt === null) question(intervalMs);
    },
    askUnlessJustHeard() {
      if (intervalMs !== null && askedAt === null && now() - heardAt > intervalMs) question(intervalMs);
    },
    stop() {
      clearTimeout(timer);
    },
  };
}
