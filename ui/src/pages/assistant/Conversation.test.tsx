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
import { act, type ReactNode } from 'react';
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
  /** `ai.chats.list`. */
  list: [] as { id: string }[],
  /** `ai.chats.create`: answered when the test says so. */
  creates: [] as { answer: (chat: { id: string }) => void; refuse: (failure: Error) => void }[],
  /** `ai.status`. */
  status: null as unknown,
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
    if (method === 'ai.chats.list') return [...engine.list];
    if (method === 'ai.chats.create') {
      return new Promise((answer, refuse) => engine.creates.push({ answer, refuse }));
    }
    if (method === 'ai.status') return engine.status;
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
const { Conversation } = await import('./Conversation');
const { useChatBootstrap } = await import('./useChats');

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

function draw(conversation: ReactNode): Promise<void> {
  act(() =>
    root.render(
      <QueryClientProvider client={queries}>
        <MemoryRouter>{conversation}</MemoryRouter>
      </QueryClientProvider>,
    ),
  );
  return settle();
}

async function show(chatId: string): Promise<void> {
  const bootstrap: ChatBootstrap = {
    chatId,
    chats: [],
    starting: false,
    loading: false,
    unavailable: null,
    error: null,
    newChat: async () => undefined,
    ensureChat: async () => chatId,
    select: () => undefined,
  };
  await draw(<Conversation bootstrap={bootstrap} onAddProvider={() => undefined} variant="dock" />);
}

/** The conversation as the screen has it, with the button that starts another. */
function Screen() {
  const bootstrap = useChatBootstrap();
  return (
    <>
      <button type="button" onClick={() => void bootstrap.newChat()}>
        New chat
      </button>
      <Conversation bootstrap={bootstrap} onAddProvider={() => undefined} variant="page" />
    </>
  );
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

function write(text: string): void {
  const field = host.querySelector('textarea')!;
  act(() => {
    // The way React hears of it: through the prototype's own setter.
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')?.set?.call(field, text);
    field.dispatchEvent(new Event('input', { bubbles: true }));
  });
}

function type(text: string): void {
  write(text);
  const field = host.querySelector('textarea')!;
  act(() => field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true })));
}

