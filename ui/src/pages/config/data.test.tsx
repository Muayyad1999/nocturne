// @vitest-environment happy-dom
/**
 * What is on screen follows the engine: a backup that lands anywhere refreshes
 * the history and the comparison somebody is reading, once per burst.
 */
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useCompare, useCoverage, useHistory, useRefreshAfterBackups, useVersion } from './data';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const engine = vi.hoisted(() => ({
  calls: [] as [string, Record<string, unknown>][],
  answer: (_method: string, _params: Record<string, unknown>): unknown => ({}),
  listeners: new Map<string, Set<(event: unknown) => void>>(),
}));
vi.mock('@/api/client', () => ({
  rpc: (method: string, params: Record<string, unknown>) => {
    engine.calls.push([method, params]);
    return Promise.resolve(engine.answer(method, params));
  },
  subscribe: (topic: string, handler: (event: unknown) => void) => {
    const of = engine.listeners.get(topic) ?? new Set();
    engine.listeners.set(topic, of.add(handler));
    return () => of.delete(handler);
  },
}));

let root: Root;
let host: HTMLElement;

beforeEach(() => {
  vi.useFakeTimers();
  engine.calls = [];
  engine.answer = () => ({});
  engine.listeners.clear();
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.useRealTimers();
});

const wait = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));
const happens = (topic: string, payload: unknown = {}) =>
  engine.listeners.get(topic)?.forEach((handler) => handler({ topic, payload, at: 1 }));

async function show(what: () => unknown): Promise<void> {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  const Shown = () => {
    what();
    return null;
  };
  act(() =>
    root.render(
      <QueryClientProvider client={client}>
        <Shown />
      </QueryClientProvider>,
    ),
  );
  await wait(10);
}

describe('a comparison of two devices', () => {
  it('is made again when a backup of either lands, once for a burst of them', async () => {
    await show(() => useCompare({ a: { device_id: 'd1' }, b: { device_id: 'd2' }, hide_own: true }));
    expect(engine.calls).toHaveLength(1);
    expect(engine.calls[0]).toEqual([
      'config.compare',
      { a: { device_id: 'd1' }, b: { device_id: 'd2' }, hide_own: true, context: 3 },
    ]);
    happens('config.changed');
    happens('config.changed');
    happens('config.saved');
    await wait(500);
    expect(engine.calls).toHaveLength(2);
  });

  it('is not asked for before there is another device', async () => {
    await show(() => useCompare(null));
    happens('config.changed');
    await wait(500);
    expect(engine.calls).toEqual([]);
  });
});

describe('a backup', () => {
  it('that found nothing new still moves the dates on screen, once it has ended', async () => {
    engine.answer = () => [];
    await show(() => {
      useRefreshAfterBackups();
      useCoverage();
      useHistory('d1', 'running');
    });
    const first = engine.calls.map(([method]) => method);
    expect(first).toEqual(['config.devices', 'config.versions']);

    // What says how far it is comes many times, and other jobs end all day long.
    happens('jobs.changed', { kind: 'config.backup', state: 'running' });
    happens('jobs.changed', { kind: 'collect.run', state: 'succeeded' });
    await wait(500);
    expect(engine.calls).toHaveLength(2);

    happens('jobs.changed', { kind: 'config.backup', state: 'succeeded' });
    await wait(500);
    expect(engine.calls.slice(2).map(([method]) => method)).toEqual(first);
  });

  it.each(['failed', 'cancelled'])('that %s says so in the list of devices', async (state) => {
    await show(() => {
      useRefreshAfterBackups();
      useCoverage();
    });
    happens('jobs.changed', { kind: 'config.backup', state });
    await wait(500);
    expect(engine.calls).toHaveLength(2);
  });
});

describe('a history', () => {
  it('is loaded a page at a time, and refreshed as a whole when a change says it is applied', async () => {
    const page = (from: number) =>
      Array.from({ length: from > 100 ? 100 : from }, (_, index) => ({ id: from - index }));
    engine.answer = (_, params) => page(params.before_id === undefined ? 130 : Number(params.before_id) - 1);
    let more: () => void = () => undefined;
    const seen: number[] = [];
    await show(() => {
      const history = useHistory('d1', 'startup');
      more = () => void history.fetchNextPage();
      seen.push(history.data?.pages.flat().length ?? 0);
    });
    expect(engine.calls).toEqual([
      ['config.versions', { device_id: 'd1', kind: 'startup', limit: 100, before_id: undefined }],
    ]);
    act(() => more());
    await wait(10);
    expect(engine.calls.at(-1)?.[1]).toMatchObject({ before_id: 31 });
    expect(seen.at(-1)).toBe(130);

    happens('changes.changed');
    await wait(500);
    // Both pages again: a title or a state may be on either.
    expect(engine.calls.map(([, params]) => params.before_id)).toEqual([undefined, 31, undefined, 31]);
  });

  it('follows the change of a version that lies beyond the loaded part, too', async () => {
    await show(() => useVersion(7));
    expect(engine.calls).toEqual([['config.versions', { version_ids: [7] }]]);
    happens('changes.changed');
    await wait(500);
    expect(engine.calls).toHaveLength(2);
  });
});
