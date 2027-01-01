import { afterEach, beforeEach, describe, expect, it, vi, type MockInstance } from 'vitest';
import { useConnection } from './connection';
import type { AppEvent } from './events';
import { QueryObserver } from '@tanstack/react-query';
import { LAG_REFETCH_MS, bindQueryClient, createQueryClient } from './queryClient';

const backend = vi.hoisted(() => ({
  handlers: new Map<string, (event: AppEvent) => void>(),
}));

vi.mock('./client', () => ({
  subscribe: (topic: string, handler: (event: AppEvent) => void) => {
    backend.handlers.set(topic, handler);
    return () => backend.handlers.delete(topic);
  },
}));

describe('createQueryClient', () => {
  it('does not depend on the machine being online and does not retry by itself', () => {
    const { queries, mutations } = createQueryClient().getDefaultOptions();
    expect(queries?.networkMode).toBe('always');
    expect(queries?.retry).toBe(false);
    expect(mutations?.networkMode).toBe('always');
    expect(mutations?.retry).toBe(false);
  });
});

describe('bindQueryClient', () => {
  const queryClient = createQueryClient();
  let invalidate: MockInstance<typeof queryClient.invalidateQueries>;
  let unbind: () => void;

  beforeEach(() => {
    invalidate = vi.spyOn(queryClient, 'invalidateQueries');
    useConnection.setState({ state: 'connecting', transport: 'http' });
    unbind = bindQueryClient(queryClient);
  });

  afterEach(() => unbind());

  it('refetches everything when the server says events were dropped', async () => {
    backend.handlers.get('events.lagged')?.({ topic: 'events.lagged', payload: { missed: 12 }, at: 1 });
    await vi.waitFor(() => expect(invalidate).toHaveBeenCalledTimes(1));
    expect(invalidate).toHaveBeenCalledWith();
  });

  it('does nothing on the first connection: there is nothing stale yet', () => {
    useConnection.setState({ state: 'online' });
    expect(invalidate).not.toHaveBeenCalled();
  });

  it('refetches everything when the stream comes back after a break', async () => {
    useConnection.setState({ state: 'online' });
    useConnection.setState({ state: 'offline' });
    expect(invalidate).not.toHaveBeenCalled();
    useConnection.setState({ state: 'online' });
    await vi.waitFor(() => expect(invalidate).toHaveBeenCalledTimes(1));

    // Changes that are not a reconnect do not refetch.
    useConnection.setState({ transport: 'http' });
    expect(invalidate).toHaveBeenCalledTimes(1);
  });

  it('stops reacting once unbound', async () => {
    useConnection.setState({ state: 'online' });
    unbind();
    expect(backend.handlers.has('events.lagged')).toBe(false);
    useConnection.setState({ state: 'offline' });
    useConnection.setState({ state: 'online' });
    await new Promise((resolve) => setTimeout(resolve, 10));
    expect(invalidate).not.toHaveBeenCalled();
  });

  it('refetches what was read before a first connection that took several tries', async () => {
    useConnection.setState({ state: 'offline' });
    useConnection.setState({ state: 'online' });
    await vi.waitFor(() => expect(invalidate).toHaveBeenCalledTimes(1));
  });
});

/** A backend whose answers the test gives, in any order, and a screen that reads from it. */
function screen(key: string) {
  const queryClient = createQueryClient();
  const asked: ((answer: string) => void)[] = [];
  const observer = new QueryObserver(queryClient, {
    queryKey: [key],
    queryFn: () => new Promise<string>((resolve) => asked.push(resolve)),
  });
  const stop = observer.subscribe(() => undefined);
  const unbind = bindQueryClient(queryClient);
  return {
    asked,
    shows: () => observer.getCurrentResult().data,
    close() {
      unbind();
      stop();
      queryClient.clear();
    },
  };
}

const lagged = () => backend.handlers.get('events.lagged')?.({ topic: 'events.lagged', payload: { missed: 1 }, at: 1 });

describe('what a screen shows after a gap', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    useConnection.setState({ state: 'connecting', transport: 'http' });
  });

  afterEach(() => vi.useRealTimers());

  it('asks again for a first answer that was on its way when the stream broke', async () => {
    const page = screen('first');
    useConnection.setState({ state: 'online' });
    expect(page.asked).toHaveLength(1);

    useConnection.setState({ state: 'offline' });
    useConnection.setState({ state: 'online' });
    await vi.advanceTimersByTimeAsync(0);
    expect(page.asked, 'a question asked over the dead connection is not waited for').toHaveLength(2);

    page.asked[1]?.('now');
    await vi.advanceTimersByTimeAsync(0);
    expect(page.shows()).toBe('now');
    page.asked[0]?.('before the gap');
    await vi.advanceTimersByTimeAsync(0);
    expect(page.shows()).toBe('now');
    page.close();
  });

  it('lets a refetch finish while the server goes on saying that events were dropped, and reads once more', async () => {
    const page = screen('lagging');
    page.asked[0]?.('first');
    await vi.advanceTimersByTimeAsync(0);

    for (let n = 0; n < 20; n += 1) {
      lagged();
      await vi.advanceTimersByTimeAsync(10);
    }
    expect(page.asked).toHaveLength(2);
    page.asked[1]?.('second');
    await vi.advanceTimersByTimeAsync(0);
    expect(page.shows()).toBe('second');
    expect(page.asked, 'what was dropped meanwhile').toHaveLength(3);
    page.asked[2]?.('third');
    await vi.advanceTimersByTimeAsync(LAG_REFETCH_MS);
    expect(page.shows()).toBe('third');
    expect(page.asked).toHaveLength(3);
    page.close();
  });

  it('does not let one slow answer hold up everything else for ever', async () => {
    const page = screen('slow');
    page.asked[0]?.('first');
    await vi.advanceTimersByTimeAsync(0);
    lagged();
    await vi.advanceTimersByTimeAsync(0);
    lagged();
    await vi.advanceTimersByTimeAsync(LAG_REFETCH_MS - 1);
    expect(page.asked).toHaveLength(2);
    await vi.advanceTimersByTimeAsync(1);
    expect(page.asked).toHaveLength(3);
    page.close();
  });
});
