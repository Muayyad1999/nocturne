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

  const server = createServer((near) => {
    connections += 1;
    const far = connect(Number(port), hostname);
    const pair = { near, far };
    pairs.add(pair);
    const over = (other: Socket) => () => {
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
      from.on('data', (bytes) => to.write(bytes));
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
    async stop() {
      frozen = false;
      for (const { near, far } of pairs) {
        near.destroy();
        far.destroy();
      }
      await new Promise<void>((resolve) => server.close(() => resolve()));
    },
  };
}