beforeEach(() => {
  engine.calls = [];
  engine.sends = [];
  engine.list = [];
  engine.creates = [];
  engine.status = { configured: true, redaction: true };
  useCurrentChat.setState({ chatId: null, starting: false });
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

  it('says where a piece of an answer is missing, and has the whole of it when the turn has ended', async () => {
    const asks = said('a', 't1', 'is Gi0/3 up?');
    engine.chats.set('a', async () => chat('a', [asks], 0, 't1'));
    await show('a');
    await tell('ai.event', { chat_id: 'a', turn_id: 't1', seq: 1, event: { type: 'text', delta: 'Gi0/3 is' } });
    expect(transcript()).not.toContain('did not reach this window');
    await tell('ai.event', { chat_id: 'a', turn_id: 't1', seq: 3, event: { type: 'text', delta: ' up.' } });
    // Between the two, and not after them: they do not make a sentence.
    expect(transcript()).toMatch(/Gi0\/3 is.*did not reach this window.*up\./);

    const answer: UiMessage = {
      ...said('a', 't1', 'Gi0/3 is not up.'),
      id: 'a-t1-answer',
      role: 'assistant',
    };
    engine.chats.set('a', async () => chat('a', [asks, answer], 4));
    await tell('ai.event', { chat_id: 'a', turn_id: 't1', seq: 4, event: { type: 'done', stop: 'end' } });
    expect(transcript()).toContain('Gi0/3 is not up.');
    expect(transcript()).not.toContain('did not reach this window');
  });

  it('leaves open what was opened in an answer, and the focus where it was, when the turn ends', async () => {
    const asks = said('a', 't1', 'what is at HQ?');
    engine.chats.set('a', async () => chat('a', [asks], 0, 't1'));
    await show('a');
    const hear = (seq: number, event: unknown) => tell('ai.event', { chat_id: 'a', turn_id: 't1', seq, event });
    await hear(1, { type: 'thinking', delta: 'The inventory has it.' });
    await hear(2, { type: 'tool_start', call_id: 'c1', name: 'list_devices', title: 'List devices', input_summary: 'site: HQ' });
    await hear(3, { type: 'tool_end', call_id: 'c1', status: 'ok', result_summary: '1 device' });
    await hear(4, { type: 'text', delta: 'One device.' });
    const opened = () =>
      [...host.querySelectorAll<HTMLElement>('[role="log"] button[aria-expanded]')].map(
        (header) => `${header.textContent} ${header.getAttribute('aria-expanded')}`,
      );
    act(() => button('Thinking')?.click());
    const step = host.querySelectorAll<HTMLElement>('[role="log"] button[aria-expanded]')[1]!;
    act(() => step.click());
    step.focus();
    const before = opened();
    expect(before).toEqual(['Thinking true', expect.stringMatching(/^List devices.* true$/)]);

    const answer: UiMessage = {
      ...said('a', 't1', ''),
      id: 'a-t1-answer',
      role: 'assistant',
      blocks: [
        { type: 'thinking', summary: 'The inventory has it.' },
        {
          type: 'tool',
          call_id: 'c1',
          name: 'list_devices',
          title: 'List devices',
          status: 'ok',
          input_summary: 'site: HQ',
          result_summary: '1 device',
        },
        { type: 'text', text: 'One device, core-rtr1.' },
      ],
    };
    engine.chats.set('a', async () => chat('a', [asks, answer], 5));
    await hear(5, { type: 'done', stop: 'end' });
    // The stored answer is what is shown now, and somebody is reading in it.
    expect(transcript()).toContain('One device, core-rtr1.');
    expect(opened()).toEqual(before);
    expect(document.activeElement).toBe(step);
  });

  it('shows every message of a turn that has more than one, and what each says', async () => {
    const error = vi.spyOn(console, 'error').mockImplementation(() => undefined);
    const again = (id: string, text: string): UiMessage => ({ ...said('a', 't1', text), id, role: 'assistant' });
    engine.chats.set('a', async () => chat('a', [said('a', 't1', 'hello'), again('1', 'Once.'), again('2', 'Twice.')], 0));
    await show('a');
    expect(transcript()).toMatch(/hello.*Once\..*Twice\./);
    expect(error).not.toHaveBeenCalled();
    error.mockRestore();
  });

  it('puts a new question below what was said before, and the answer below the question', async () => {
    const before: UiMessage = { ...said('a', 't1', 'Gi0/3 is up.'), id: 'a-t1-answer', role: 'assistant' };
    engine.chats.set('a', async () => chat('a', [said('a', 't1', 'is Gi0/3 up?'), before], 2));
    await show('a');
    type('and Gi0/4?');
    await settle();
    await act(async () => engine.sends[0]?.({ turn_id: 't2' }));
    await tell('ai.event', { chat_id: 'a', turn_id: 't2', seq: 3, event: { type: 'text', delta: 'It is down.' } });
    expect(transcript()).toMatch(/is Gi0\/3 up\?.*Gi0\/3 is up\..*and Gi0\/4\?.*It is down\./);
  });

  it('takes a message for the new chat though the answer in the old one is not finished', async () => {
    engine.list = [{ id: 'a' }];
    engine.chats.set('a', async () => chat('a', [said('a', 't1', 'the first question')], 0, 't1'));
    engine.chats.set('b', async () => chat('b', [], 0));
    await draw(<Screen />);
    await tell('ai.event', { chat_id: 'a', turn_id: 't1', seq: 1, event: { type: 'text', delta: 'First answer.' } });
    const field = () => host.querySelector('textarea')!;
    // In the old one it is held back, and stays in the field.
    type('too early');
    expect(field().value).toBe('too early');

    act(() => button('New chat')?.click());
    type('the second question');
    expect(field().value).toBe('');
    // Held back again until that one is taken: Enter twice is one message.
    type('and a third');
    expect(field().value).toBe('and a third');

    engine.list = [{ id: 'b' }, { id: 'a' }];
    await act(async () => engine.creates[0]?.answer({ id: 'b' }));
    await settle();
    const sent = engine.calls.filter((call) => call.method === 'ai.send');
    expect(sent.map((call) => [call.params.chat_id, call.params.text])).toEqual([['b', 'the second question']]);
  });

  it('takes a message for the new chat though the engine has not yet said that it has the last one', async () => {
    engine.list = [{ id: 'a' }];
    engine.chats.set('a', async () => chat('a', [], 0));
    engine.chats.set('b', async () => chat('b', [], 0));
    await draw(<Screen />);
    // Typed before the list has been read, it would be for a chat yet to be made.
    while (useCurrentChat.getState().chatId === null) await settle();
    type('the first question');
    act(() => button('New chat')?.click());
    type('the second question');
    engine.list = [{ id: 'b' }, { id: 'a' }];
    await act(async () => engine.creates[0]?.answer({ id: 'b' }));
    await settle();
    const sent = engine.calls.filter((call) => call.method === 'ai.send');
    expect(sent.map((call) => [call.params.chat_id, call.params.text])).toEqual([
      ['a', 'the first question'],
      ['b', 'the second question'],
    ]);
  });

  it('holds a message back again when the new chat could not be made', async () => {
    engine.list = [{ id: 'a' }];
    engine.chats.set('a', async () => chat('a', [said('a', 't1', 'the first question')], 0, 't1'));
    await draw(<Screen />);
    act(() => button('New chat')?.click());
    await act(async () => engine.creates[0]?.refuse(new RpcError('internal', 'the disk is full')));
    await settle();
    expect(host.textContent).toContain('the disk is full');
    type('the second question');
    expect(host.querySelector('textarea')!.value).toBe('the second question');
    expect(engine.calls.some((call) => call.method === 'ai.send')).toBe(false);
  });

  it('keeps the second thought open though the engine left out what was only line breaks between the two', async () => {
    const asks = said('a', 't1', 'what is at HQ?');
    engine.chats.set('a', async () => chat('a', [asks], 0, 't1'));
    await show('a');
    const call = { call_id: 'c1', name: 'list_devices', title: 'List devices' };
    const events = [
      { type: 'thinking', delta: 'First I look.' },
      { type: 'text', delta: '\n\n' },
      { type: 'tool_start', ...call, input_summary: '' },
      { type: 'tool_end', call_id: 'c1', status: 'ok', result_summary: '1 device' },
      { type: 'thinking', delta: 'Then I think.' },
      { type: 'text', delta: 'One device.' },
    ];
    for (const [at, event] of events.entries()) {
      await tell('ai.event', { chat_id: 'a', turn_id: 't1', seq: at + 1, event });
    }
    const thoughts = () => [...host.querySelectorAll('button')].filter((one) => one.textContent === 'Thinking');
    act(() => thoughts()[1]!.click());
    expect(transcript()).toContain('Then I think.');

    const answer: UiMessage = {
      ...said('a', 't1', ''),
      id: 'a-t1-answer',
      role: 'assistant',
      blocks: [
        { type: 'thinking', summary: 'First I look.' },
        { type: 'tool', ...call, status: 'ok', input_summary: '', result_summary: '1 device' },
        { type: 'thinking', summary: 'Then I think.' },
        { type: 'text', text: 'One device.' },
      ],
    };
    engine.chats.set('a', async () => chat('a', [asks, answer], 7));
    await tell('ai.event', { chat_id: 'a', turn_id: 't1', seq: 7, event: { type: 'done', stop: 'end' } });
    expect(thoughts().map((one) => one.getAttribute('aria-expanded'))).toEqual(['false', 'true']);
    expect(transcript()).toContain('Then I think.');
  });

  it('puts a message that was not sent back into the field, above what was typed since', async () => {
    engine.list = [{ id: 'a' }];
    engine.chats.set('a', async () => chat('a', [], 0));
    await draw(<Screen />);
    const field = () => host.querySelector('textarea')!;
    const refuse = async () => {
      await act(async () => engine.creates.at(-1)?.refuse(new RpcError('internal', 'the disk is full')));
      await settle();
    };
    act(() => button('New chat')?.click());
    type('the first question');
    expect(field().value).toBe('');
    await refuse();
    expect(field().value).toBe('the first question');

    act(() => button('New chat')?.click());
    type('the first question');
    write('and the second');
    await refuse();
    expect(field().value).toBe('the first question\n\nand the second');
    expect(engine.calls.some((call) => call.method === 'ai.send')).toBe(false);
  });

  it('does not leave a message in the field that went out before it was known whether there is a model', async () => {
    engine.status = new Promise(() => undefined);
    engine.chats.set('a', async () => chat('a', [], 0));
    await show('a');
    type('is Gi0/3 up?');
    await settle();
    expect(engine.sends).toHaveLength(1);
    await act(async () => engine.sends[0]?.({ turn_id: 't1' }));
    await settle();
    expect(transcript()).toContain('is Gi0/3 up?');
    expect(host.querySelector('textarea')!.value).toBe('');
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
