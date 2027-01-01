// @vitest-environment happy-dom
/**
 * The conversation on the screen, while the chat it shows is changed under
 * it, or cannot be read.
 *
 * What the stream keeps of a chat is in `chat.test.ts`. This is about what a
 * person can still see and answer: that needs the hook, the transcript and
 * the card together, with the test in the engine's place.
 */
import { QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useConnection } from '@/api/connection';
import { RpcError } from '@/api/errors';
import type { AppEvent } from '@/api/events';
import { createQueryClient } from '@/api/queryClient';
import type { AiChatView, AiQuestion, UiMessage } from '@/api/types/ai';
import { useVaultGate } from '@/app/VaultGate/gate';
import type { ChatBootstrap } from './useChats';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const engine = vi.hoisted(() => ({
  calls: [] as { method: string; params: Record<string, unknown> }[],
  /** `ai.chats.get`, by chat. */
  chats: new Map<string, () => Promise<unknown>>(),
  /** `ai.send`: answered when the test says so. */
  sends: [] as ((answer: { turn_id: string }) => void)[],
  handlers: new Map<string, Set<(event: AppEvent<never>) => void>>(),
  vault: 'open' as string,
}));

vi.mock('@/api/client', async () => ({
  rpc: async (method: string, params: Record<string, unknown> = {}) => {
    engine.calls.push({ method, params });
    if (method === 'ai.chats.get') return engine.chats.get(String(params.id))?.();
    if (method === 'ai.send') return new Promise((answer) => engine.sends.push(answer));
    if (method === 'ai.approve') return { answered: true };
    if (method === 'vault.state') return { state: engine.vault, since: 1 };
    if (method === 'ai.status') return { configured: true, redaction: true };
    return [];
  },
  subscribe: (topic: string, handler: (event: AppEvent<never>) => void) => {
    const set = engine.handlers.get(topic) ?? new Set();
    engine.handlers.set(topic, set.add(handler));
    return () => set.delete(handler);
  },
  useConnection: (await import('@/api/connection')).useConnection,
}));

const { Conversation } = await import('./Conversation');

function chat(
  id: string,
  messages: UiMessage[],
  seq: number,
  running: string | null = null,
  approvals: AiQuestion[] = [],
): AiChatView {
  return {
    chat: {
      id,
      title: id,
      created_at: 0,
      updated_at: 0,
      provider_id: 'p',
      provider_kind: 'openai',
      model: 'm',
      messages: messages.length,
      seq: 0,
      generation: 1,
      pending_turn: running,
      prefix: '',
    },
    messages,
    seq,
    approvals,
  };
}

function said(id: string, turn: string, text: string): UiMessage {
  return { id: `${id}-${turn}`, chat_id: id, turn_id: turn, role: 'user', at: 0, blocks: [{ type: 'text', text }] };
}

const asked: AiQuestion = {
  call_id: 'c1',
  name: 'run_commands',
  title: 'Run commands',
  detail: 'devices: core-rtr1 · commands: show version',
};
const question = { type: 'approval_needed', ...asked } as const;

let root: Root;
let host: HTMLElement;
let queries: ReturnType<typeof createQueryClient>;

/** Lets what is on its way arrive, and React draw it. */
const settle = () => act(() => new Promise<void>((done) => setTimeout(done, 0)));

async function show(chatId: string): Promise<void> {
  const bootstrap: ChatBootstrap = {
    chatId,
    chats: [],
    loading: false,
    unavailable: null,
    error: null,
    newChat: async () => undefined,
    ensureChat: async () => chatId,
    select: () => undefined,
  };
  act(() =>
    root.render(
      <QueryClientProvider client={queries}>
        <MemoryRouter>
          <Conversation bootstrap={bootstrap} onAddProvider={() => undefined} variant="dock" />
        </MemoryRouter>
      </QueryClientProvider>,
    ),
  );
  await settle();
}

async function tell(topic: string, payload: unknown): Promise<void> {
  act(() => {
    for (const handler of [...(engine.handlers.get(topic) ?? [])]) handler({ topic, payload: payload as never, at: 0 });
  });
  await settle();
}

const card = () => host.querySelector<HTMLElement>('[role="group"][aria-label="Approval needed"]');
const button = (name: string) =>
  [...host.querySelectorAll('button')].find((candidate) => candidate.textContent?.trim() === name);
const transcript = () => host.querySelector('[role="log"]')?.textContent ?? '';

function type(text: string): void {
  const field = host.querySelector('textarea')!;
  act(() => {
    // The way React hears of it: through the prototype's own setter.
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')?.set?.call(field, text);
    field.dispatchEvent(new Event('input', { bubbles: true }));
  });
  act(() => field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true })));
}

beforeEach(() => {
  engine.calls = [];
  engine.sends = [];
  engine.chats.clear();
  engine.handlers.clear();
  engine.vault = 'open';
  useVaultGate.setState({ carriedOn: null, sought: false });
  useConnection.setState({ state: 'online' });
  queries = createQueryClient();
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  queries.clear();
  document.body.replaceChildren();
});

