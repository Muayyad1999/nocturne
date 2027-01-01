/**
 * A wire that can be cut without anybody noticing: a small TCP relay between
 * the browser and the engine.
 *
 * Frozen, it stops passing bytes and keeps every connection open, which is
 * what a page sees of a VPN that went or a firewall that forgot it: no error,
 * no close, nothing. A new connection is accepted and leads nowhere, and when
 * one side closes, the other does not hear of it.
 */

import { connect, createServer, type Socket } from 'node:net';

export interface Relay {
  /** What to open instead of the engine's own address, without a trailing slash. */
  readonly url: string;
  /** Connections made since the relay was started. */
  readonly connections: () => number;
  freeze(): void;
  /** Passes bytes again, those that were held back first. */
  thaw(): void;
  /**
   * Lets new connections through and leaves the old ones dead for good: a
   * firewall that came back without a memory of them.
   */
  forget(): void;
  /**
   * From now on the engine's bytes reach the browser at this pace and this much
   * later, all connections together and in turn, as over one thin line with a
   * router's buffer in front of it.
   */
  slow(bytesPerSecond: number, latencyMs: number): void;
  /** Questions pass and answers do not. */
  holdAnswers(): void;
  /** Breaks the browser's side of every connection there is, and lets new ones through. */
  cut(): void;
  stop(): Promise<void>;
}

/**
 * Starts a relay to the engine at `target`. It listens on the engine's own
 * port at another loopback address: an engine bound to loopback answers only
 * requests whose `Host` is a loopback address with its port
 * (crates/nocturne-server/src/guard.rs).
 */
export async function startRelay(target: string): Promise<Relay> {
  const { hostname, port } = new URL(target);
  const pairs = new Set<{ near: Socket; far: Socket }>();
  const forgotten = new Set<{ near: Socket; far: Socket }>();
  let frozen = false;
  let connections = 0;

  /** Pairs whose answers stay here. */
  const held = new Set<{ near: Socket; far: Socket }>();
  /** The thin line: what waits for its turn, in the order it came. */
  let line: { pace: number; latencyMs: number; timer: ReturnType<typeof setInterval> } | null = null;
  const queue: { to: Socket; bytes: Buffer | 'end' }[] = [];
  let queued = 0;
  const ROUTER_BUFFER = 32 * 1024;
  const TICK_MS = 50;
  const drain = () => {
    if (!line) return;
    let may = Math.max(1, Math.round((line.pace * TICK_MS) / 1_000));
    while (may > 0 && queue[0]) {
      const { to, bytes } = queue[0];
      if (bytes === 'end') {
        queue.shift();
        setTimeout(() => to.end(), line.latencyMs);
        continue;
      }
      const part = bytes.subarray(0, may);
      may -= part.length;
      queued -= part.length;
      if (part.length === bytes.length) queue.shift();
      else queue[0] = { to, bytes: bytes.subarray(part.length) };
      setTimeout(() => {
        if (!to.destroyed) to.write(part);
      }, line.latencyMs);
    }
    if (queued < ROUTER_BUFFER && !frozen) for (const { far } of pairs) far.resume();
  };

  const server = createServer((near) => {
    connections += 1;
    const far = connect(Number(port), hostname);
    const pair = { near, far };
    pairs.add(pair);
    const over = (other: Socket) => () => {
      // The end of a connection waits in line behind its last bytes.
      if (line && other === near) {
        queue.push({ to: near, bytes: 'end' });
        return;
      }
      const pass = () => {
        // The word of it does not get through a cut wire, either.
        if (frozen || forgotten.has(pair)) setTimeout(pass, 50).unref();
        else {
          // After what is still to be written, not instead of it.
          other.end();
          pairs.delete(pair);
        }
      };
      pass();
    };
    for (const [from, to] of [
      [near, far],
      [far, near],
    ] as const) {
      from.on('data', (bytes) => {
        if (from === far && held.has(pair)) return;
        if (from !== far || !line) {
          to.write(bytes);
          return;
        }
        queue.push({ to, bytes });
        queued += bytes.length;
        if (queued >= ROUTER_BUFFER) for (const other of pairs) other.far.pause();
      });
      from.on('end', over(to));
      from.on('close', over(to));
      from.on('error', () => undefined);
      if (frozen) from.pause();
    }
  });
  await new Promise<void>((resolve, reject) => {
    server.once('error', reject);
    server.listen(Number(port), '127.0.0.2', resolve);
  });

  return {
    url: `http://127.0.0.2:${port}`,
    connections: () => connections,
    freeze() {
      frozen = true;
      for (const { near, far } of pairs) {
        near.pause();
        far.pause();
      }
    },
    thaw() {
      frozen = false;
      for (const { near, far } of pairs) {
        near.resume();
        far.resume();
      }
    },
    forget() {
      frozen = false;
      for (const pair of pairs) forgotten.add(pair);
    },
    slow(bytesPerSecond, latencyMs) {
      if (line) clearInterval(line.timer);
      line = { pace: bytesPerSecond, latencyMs, timer: setInterval(drain, TICK_MS) };
    },
    holdAnswers() {
      for (const pair of pairs) held.add(pair);
    },
    cut() {
      for (const pair of pairs) pair.near.resetAndDestroy();
    },
    async stop() {
      frozen = false;
      if (line) clearInterval(line.timer);
      for (const { near, far } of pairs) {
        near.destroy();
        far.destroy();
      }
      await new Promise<void>((resolve) => server.close(() => resolve()));
    },
  };
}
