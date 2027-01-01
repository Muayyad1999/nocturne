/**
 * Browser / server mode: `POST /api/rpc` for calls and a WebSocket on
 * `/api/events` for events, reconnecting with back-off when the stream drops.
 *
 * The stream is opened without a topic filter and events are routed in the
 * client, so subscribing and unsubscribing never has to reconnect the socket.
 *
 * A connection can also die without anybody closing it. `streamWatch.ts` finds
 * that out, `requestLimits.ts` says what becomes of the calls under way.
 */

import { errorFromStatus, isEnvelope, unknownOutcomeError, unreachableError, unwrapEnvelope } from '../errors';
import { parseEvent } from '../events';
import { ASK_AGAIN, createRequestLimits, requestKind } from '../requestLimits';
import { parseHeartbeat, watchStream, type StreamWatch } from '../streamWatch';
import type { Transport } from '../transport';

export const RECONNECT_MIN_MS = 500;
export const RECONNECT_MAX_MS = 10_000;

/** Delay before reconnect attempt `attempt` (0-based): 0.5 s, doubling, capped at 10 s. */
export function reconnectDelay(attempt: number): number {
  return Math.min(RECONNECT_MIN_MS * 2 ** attempt, RECONNECT_MAX_MS);
}

/** A connection into nothing is refused by nobody, and a browser tries for two minutes. */
export const CONNECT_MIN_MS = 10_000;
export const CONNECT_MAX_MS = 20_000;

/** How long attempt `attempt` (0-based) may take: longer after the first, so that a slow line gets there. */
export function connectLimit(attempt: number): number {
  return attempt === 0 ? CONNECT_MIN_MS : CONNECT_MAX_MS;
}

/** As many connections as a browser keeps for the calls to one server. */
export const KEPT_CONNECTIONS = 6;
/** How long each of them has to show, after a break, that it still leads anywhere. */
export const PROVE_MS = 3_000;

/** The server's sign of life: part of the transport, not an event for anybody. */
const HEARTBEAT_TOPIC = 'events.heartbeat';
/** What the server answers with one at once. */
const HEARTBEAT_QUESTION = 'heartbeat';

/** Names a call that may change something, so that the server carries it out once. */
const CALL_HEADER = 'X-Nocturne-Call';

/**
 * A name no other call has. Not `crypto.randomUUID`, which a page that was not
 * loaded over https or from this computer does not have.
 */
function callName(): string {
  return Array.from(crypto.getRandomValues(new Uint8Array(16)), (byte) => byte.toString(16).padStart(2, '0')).join('');
}

/** An answer that takes longer than this to arrive fills the line. */
const LONG_ANSWER_MS = 5_000;
/** How long after its last byte others may still be waiting in line behind it. */
const BEHIND_IT_MS = 12_500;

interface Answer {
  sentAt: number;
  firstByteAt: number;
  lastByteAt: number;
}

/** The body, with a word for each piece of it that arrives. */
async function readText(response: Response, onBytes: () => void): Promise<string> {
  const reader = response.body?.getReader();
  if (!reader) return response.text();
  const decoder = new TextDecoder();
  const pieces: string[] = [];
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    onBytes();
    pieces.push(decoder.decode(value, { stream: true }));
  }
  pieces.push(decoder.decode());
  return pieces.join('');
}

export interface HttpTransportOptions {
  /** The address the app was loaded from; API paths resolve against it. */
  baseUrl: string;
  /** Access token from the `#token=…` link, if any. */
  token: string | null;
}