describe('the conversation', () => {
  it('keeps the question a turn is waiting on, and its answer, when the chat cannot be read again', async () => {
    engine.chats.set('a', async () => chat('a', [said('a', 't1', 'read the version')], 0, 't1'));
    await show('a');
    await tell('ai.event', { chat_id: 'a', turn_id: 't1', seq: 1, event: question });
    expect(card()?.textContent).toContain('show version');

    engine.chats.set('a', async () => {
      throw new RpcError('internal', 'the store is locked');
    });
    await tell('ai.chats.changed', { id: 'a' });

    // It says that what is above may be behind, and still asks.
    expect(host.textContent).toContain('This conversation could not be read again');
    expect(host.textContent).toContain('the store is locked');
    expect(transcript()).toContain('read the version');
    expect(card()?.textContent).toContain('show version');
    act(() => button('Allow')?.click());
    expect(engine.calls.at(-1)).toEqual({
      method: 'ai.approve',
      params: { chat_id: 'a', call_id: 'c1', allow: true },
    });

    // Read again, it stops saying so.
    engine.chats.set('a', async () => chat('a', [said('a', 't1', 'read the version')], 1, 't1', [asked]));
    act(() => button('Try again')?.click());
    await settle();
    expect(host.textContent).not.toContain('could not be read');
    expect(card()).not.toBeNull();
  });

  it('asks what the turn was waiting for before the page was opened, and takes the answer', async () => {
    engine.chats.set('a', async () => chat('a', [said('a', 't1', 'read the version')], 5, 't1', [asked]));
    await show('a');
    expect(card()?.textContent).toContain('show version');
    expect(transcript()).toContain('already being written');
    act(() => button('Deny')?.click());
    expect(engine.calls.at(-1)).toEqual({
      method: 'ai.approve',
      params: { chat_id: 'a', call_id: 'c1', allow: false },
    });
  });

  it('says that a chat could not be read when there is nothing of it to show', async () => {
    engine.chats.set('a', async () => {
      throw new RpcError('not_found', 'there is no such chat');
    });
    await show('a');
    expect(transcript()).toContain('This conversation could not be read');
    expect(transcript()).toContain('there is no such chat');
  });

  it('takes the question of one chat away with it, and hears no more of it in the next', async () => {
    engine.chats.set('a', async () => chat('a', [said('a', 't1', 'in the first chat')], 0, 't1'));
    // The second chat takes its time.
    let answer: (view: AiChatView) => void = () => undefined;
    engine.chats.set('b', () => new Promise((done) => (answer = done)));
    await show('a');
    await tell('ai.event', { chat_id: 'a', turn_id: 't1', seq: 1, event: question });
    expect(card()).not.toBeNull();

    await show('b');
    // Before anything of the second chat is known, nothing of the first is left:
    // its card would send the answer to the wrong chat.
    expect(card()).toBeNull();
    expect(transcript()).not.toContain('in the first chat');
    await tell('ai.event', { chat_id: 'a', turn_id: 't1', seq: 2, event: { ...question, call_id: 'c2' } });
    act(() => answer(chat('b', [said('b', 't9', 'in the second chat')], 0)));
    await settle();
    expect(transcript()).toContain('in the second chat');
    expect(card()).toBeNull();
  });

  it('keeps the chat on the screen when an answer about the one before it comes late', async () => {
    let late: (view: AiChatView) => void = () => undefined;
    engine.chats.set('a', () => new Promise((done) => (late = done)));
    engine.chats.set('b', async () => chat('b', [said('b', 't9', 'in the second chat')], 0));
    await show('a');
    await show('b');
    expect(transcript()).toContain('in the second chat');
    act(() => late(chat('a', [said('a', 't1', 'in the first chat')], 0)));
    await settle();
    expect(transcript()).toContain('in the second chat');
    expect(transcript()).not.toContain('in the first chat');
  });

  it('shows a message in the chat it was sent to, and in no other', async () => {
    engine.chats.set('a', async () => chat('a', [], 0));
    engine.chats.set('b', async () => chat('b', [said('b', 't9', 'in the second chat')], 0));
    await show('a');
    type('is Gi0/3 up?');
    await settle();
    expect(engine.calls.find((call) => call.method === 'ai.send')?.params).toMatchObject({ chat_id: 'a' });

    // The window moves on before the engine has answered.
    await show('b');
    engine.sends.shift()?.({ turn_id: 't1' });
    await settle();
    expect(transcript()).toContain('in the second chat');
    expect(transcript()).not.toContain('is Gi0/3 up?');
    // Nor does the second chat wait for an answer nobody asked it for.
    expect(host.querySelector('button[aria-label="Stop"]')).toBeNull();
  });

  it('keeps a message in its field while the vault is locked, says why, and asks for the password', async () => {
    engine.chats.set('a', async () => chat('a', [], 0));
    engine.vault = 'locked';
    useVaultGate.setState({ carriedOn: 1 });
    await show('a');
    type('why is Gi0/3 down?');
    await settle();
    expect(engine.calls.map(({ method }) => method)).not.toContain('ai.send');
    expect(host.querySelector('textarea')?.value).toBe('why is Gi0/3 down?');
    expect(transcript()).toContain('Your message was not sent');
    expect(useVaultGate.getState().carriedOn, 'the question is open again').toBeNull();

    // Unlocked, nothing says so any more, and the same message goes out.
    engine.vault = 'unlocked';
    await tell('vault.changed', { state: 'unlocked', since: 2 });
    await act(() => new Promise<void>((done) => setTimeout(done, 70)));
    await settle();
    expect(transcript()).not.toContain('Your message was not sent');
    type('why is Gi0/3 down?');
    await settle();
    expect(engine.calls.find((call) => call.method === 'ai.send')?.params).toMatchObject({ text: 'why is Gi0/3 down?' });
  });
});
