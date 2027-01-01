// @vitest-environment happy-dom
/**
 * Which conversation is open when there is none to open: at the first start,
 * and after the last one was deleted. The dock and the screen can both be
 * there, each with this hook, and they show the same conversation.
 */
import { QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import type { AppEvent } from '@/api/events';
import { INVALIDATION_WINDOW_MS } from '@/api/hooks';
import { createQueryClient } from '@/api/queryClient';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const engine = vi.hoisted(() => ({
  chats: [] as { id: string }[],
  made: 0,
  /** `ai.chats.create` fails with this. */
  broken: null as Error | null,
  /** The list goes on saying what it said before. */
  stuck: false,
  handlers: new Map<string, Set<(event: AppEvent<never>) => void>>(),
}));

vi.mock('@/api/client', async () => ({
  rpc: async (method: string) => {
    if (method === 'ai.chats.list') return engine.stuck ? [] : [...engine.chats];
    if (method === 'ai.chats.create') {
      if (engine.broken) throw engine.broken;
      engine.made += 1;
      const chat = { id: `chat ${engine.made}` };
      engine.chats = [chat, ...engine.chats];
      return chat;
    }
    return [];
  },
  subscribe: (topic: string, handler: (event: AppEvent<never>) => void) => {
    const set = engine.handlers.get(topic) ?? new Set();
    engine.handlers.set(topic, set.add(handler));
    return () => set.delete(handler);
  },
  useConnection: (await import('@/api/connection')).useConnection,
}));

const { useCurrentChat } = await import('./chat');
const { useChatBootstrap } = await import('./useChats');

let root: Root;
/** The conversation each window has open. */
let open: (string | null)[];
/** What each window says went wrong. */
let wrong: (string | undefined)[];
/** What *New chat* and Retry do, in each window. */
let again: (() => Promise<void>)[];

function Window({ at }: { at: number }) {
  const { chatId, error, newChat } = useChatBootstrap();
  open[at] = chatId;
  wrong[at] = error?.message;
  again[at] = newChat;
  return null;
}

/** Long enough for what was changed to be read again, and for what that leads to. */
const settle = () => act(() => vi.advanceTimersByTimeAsync(4 * INVALIDATION_WINDOW_MS));

async function start(windows: number): Promise<void> {
  open = [];
  wrong = [];
  again = [];
  act(() =>
    root.render(
      <QueryClientProvider client={createQueryClient()}>
        {Array.from({ length: windows }, (_, at) => (
          <Window key={at} at={at} />
        ))}
      </QueryClientProvider>,
    ),
  );
  await settle();
}

async function remove(id: string): Promise<void> {
  engine.chats = engine.chats.filter((chat) => chat.id !== id);
  const event = { topic: 'ai.chats.changed', payload: { id, deleted: true } as never, at: 0 };
  for (const handler of [...(engine.handlers.get('ai.chats.changed') ?? [])]) handler(event);
  await settle();
}

beforeEach(() => {
  vi.useFakeTimers();
  Object.assign(engine, { chats: [], made: 0, stuck: false, broken: null });
  engine.handlers.clear();
  useCurrentChat.setState({ chatId: null });
  root = createRoot(document.createElement('div'));
});

afterEach(() => {
  act(() => root.unmount());
  vi.useRealTimers();
});

describe('the conversation that is open', () => {
  it('is one and the same for the dock and the screen at the first start', async () => {
    await start(2);
    expect(open).toEqual(['chat 1', 'chat 1']);
    expect(engine.made).toBe(1);
  });

  it.each([1, 2])('is a new one after the only one was deleted, with %i open', async (windows) => {
    await start(windows);
    await remove('chat 1');
    expect(open).toEqual(Array(windows).fill('chat 2'));
    // As often as it is done, and one each time.
    await remove('chat 2');
    expect(open).toEqual(Array(windows).fill('chat 3'));
    expect(engine.made).toBe(3);
  });

  it('is none after the only one was deleted, when another cannot be made', async () => {
    await start(2);
    engine.broken = new RpcError('internal', 'the disk is full');
    await remove('chat 1');
    // Not the one that is gone: its words would stay on the screen, and the
    // next message would be refused.
    expect(open).toEqual([null, null]);
    expect(wrong).toEqual(['the disk is full', 'the disk is full']);
  });

  it('is there for both when one of them has got hold of it, after neither could', async () => {
    engine.broken = new RpcError('internal', 'the disk is full');
    await start(2);
    expect(wrong).toEqual(['the disk is full', 'the disk is full']);
    engine.broken = null;
    act(() => void again[0]?.());
    await settle();
    expect(open).toEqual(['chat 1', 'chat 1']);
    // The other one would stand there with an error and a Retry that makes a second.
    expect(wrong).toEqual([undefined, undefined]);
    expect(engine.made).toBe(1);
  });

  it('stays while the list does not have it yet', async () => {
    engine.stuck = true;
    await start(1);
    await settle();
    // Not deleted: just made, by a backend whose list is behind. Taken for
    // deleted, it would be replaced by the next, and so on for ever.
    expect(open).toEqual(['chat 1']);
    expect(engine.made).toBe(1);
  });
});
