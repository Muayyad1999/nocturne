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

import { errorFromStatus, isEnvelope, unreachableError, unwrapEnvelope } from '../errors';
import { parseEvent } from '../events';
import { createRequestLimits } from '../requestLimits';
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

  const limits = createRequestLimits();
  /** Has the open event stream, if there is one, show that it lives. */
  let doubtStream: () => void = () => undefined;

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

  return {
    kind: 'http',

    async request(method, params) {
      const flight = limits.begin(method);
      try {
        if (proving) await proving;
        let response: Response;
        try {
          response = await fetch(rpcUrl, {
            method: 'POST',
            headers,
            body: JSON.stringify({ method, params }),
            signal: flight.signal,
          });
        } catch {
          if (flight.givenUp) throw flight.givenUp;
          // If the server cannot be reached, perhaps the event stream is dead
          // as well and has not noticed.
          doubtStream();
          throw unreachableError();
        }
        flight.answering();

        let reply: unknown;
        try {
          reply = await response.json();
        } catch {
          if (flight.givenUp) throw flight.givenUp;
          // Not JSON, or a connection that died in the middle of the answer.
          doubtStream();
        }
        // Transport-level failures carry the same envelope as application errors.
        if (isEnvelope(reply)) return unwrapEnvelope(reply);
        if (!response.ok) throw errorFromStatus(response.status);
        return unwrapEnvelope(reply);
      } finally {
        flight.end();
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
        isOpen = false;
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
          if (hasBeenOpen) proveConnections();
          hasBeenOpen = true;
          attempt = 0;
          isWatched = false;
          watch = watchStream({
            sendQuestion: () => opening.send(HEARTBEAT_QUESTION),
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