export function createHttpTransport({ baseUrl, token }: HttpTransportOptions): Transport {
  const rpcUrl = new URL('api/rpc', baseUrl);
  const healthUrl = new URL('api/health', baseUrl);
  const eventsUrl = new URL('api/events', baseUrl);
  eventsUrl.protocol = eventsUrl.protocol === 'https:' ? 'wss:' : 'ws:';
  // Browsers cannot set headers on a WebSocket, so the token travels in the query.
  if (token) eventsUrl.searchParams.set('token', token);
  // A server that does not know this ignores it.
  eventsUrl.searchParams.set('heartbeat', '1');

  const headers: Record<string, string> = { 'Content-Type': 'application/json' };
  if (token) headers.Authorization = `Bearer ${token}`;

  /** The answers under way, and those that were a moment ago. */
  const answers = new Set<Answer>();
  const lastByteOfLongAnswer = (before: number) => {
    let last = -Infinity;
    for (const { sentAt, firstByteAt, lastByteAt } of answers) {
      if (sentAt < before && lastByteAt - firstByteAt >= LONG_ANSWER_MS) last = Math.max(last, lastByteAt);
    }
    return last;
  };
  /** Follows one answer; the function it returns is told of every piece. */
  const followAnswer = (sentAt: number): (() => void) => {
    const now = performance.now();
    for (const old of answers) if (now - old.lastByteAt > 2 * BEHIND_IT_MS) answers.delete(old);
    const answer: Answer = { sentAt, firstByteAt: now, lastByteAt: now };
    answers.add(answer);
    return () => {
      answer.lastByteAt = performance.now();
      answers.add(answer);
    };
  };

  const limits = createRequestLimits(() => performance.now() - lastByteOfLongAnswer(Infinity) < BEHIND_IT_MS);
  /** Has the open event stream, if there is one, show that it lives. */
  let doubtStream: () => void = () => undefined;
  /** Whether the event stream stands, and with it, as far as anybody knows, the way to the server. */
  let isConnected = false;
  /**
   * Whether a call was answered since the last sign that the server is away. A
   * proxy that lets no WebSocket through leaves the stream closed for ever
   * beside calls that work, and a call may break while the stream is down.
   */
  let hasAnswered = false;

  /** Under way after a break: calls wait for it. */
  let proving: Promise<void> | null = null;

  /**
   * Gets rid of the connections that died with the stream. The browser keeps
   * some for the next calls and does not know that they lead nowhere any more;
   * a call sent over one of them waits for minutes, and a change among them
   * can neither be repeated nor be said to have failed. So each is tried with
   * a question that costs nothing, and giving the question up closes it.
   */
  const proveConnections = () => {
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), PROVE_MS);
    const ask = async () => {
      try {
        // Not from the cache, which would also let one question wait for another.
        const response = await fetch(healthUrl, { cache: 'no-store', signal: controller.signal });
        await response.arrayBuffer();
      } catch {
        // Dead, and now closed.
      }
    };
    const round = Promise.all(Array.from({ length: KEPT_CONNECTIONS }, ask)).then(() => {
      clearTimeout(timer);
      if (proving === round) proving = null;
    });
    proving = round;
  };

  const requestOnce = async (method: string, params: unknown): Promise<unknown> => {
    const flight = limits.begin(method);
    // A browser may send a request again by itself when the connection under
    // it breaks, a change like anything else. The server knows it by this.
    const isChange = requestKind(method) === 'change';
    const named = isChange ? { ...headers, [CALL_HEADER]: callName() } : headers;
    try {
      if (proving) await proving;
      const sentAt = performance.now();
      const wasThere = isConnected || hasAnswered;
      let response: Response;
      try {
        response = await fetch(rpcUrl, {
          method: 'POST',
          headers: named,
          body: JSON.stringify({ method, params }),
          signal: flight.signal,
        });
      } catch {
        if (flight.givenUp) throw flight.givenUp;
        // If the server cannot be reached, perhaps the event stream is dead
        // as well and has not noticed.
        doubtStream();
        hasAnswered = false;
        // The browser does not say whether the connection was refused or broke
        // under the call. While the server was there a moment ago, a change may
        // have reached it, and "try again" would be bad advice.
        throw isChange && wasThere ? unknownOutcomeError() : unreachableError();
      }
      flight.answering();

      let text: string;
      try {
        text = await readText(response, followAnswer(sentAt));
      } catch {
        if (flight.givenUp) throw flight.givenUp;
        // The connection died in the middle of the answer.
        doubtStream();
        throw isChange ? unknownOutcomeError() : unreachableError();
      }
      let reply: unknown;
      try {
        reply = JSON.parse(text);
      } catch {
        // Not from Nocturne: a proxy in front of a server that is not there.
        doubtStream();
      }
      // Transport-level failures carry the same envelope as application errors.
      if (isEnvelope(reply)) {
        hasAnswered = true;
        return unwrapEnvelope(reply);
      }
      // A proxy that waited for the answer as long as it likes to (a minute, if
      // nobody told it otherwise) or lost the server under way. The change may
      // be done, or be at work still.
      if (isChange && (response.status === 504 || (response.status >= 500 && wasThere))) throw unknownOutcomeError();
      if (!response.ok) throw errorFromStatus(response.status);
      return unwrapEnvelope(reply);
    } finally {
      flight.end();
    }
  };

  return {
    kind: 'http',

    async request(method, params) {
      for (;;) {
        try {
          return await requestOnce(method, params);
        } catch (error) {
          // Once for each time the connection comes back, and only a read.
          if (error !== ASK_AGAIN) throw error;
        }
      }
    },

    open({ onEvent, onState, onWatched }) {
      let socket: WebSocket | undefined;
      let isOpen = false;
      /** Whether this connection has shown a sign of life. */
      let isWatched = false;
      let watch: StreamWatch | undefined;
      let retryTimer: ReturnType<typeof setTimeout> | undefined;
      let connectTimer: ReturnType<typeof setTimeout> | undefined;
      let attempt = 0;
      let hasBeenOpen = false;
      let closed = false;

      /** Turns away from the socket there is, without waiting for its handshake or hearing of it again. */
      const abandon = () => {
        clearTimeout(retryTimer);
        clearTimeout(connectTimer);
        watch?.stop();
        watch = undefined;
        if (isOpen) hasAnswered = false;
        isOpen = false;
        isConnected = false;
        if (!socket) return;
        socket.onopen = null;
        socket.onmessage = null;
        socket.onclose = null;
        socket.close();
        socket = undefined;
      };

      const retry = () => {
        if (closed) return;
        abandon();
        onState('offline');
        retryTimer = setTimeout(connect, reconnectDelay(attempt));
        attempt += 1;
      };

      /** Connects now instead of when the back-off is over. */
      const connectNow = () => {
        abandon();
        connect();
      };

      const connect = () => {
        try {
          socket = new WebSocket(eventsUrl);
        } catch {
          // An address WebSocket cannot use (the page was opened from disk).
          retry();
          return;
        }
        const opening = socket;
        connectTimer = setTimeout(() => {
          // Somebody closed the last connection, and now nobody answers: what
          // is still waiting for its answer waits in front of the same silence.
          if (hasBeenOpen) limits.lost();
          retry();
        }, connectLimit(attempt));
        opening.onopen = () => {
          clearTimeout(connectTimer);
          isOpen = true;
          isConnected = true;
          if (hasBeenOpen) proveConnections();
          hasBeenOpen = true;
          attempt = 0;
          isWatched = false;
          watch = watchStream({
            sendQuestion: () => opening.send(HEARTBEAT_QUESTION),
            lastByteOfLongAnswer,
            onDead: (silentMs) => {
              abandon();
              limits.lost(silentMs);
              onState('offline', Date.now() - silentMs);
              attempt = 0;
              connect();
            },
          });
          limits.back();
          onState('online');
          onWatched?.(false);
        };
        opening.onmessage = (message: MessageEvent<unknown>) => {
          if (typeof message.data !== 'string') return;
          let frame: unknown;
          try {
            frame = JSON.parse(message.data);
          } catch {
            watch?.heard();
            return;
          }
          const event = parseEvent(frame);
          if (event?.topic !== HEARTBEAT_TOPIC) {
            watch?.heard();
            if (event) onEvent(event);
            return;
          }
          const heartbeat = parseHeartbeat(event.payload);
          watch?.heard(heartbeat ?? undefined);
          if (heartbeat && !isWatched) {
            isWatched = true;
            onWatched?.(true);
          }
        };
        // A failed connection fires `error` and then `close`; `close` alone drives the retry.
        opening.onclose = retry;
      };

      // What the browser knows about the network is a reason to look, never a
      // proof: a server on this computer is reached without any.
      const networkCameBack = () => {
        if (isOpen) {
          watch?.ask();
          return;
        }
        attempt = 0;
        connectNow();
      };
      const networkWent = () => watch?.ask();
      const shownOrHidden = () => {
        if (document.hidden) return;
        if (isOpen) watch?.askUnlessJustHeard();
        // An attempt under way is left alone; waiting for the next one is not.
        else if (!socket) connectNow();
      };
      window.addEventListener('online', networkCameBack);
      window.addEventListener('offline', networkWent);
      document.addEventListener('visibilitychange', shownOrHidden);
      doubtStream = () => watch?.ask();

      onState('connecting');
      connect();

      return () => {
        closed = true;
        window.removeEventListener('online', networkCameBack);
        window.removeEventListener('offline', networkWent);
        document.removeEventListener('visibilitychange', shownOrHidden);
        doubtStream = () => undefined;
        abandon();
      };
    },
  };
}
