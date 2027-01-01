/**
 * The engine of the component tests of this screen: it answers from a table
 * and keeps a list of what it was asked. Apart from `pageKit.fixture.tsx`,
 * and importing nothing that reaches the client, because it is what
 * `@/api/client` is mocked with.
 */

import { RpcError } from '@/api/errors';
import type { AppEvent } from '@/api/events';

type Answer = unknown | ((params: never) => unknown);

export const engine = {
  calls: [] as { method: string; params: unknown }[],
  /** What each method answers; an `RpcError` is refused with, and a method not named never answers. */
  answers: {} as Record<string, Answer>,
  handlers: new Set<{ topic: string; handler: (event: AppEvent) => void }>(),

  rpc(method: string, params?: unknown): Promise<unknown> {
    engine.calls.push({ method, params });
    const answer = engine.answers[method];
    if (answer === undefined) return new Promise(() => {});
    const value = typeof answer === 'function' ? (answer as (params: unknown) => unknown)(params) : answer;
    return value instanceof RpcError ? Promise.reject(value) : Promise.resolve(value);
  },
  subscribe(topic: string, handler: (event: AppEvent) => void): () => void {
    const entry = { topic, handler };
    engine.handlers.add(entry);
    return () => void engine.handlers.delete(entry);
  },
  /** What the page asked of one method, in order. */
  asked: (method: string) => engine.calls.filter((call) => call.method === method).map((call) => call.params),
};
