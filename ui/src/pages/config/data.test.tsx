// @vitest-environment happy-dom
/**
 * What is on screen follows the engine: a backup that lands anywhere refreshes
 * the history and the comparison somebody is reading, once per burst.
 */
import { focusManager, QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, useState } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  useClearIntended,
  useCompare,
  useConfigText,
  useCoverage,
  useDeleteVersions,
  useDiff,
  useDrift,
  useHistory,
  useIntended,
  usePin,
  useRefreshAfterBackups,
  useSetIntended,
  useUnsavedLines,
  useVersion,
} from './data';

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

async function show(what: () => unknown, staleTime = Infinity): Promise<void> {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime } } });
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
    await show(() => useCompare({ a: { device_id: 'd1' }, b: { device_id: 'd2' }, hide_own: true }, ['d1', 'd2']));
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

  it('keeps the last answer on screen only while it is about the same two, and hides what is to be hidden', async () => {
    engine.answer = (_, params) =>
      new Promise((resolve) => setTimeout(() => resolve({ of: params }), 1_000)) as unknown;
    let choose: (next: { other?: string; hide_own?: boolean; redact?: boolean }) => void = () => undefined;
    let shown: unknown;
    await show(() => {
      const [asked, setAsked] = useState({ other: 'd2', hide_own: false, redact: true });
      choose = (next) => setAsked({ ...asked, ...next });
      const { other, ...how } = asked;
      shown = useCompare({ a: { device_id: 'd1' }, b: { device_id: other }, ...how }, ['d1', other]).data;
    });
    const answered = () => (shown as { of: object } | undefined)?.of;
    await wait(1_100);
    expect(answered()).toMatchObject({ b: { device_id: 'd2' }, hide_own: false });

    act(() => choose({ redact: false, hide_own: true }));
    expect(answered()).toMatchObject({ redact: true, hide_own: false });
    await wait(1_100);
    expect(answered()).toMatchObject({ redact: false });
    // Nothing is known yet that could stand there without them, and they go at once.
    act(() => choose({ redact: true }));
    expect(shown).toBeUndefined();
    await wait(1_100);
    expect(answered()).toMatchObject({ redact: true, hide_own: true });

    act(() => choose({ other: 'd3' }));
    expect(shown).toBeUndefined();
    await wait(1_100);
    expect(answered()).toMatchObject({ b: { device_id: 'd3' } });
  });

  it('is not asked for before there is another device', async () => {
    await show(() => useCompare(null, ['d1']));
    happens('config.changed');
    await wait(500);
    expect(engine.calls).toEqual([]);
  });
});

describe('secrets in clear', () => {
  const texts = () => {
    useRefreshAfterBackups();
    useConfigText(7, false);
    useDiff(6, 7, false);
    useUnsavedLines('d1', false);
    useCompare({ a: { device_id: 'd1' }, b: { device_id: 'd2' }, redact: false }, ['d1', 'd2']);
  };

  it('are not read again, and recorded again as looked at, because of a backup', async () => {
    await show(texts);
    expect(engine.calls).toHaveLength(4);
    for (const device_id of ['d3', 'd4']) happens('config.changed', { device_id });
    // Old versions of the very device: its newest is the text on screen all the same.
    happens('config.deleted', { device_ids: ['d1', 'd3'], version_ids: [1] });
    happens('config.pinned', { device_id: 'd1', version_id: 7, pinned: true });
    happens('jobs.changed', { kind: 'config.backup', state: 'succeeded' });
    await wait(500);
    expect(engine.calls).toHaveLength(4);
  });

  it('are not read again because somebody comes back to the window', async () => {
    const back = async () => {
      focusManager.setFocused(false);
      focusManager.setFocused(true);
      await wait(500);
      focusManager.setFocused(undefined);
    };
    await show(texts, 0);
    await back();
    expect(engine.calls).toHaveLength(4);

    // Hidden ones are brought up to date like everything else.
    await show(() => useConfigText(7, true), 0);
    await back();
    expect(engine.calls.slice(4).length).toBeGreaterThan(1);
  });

  it('are followed when the device they are of has another configuration', async () => {
    await show(texts);
    happens('config.changed', { device_id: 'd1' });
    await wait(500);
    // A stored version is what it is; what the device runs now is another text.
    expect(engine.calls.slice(4).map(([method, params]) => [method, params.unsaved])).toEqual([
      ['config.diff', true],
      ['config.compare', undefined],
    ]);
  });

  it('are not read again because old versions were deleted', async () => {
    engine.answer = () => [];
    let remove: () => void = () => undefined;
    await show(() => {
      texts();
      useHistory('d1', 'running');
      const mutation = useDeleteVersions();
      remove = () => mutation.mutate({ version_ids: [3] });
    });
    const before = engine.calls.length;
    act(() => remove());
    await wait(500);
    expect(engine.calls.slice(before).map(([method]) => method)).toEqual(['config.delete', 'config.versions']);
  });

  it('are not read again because the intended configuration was set or cleared', async () => {
    let set: () => void = () => undefined;
    let clear: () => void = () => undefined;
    await show(() => {
      texts();
      useIntended('d1');
      useDrift('d1', true);
      const [setting, clearing] = [useSetIntended(), useClearIntended()];
      set = () => setting.mutate({ device_id: 'd1', text: 'hostname SW1', exact: false });
      clear = () => clearing.mutate({ device_id: 'd1' });
    });
    for (const [write, method] of [
      [() => set(), 'config.intended.set'],
      [() => clear(), 'config.intended.clear'],
    ] as const) {
      const before = engine.calls.length;
      act(write);
      await wait(500);
      // What it is about is read again, and nothing else.
      expect(engine.calls.slice(before).map(([called]) => called)).toEqual([
        method,
        'config.intended.get',
        'config.drift',
      ]);
    }
  });

  it('are not read again because the version was pinned', async () => {
    engine.answer = () => [];
    let pin: () => void = () => undefined;
    await show(() => {
      useConfigText(7, false);
      useHistory('d1', 'running');
      const mutation = usePin();
      pin = () => mutation.mutate({ version_id: 7, reason: 'before the core swap' });
    });
    act(() => pin());
    await wait(500);
    expect(engine.calls.map(([method]) => method)).toEqual([
      'config.get',
      'config.versions',
      'config.pin',
      'config.versions',
    ]);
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
    // The lines of a long history are counted after its list has been given.
    happens('config.counted', { device_ids: ['d1'] });
    await wait(500);
    expect(engine.calls).toHaveLength(6);
  });

  it('follows the change of a version that lies beyond the loaded part, too', async () => {
    await show(() => useVersion(7));
    expect(engine.calls).toEqual([['config.versions', { version_ids: [7] }]]);
    happens('changes.changed');
    await wait(500);
    expect(engine.calls).toHaveLength(2);
  });
});
