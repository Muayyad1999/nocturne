/**
 * `@/api/client` for a component test: the world of the browser tests, asked
 * without a browser.
 *
 *   vi.mock('@/api/client', async () => (await import('…/tests/support/radioClient')).client);
 *
 * It imports nothing that needs the client itself, or the stand-in would wait
 * for the thing it stands in for.
 */

import { useConnection } from '../../src/api/connection';
import { RpcError } from '../../src/api/errors';
import { EventHub, type EventHandler } from '../../src/api/events';
import { NOW, RadioWorld, Refusal } from './radio';

let hub = new EventHub();
let world = new RadioWorld();

/** Another world, with nobody listening to it yet: each test starts with one. */
export function newWorld(): RadioWorld {
  hub = new EventHub();
  world = new RadioWorld();
  return world;
}

export function emit(topic: string, payload: unknown = {}): void {
  hub.dispatch({ topic, payload, at: NOW });
}

export const client = {
  RpcError,
  useConnection,
  rpc: async (method: string, params?: Record<string, unknown>): Promise<unknown> => {
    try {
      const answer = await world.reply(method, params ?? {});
      // As over the wire: a copy, in which a field that is not there is not there.
      return answer === undefined ? undefined : JSON.parse(JSON.stringify(answer));
    } catch (error) {
      throw error instanceof Refusal ? new RpcError(error.code, error.message) : error;
    }
  },
  subscribe: (topic: string, handler: EventHandler) => hub.subscribe(topic, handler),
};
