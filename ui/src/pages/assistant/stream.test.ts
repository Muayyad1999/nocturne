import { describe, expect, it } from 'vitest';
import type { AiChatView, AiEvent, AiEventEnvelope, AiQuestion, UiMessage } from '@/api/types/ai';
import { ChatStream, isAnswering } from './stream';

const CHAT = 'chat1';
const TURN = 'turn1';

function event(seq: number, event: AiEvent, turn = TURN): AiEventEnvelope {
  return { chat_id: CHAT, turn_id: turn, seq, event };
}

function stored(turn: string, role: 'user' | 'assistant', text: string, id = `m${turn}${role}`): UiMessage {
  return { id, chat_id: CHAT, turn_id: turn, role, at: 1, blocks: [{ type: 'text', text }] };
}

/**
 * An answer of `ai.chats.get`. The chat's own number is the one the engine
 * stored when a turn last ended: it stays behind while one runs.
 */
function view(
  messages: UiMessage[],
  seq: number,
  pendingTurn?: string,
  { storedAt = pendingTurn ? 0 : seq, approvals = [] }: { storedAt?: number; approvals?: AiQuestion[] } = {},
): AiChatView {
  return {
    chat: {
      id: CHAT,
      title: 'a chat',
      created_at: 1,
      updated_at: 1,
      provider_id: 'p1',
      provider_kind: 'openai',
      model: 'm',
      messages: messages.length,
      seq: storedAt,
      generation: 1,
      pending_turn: pendingTurn ?? null,
      prefix: 'x',
    },
    messages,
    seq,
    approvals,
  };
}

/** A question about one call, as the list of a read has it and as an event asks it. */
function ask(call_id: string, detail = 'devices: core-rtr1 · commands: show version') {
  const question: AiQuestion = { call_id, name: 'run_commands', title: 'Run commands', detail };
  return { question, event: { type: 'approval_needed', ...question } as const };
}

/** The text of the live turn, as it would read on screen. */
function liveText(stream: ChatStream): string {
  return (stream.snapshot().live?.blocks ?? [])
    .map((block) => (block.type === 'text' ? block.text : ''))
    .join('');
}

describe('ChatStream', () => {
  it('holds events that arrive before the chat has been read, then applies them in order', () => {
    const stream = new ChatStream();
    stream.receive(event(2, { type: 'text', delta: 'world' }));
    stream.receive(event(1, { type: 'text', delta: 'hello ' }));
    expect(stream.snapshot().live).toBeNull();

    stream.attach(view([stored(TURN, 'user', 'hi')], 0));

    expect(liveText(stream)).toBe('hello world');
    expect(stream.snapshot().gap).toBe(false);

    // And what comes next follows on from the highest number, not the latest.
    stream.receive(event(3, { type: 'text', delta: '!' }));
    expect(liveText(stream)).toBe('hello world!');
    expect(stream.snapshot().gap).toBe(false);
  });

  it('drops the events the snapshot already covers, so a reload cannot say it twice', () => {
    const stream = new ChatStream();
    stream.attach(view([stored(TURN, 'user', 'hi')], 0));
    stream.receive(event(1, { type: 'text', delta: 'the port is down' }));

    // The turn finished; the read brings the stored message and a higher seq.
    const finished = [stored(TURN, 'user', 'hi'), stored(TURN, 'assistant', 'the port is down')];
    stream.attach(view(finished, 2));

    expect(stream.snapshot().live).toBeNull();
    expect(stream.snapshot().messages).toHaveLength(2);

    // A duplicate delivery of an event already covered changes nothing.
    stream.receive(event(1, { type: 'text', delta: 'the port is down' }));
    stream.receive(event(2, { type: 'done', stop: 'end' }));
    expect(stream.snapshot().live).toBeNull();
    expect(stream.snapshot().messages.map((message) => message.blocks[0])).toEqual([
      { type: 'text', text: 'hi' },
      { type: 'text', text: 'the port is down' },
    ]);
  });

  it('a jump in the numbers asks for a read, and what is missing is drawn as missing', () => {
    const stream = new ChatStream();
    stream.attach(view([], 0));
    stream.receive(event(1, { type: 'usage', input_tokens: 900, output_tokens: 20 }));
    stream.receive(event(2, { type: 'text', delta: 'The port is ' }));
    // Event 3 said "not ".
    stream.receive(event(4, { type: 'text', delta: 'down' }));
    stream.receive(event(5, { type: 'text', delta: '.' }));

    expect(stream.snapshot().gap).toBe(true);
    // Never "The port is down.".
    expect(stream.snapshot().live?.blocks).toEqual([
      { type: 'text', text: 'The port is ' },
      { type: 'missed' },
      { type: 'text', text: 'down.' },
    ]);
    // A sum over the events that did arrive would be a wrong number.
    expect(stream.snapshot().live?.usage).toBeNull();

    // A read while the turn is running holds none of it, so it settles the
    // question of what else happened and leaves the hole where it is.
    stream.attach(view([], 5, TURN));
    expect(stream.snapshot().gap).toBe(false);
    expect(stream.snapshot().live?.blocks[1]).toEqual({ type: 'missed' });

    // The stored message is the whole of it.
    stream.attach(view([stored(TURN, 'assistant', 'The port is not down.')], 6));
    expect(stream.snapshot().live).toBeNull();
    expect(stream.snapshot().messages.at(-1)?.blocks).toEqual([{ type: 'text', text: 'The port is not down.' }]);
  });

  it('a read that was answered before the gap does not settle it', () => {
    const stream = new ChatStream();
    stream.attach(view([], 0));
    stream.receive(event(1, { type: 'text', delta: 'one' }));
    stream.receive(event(9, { type: 'text', delta: 'nine' }));
    stream.attach(view([], 4, TURN));
    expect(stream.snapshot().gap).toBe(true);
    stream.attach(view([], 9, TURN));
    expect(stream.snapshot().gap).toBe(false);
  });

  it('keeps streaming a turn that was already under way, and marks it partial', () => {
    const stream = new ChatStream();
    // A window that reloads mid-answer: the user message is stored, the
    // answer so far is not, and the backend is at seq 3.
    stream.attach(view([stored(TURN, 'user', 'why is Gi0/3 down?')], 3, TURN));
    stream.receive(event(4, { type: 'text', delta: ' and the neighbour agrees.' }));

    const live = stream.snapshot().live;
    expect(live?.partial).toBe(true);
    expect(live?.running).toBe(true);
    expect(liveText(stream)).toBe(' and the neighbour agrees.');

    // When it ends, the stored message replaces the fragment entirely.
    stream.receive(event(5, { type: 'done', stop: 'end' }));
    stream.attach(view(
      [
        stored(TURN, 'user', 'why is Gi0/3 down?'),
        stored(TURN, 'assistant', 'The port is err-disabled and the neighbour agrees.'),
      ],
      5,
    ));
    expect(stream.snapshot().live).toBeNull();
    expect(stream.snapshot().messages[1]?.blocks[0]).toEqual({
      type: 'text',
      text: 'The port is err-disabled and the neighbour agrees.',
    });
  });

  it('a turn that began while this window was listening is not partial', () => {
    const stream = new ChatStream();
    stream.attach(view([], 0));
    stream.sent(TURN, 'hello');
    stream.receive(event(1, { type: 'text', delta: 'hi' }));
    expect(stream.snapshot().live?.partial).toBe(false);

    // Not even when a read lands mid-turn and reports it as running: this
    // window has had every event of it.
    stream.attach(view([stored(TURN, 'user', 'hello')], 1, TURN));
    stream.receive(event(2, { type: 'text', delta: ' there' }));
    expect(stream.snapshot().live?.partial).toBe(false);
    expect(liveText(stream)).toBe('hi there');
  });

  it('a turn that starts while this window is listening is whole, whoever started it', () => {
    const stream = new ChatStream();
    stream.attach(view([], 0));
    // Someone else's window sends; the backend stores the user message and
    // this window reads it back before the first event arrives.
    stream.attach(view([stored('turn9', 'user', 'from another window')], 0, 'turn9'));
    stream.receive(event(1, { type: 'text', delta: 'answering' }, 'turn9'));
    expect(stream.snapshot().live?.partial).toBe(false);
  });

  it('a turn that begins right after a read that found none running is whole', () => {
    // The engine says `done`, and only then stores that number with the chat.
    // A read in between has the number and a chat that is behind it.
    const stream = new ChatStream();
    stream.attach(view([stored('turn0', 'assistant', 'Yes.')], 6, undefined, { storedAt: 0 }));
    stream.receive(event(7, { type: 'text', delta: 'And the other one ' }));
    expect(stream.snapshot().live?.blocks).toEqual([{ type: 'text', text: 'And the other one ' }]);
    expect(stream.snapshot().live?.partial).toBe(false);
    expect(stream.snapshot().gap).toBe(false);

    // Nor did it find one running when the messages, read after the chat,
    // have the answer of the turn that the chat still named.
    const between = new ChatStream();
    between.attach(view([stored('turn0', 'assistant', 'Yes.')], 6, 'turn0', { storedAt: 0 }));
    between.receive(event(7, { type: 'text', delta: 'And the other one ' }));
    expect(between.snapshot().live?.blocks).toEqual([{ type: 'text', text: 'And the other one ' }]);
  });

  it('shows the message it sent until the backend reads it back', () => {
    const stream = new ChatStream();
    stream.attach(view([], 0));
    stream.sent(TURN, 'list the switches');
    expect(stream.snapshot().pendingUser?.text).toBe('list the switches');
    expect(isAnswering(stream.snapshot())).toBe(true);

    stream.attach(view([stored(TURN, 'user', 'list the switches')], 1));
    expect(stream.snapshot().pendingUser).toBeNull();
    expect(stream.snapshot().messages).toHaveLength(1);
  });

  it('builds a tool step from its two events and keeps the link', () => {
    const stream = new ChatStream();
    stream.attach(view([], 0));
    stream.receive(
      event(1, {
        type: 'tool_start',
        call_id: 'c1',
        name: 'run_commands',
        title: 'Run commands',
        input_summary: 'devices: SW1 · commands: show version',
      }),
    );
    expect(stream.snapshot().live?.blocks[0]).toMatchObject({ type: 'tool', status: 'running' });

    stream.receive(
      event(2, {
        type: 'tool_end',
        call_id: 'c1',
        status: 'ok',
        result_summary: '1 device, 2 lines',
        link: { type: 'device', id: 'dev1' },
      }),
    );
    expect(stream.snapshot().live?.blocks[0]).toEqual({
      type: 'tool',
      call_id: 'c1',
      name: 'run_commands',
      title: 'Run commands',
      status: 'ok',
      input_summary: 'devices: SW1 · commands: show version',
      result_summary: '1 device, 2 lines',
      link: { type: 'device', id: 'dev1' },
    });
  });

  it('carries an approval request until the call it belongs to ends', () => {
    const stream = new ChatStream();
    stream.attach(view([], 0));
    stream.receive(
      event(1, {
        type: 'tool_start',
        call_id: 'c1',
        name: 'run_commands',
        title: 'Run commands',
        input_summary: 'devices: SW1',
      }),
    );
    stream.receive(
      event(2, {
        type: 'approval_needed',
        call_id: 'c1',
        name: 'run_commands',
        title: 'Run commands',
        detail: 'devices: SW1 · commands: show running-config',
      }),
    );
    expect(stream.snapshot().live?.approvals).toEqual([
      {
        call_id: 'c1',
        name: 'run_commands',
        title: 'Run commands',
        detail: 'devices: SW1 · commands: show running-config',
      },
    ]);

    stream.receive(
      event(3, { type: 'tool_end', call_id: 'c1', status: 'denied', result_summary: 'denied by the user' }),
    );
    expect(stream.snapshot().live?.approvals).toEqual([]);
    expect(stream.snapshot().live?.blocks[0]).toMatchObject({ status: 'denied' });
  });

  it('asks a question that a read overtook on its way, once, and keeps the step it is about', () => {
    // `ai.send` stores the message, which says the chat changed, and the
    // window reads the chat again. That read can be answered after the turn
    // has started a call and asked about it, and before either event has
    // come down the socket: its `seq` then covers them, and it holds the
    // question but not the step, since a running turn is not stored until it
    // ends.
    const { question, event: asked } = ask('c1');
    const stream = new ChatStream();
    stream.attach(view([], 0));
    stream.sent(TURN, 'read the version off core-rtr1');
    stream.attach(
      view([stored(TURN, 'user', 'read the version off core-rtr1')], 2, TURN, { approvals: [question] }),
    );
    expect(stream.snapshot().live?.approvals).toEqual([question]);
    stream.receive(
      event(1, {
        type: 'tool_start',
        call_id: 'c1',
        name: 'run_commands',
        title: 'Run commands',
        input_summary: 'devices: core-rtr1',
      }),
    );
    stream.receive(event(2, asked));

    expect(stream.snapshot().live?.approvals).toEqual([question]);
    expect(stream.snapshot().live?.blocks).toHaveLength(1);
    expect(stream.snapshot().live?.blocks[0]).toMatchObject({ type: 'tool', status: 'running' });
    expect(stream.snapshot().live?.partial).toBe(false);
    expect(stream.snapshot().gap).toBe(false);

    // Answered in another window: the question goes with the read that no
    // longer has it, and the end of the call comes after.
    stream.attach(view([stored(TURN, 'user', 'read the version off core-rtr1')], 3, TURN));
    expect(stream.snapshot().live?.approvals).toEqual([]);
    stream.receive(
      event(3, { type: 'tool_end', call_id: 'c1', status: 'denied', result_summary: 'denied by the user' }),
    );
    expect(stream.snapshot().live?.blocks[0]).toMatchObject({ status: 'denied' });

    // What this window has applied is still applied once only.
    stream.receive(event(3, { type: 'tool_end', call_id: 'c1', status: 'denied', result_summary: 'again' }));
    expect(stream.snapshot().live?.blocks).toHaveLength(1);
    expect(stream.snapshot().live?.blocks[0]).toMatchObject({ result_summary: 'denied by the user' });
  });

  it('asks a question that was put before this window was opened', () => {
    // A page reloaded, or a dock opened again, while the turn waits: no event
    // about it will ever come, and the turn waits for minutes.
    const { question } = ask('c1');
    const stream = new ChatStream();
    stream.attach(view([stored(TURN, 'user', 'read it')], 7, TURN, { approvals: [question] }));
    const live = stream.snapshot().live;
    expect(live?.approvals).toEqual([question]);
    expect(live?.running).toBe(true);
    // What came before it is not here, and that is said.
    expect(live?.partial).toBe(true);
    expect(live?.blocks).toEqual([]);

    // The turn goes on with the next question, which is an event again.
    const next = ask('c2', 'show clock');
    stream.receive(event(8, { type: 'tool_end', call_id: 'c1', status: 'ok', result_summary: '3 lines' }));
    expect(stream.snapshot().live?.approvals).toEqual([]);
    stream.receive(event(10, next.event));
    expect(stream.snapshot().live?.approvals).toEqual([next.question]);
  });

  it('keeps the question of the running turn while the end of the one before is still arriving', () => {
    // A read can overtake the last events of a turn and be about the next one
    // already. What then comes down the socket is about an answer that is in
    // the history, or, for a turn that was stopped before it began, about
    // one that never will be.
    const ends: { before: UiMessage[]; last: AiEvent }[] = [
      { before: [stored(TURN, 'user', 'up?'), stored(TURN, 'assistant', 'Yes.')], last: { type: 'done', stop: 'end' } },
      { before: [stored(TURN, 'user', 'up?')], last: { type: 'done', stop: 'cancelled' } },
    ];
    for (const { before, last } of ends) {
      const { question, event: asked } = ask('c2');
      const stream = new ChatStream();
      stream.attach(view([], 0));
      stream.attach(view([...before, stored('turn2', 'user', 'and SW2?')], 3, 'turn2', { approvals: [question] }));
      expect(stream.snapshot().live?.approvals, last.type).toEqual([question]);
      stream.receive(event(1, last));
      expect(stream.snapshot().live?.approvals, last.type).toEqual([question]);

      // It also tells where the next turn begins: that one is whole here.
      const start = { type: 'tool_start', call_id: 'c2', name: 'run_commands', title: 'Run commands', input_summary: '' } as const;
      stream.receive(event(2, start, 'turn2'));
      stream.receive(event(3, asked, 'turn2'));
      expect(stream.snapshot().live).toMatchObject({ turn_id: 'turn2', partial: false, approvals: [question] });
      expect(stream.snapshot().live?.blocks).toHaveLength(1);
    }
  });

  it('stops asking what has been answered, though the end of the call never arrived', () => {
    // The laptop slept: the question timed out, the turn went on, and none of
    // that reached this window. A card left standing would offer an answer
    // that the engine no longer takes.
    const first = ask('c1');
    const second = ask('c2', 'show clock');
    const stream = new ChatStream();
    stream.attach(view([], 0));
    stream.receive(event(1, first.event));
    stream.detach();
    expect(stream.snapshot().live?.approvals).toEqual([first.question]);
    stream.attach(view([stored(TURN, 'user', 'read it')], 6, TURN, { approvals: [second.question] }));
    expect(stream.snapshot().live?.approvals).toEqual([second.question]);
  });

  it('asks nothing for a turn that has ended, though the end of its call never arrived', () => {
    const stream = new ChatStream();
    stream.attach(view([stored(TURN, 'user', 'read it')], 0, TURN));
    stream.receive(event(1, { type: 'text', delta: 'Let me look.' }));
    stream.receive(event(2, ask('c1').event));
    expect(stream.snapshot().live?.approvals).toHaveLength(1);

    // Stopped by somebody. Until the read that this asks for is answered, a
    // click on the question would come back as a failure.
    stream.receive(event(4, { type: 'done', stop: 'cancelled' }));
    expect(stream.snapshot()).toMatchObject({ gap: true, live: { running: false, approvals: [] } });
  });

  it('shows a turn that a read numbered but did not hold, and ends it, until the read that holds it', () => {
    // `ai.chats.get` reads the messages and then the number: a turn that ends
    // in between is answered with a `seq` that covers all of it and no
    // message for it. Its events, still on their way, are all there is of it.
    const stream = new ChatStream();
    stream.attach(view([], 0));
    stream.sent(TURN, 'is Gi0/3 up?');
    stream.attach(view([stored(TURN, 'user', 'is Gi0/3 up?')], 2, TURN));
    stream.receive(event(1, { type: 'text', delta: 'It is up.' }));
    stream.receive(event(2, { type: 'done', stop: 'end' }));
    expect(liveText(stream)).toBe('It is up.');
    expect(isAnswering(stream.snapshot(), TURN)).toBe(false);

    // The read the end asks for holds the message: the live copy goes, and
    // the answer is shown once.
    stream.attach(view([stored(TURN, 'user', 'is Gi0/3 up?'), stored(TURN, 'assistant', 'It is up.')], 2));
    expect(stream.snapshot().live).toBeNull();
    expect(stream.snapshot().messages).toHaveLength(2);
  });

  it('asks a question that came right after a hole at once, whether or not a read is ever answered', () => {
    // The server drops events for a window that falls behind (`events.lagged`)
    // and carries on with what it still has. The turn is waiting for this
    // person while the read that the hole asks for is on its way.
    const { question, event: asked } = ask('c1');
    const stream = new ChatStream();
    stream.attach(view([], 0));
    stream.sent(TURN, 'read the version off core-rtr1');
    stream.attach(view([stored(TURN, 'user', 'read the version off core-rtr1')], 0, TURN));
    stream.receive(event(1, { type: 'usage', input_tokens: 900, output_tokens: 20 }));
    // Event 2, the call starting, never arrives.
    stream.receive(event(3, asked));
    expect(stream.snapshot().gap).toBe(true);
    expect(stream.snapshot().live?.approvals).toEqual([question]);

    // The same when the hole is a dropped socket, and the first events on the
    // new one arrive before the window has noticed it was ever gone.
    stream.detach();
    expect(stream.snapshot().live?.approvals).toEqual([question]);
    stream.attach(
      view([stored(TURN, 'user', 'read the version off core-rtr1')], 3, TURN, { approvals: [question] }),
    );
    expect(stream.snapshot().live?.approvals).toEqual([question]);
  });

  it('hears a turn whose numbers begin again, because the engine was started again', () => {
    // The engine stores its number when a turn ends. Stopped in the
    // middle of one it counts on from the number before that turn, and the
    // next turn is told in numbers this window has seen before.
    const stream = new ChatStream();
    stream.attach(view([], 0));
    for (let seq = 1; seq <= 15; seq += 1) stream.receive(event(seq, { type: 'text', delta: `${seq} ` }));

    const interrupted = [
      stored(TURN, 'user', 'first question'),
      stored(TURN, 'assistant', 'Nocturne was closed while this answer was being written.'),
    ];
    const { event: asked } = ask('c2', 'show clock');
    const start = { type: 'tool_start', call_id: 'c2', name: 'run_commands', title: 'Run commands', input_summary: '' } as const;
    stream.detach();
    stream.attach(view(interrupted, 0));
    expect(stream.snapshot().live).toBeNull();
    stream.receive(event(1, start, 'turn2'));
    stream.receive(event(2, asked, 'turn2'));
    expect(stream.snapshot().live?.approvals.map((approval) => approval.call_id)).toEqual(['c2']);
    expect(stream.snapshot().live?.blocks).toHaveLength(1);
    expect(stream.snapshot().live?.partial).toBe(false);
    expect(stream.snapshot().gap).toBe(false);

    // And when the window hears of it before it has noticed anything.
    const unaware = new ChatStream();
    unaware.attach(view([], 0));
    for (let seq = 1; seq <= 15; seq += 1) unaware.receive(event(seq, { type: 'text', delta: `${seq} ` }));
    unaware.receive(event(1, start, 'turn2'));
    unaware.receive(event(2, asked, 'turn2'));
    expect(unaware.snapshot().live?.turn_id).toBe('turn2');
    expect(unaware.snapshot().live?.approvals.map((approval) => approval.call_id)).toEqual(['c2']);
  });

  it('a turn of which nothing had been published when this window attached is whole', () => {
    // A page reloaded while the model is still thinking about its first word.
    const stream = new ChatStream();
    stream.attach(view([stored(TURN, 'user', 'why is Gi0/3 down?')], 40, TURN, { storedAt: 40 }));
    stream.receive(event(41, { type: 'text', delta: 'It is err-disabled.' }));
    expect(stream.snapshot().live?.partial).toBe(false);
    expect(stream.snapshot().live?.blocks).toEqual([{ type: 'text', text: 'It is err-disabled.' }]);
  });

  it('never tells the window that sent the message that it came late', () => {
    // The first message of a chat that has just been opened: the read that
    // opened it is answered after the message was stored and the turn begun.
    // With the notice above it, the third card of a turn ended a line below
    // the fold.
    for (const order of ['send first', 'read first'] as const) {
      const stream = new ChatStream();
      const answered = () => stream.attach(view([stored(TURN, 'user', 'read it')], 2, TURN));
      if (order === 'read first') answered();
      stream.sent(TURN, 'read it');
      stream.receive(event(1, { type: 'usage', input_tokens: 1, output_tokens: 1 }));
      if (order === 'send first') answered();
      stream.receive(event(2, { type: 'text', delta: 'Reading.' }));
      expect(stream.snapshot().live?.partial, order).toBe(false);
      expect(stream.snapshot().live?.blocks, order).toEqual([{ type: 'text', text: 'Reading.' }]);
      // Nor is the message shown twice, once as sent and once as read.
      expect(stream.snapshot().pendingUser, order).toBeNull();
      expect(stream.snapshot().messages, order).toHaveLength(1);
    }
  });

  it('says so when the beginning of a turn was lost, rather than begin in the middle', () => {
    const stream = new ChatStream();
    stream.attach(view([], 0));
    stream.sent(TURN, 'is it up?');
    // A read overtakes the first events of the turn, and then they are lost:
    // no number is out of order as far as the read is concerned.
    stream.attach(view([stored(TURN, 'user', 'is it up?')], 3, TURN));
    stream.receive(event(3, { type: 'text', delta: 'down.' }));
    expect(stream.snapshot().live?.blocks).toEqual([{ type: 'missed' }, { type: 'text', text: 'down.' }]);
    // It did not attach late: it was told less than there was.
    expect(stream.snapshot().live?.partial).toBe(false);
  });

  it('says so as soon as the first event shows it, not when the next read has been answered', () => {
    const stream = new ChatStream();
    stream.attach(view([], 5));
    stream.receive(event(8, { type: 'text', delta: 'down.' }));
    expect(stream.snapshot().live?.blocks).toEqual([{ type: 'missed' }, { type: 'text', text: 'down.' }]);

    // The next turn begins after the end of this one, though nothing was read
    // in between.
    stream.receive(event(9, { type: 'done', stop: 'end' }));
    stream.receive(event(10, { type: 'text', delta: 'Yes.' }, 'turn2'));
    expect(stream.snapshot().live?.blocks).toEqual([{ type: 'text', text: 'Yes.' }]);
    stream.receive(event(11, { type: 'done', stop: 'end' }, 'turn2'));
    stream.receive(event(14, { type: 'text', delta: 'at all.' }, 'turn3'));
    expect(stream.snapshot().live?.blocks).toEqual([{ type: 'missed' }, { type: 'text', text: 'at all.' }]);
  });

  it('takes from a read where the turn it is about began, and not where the next one did', () => {
    // Back after a while, the window hears a turn from its first event on,
    // and the answer to its read is still about the turn before that one.
    const stream = new ChatStream();
    stream.attach(view([], 0));
    stream.detach();
    stream.receive(event(8, { type: 'text', delta: 'Yes.' }, 'turn2'));
    stream.attach(view([stored(TURN, 'user', 'up?')], 5, TURN, { storedAt: 0 }));
    expect(stream.snapshot().live?.turn_id).toBe('turn2');
    expect(stream.snapshot().live?.blocks).toEqual([{ type: 'text', text: 'Yes.' }]);
    expect(stream.snapshot().live?.partial).toBe(false);
  });

  it('believes no number from before it stopped listening, for the engine may have been started again', () => {
    const stream = new ChatStream();
    stream.attach(view([], 20));
    stream.receive(event(21, { type: 'text', delta: 'one' }));
    stream.receive(event(30, { type: 'text', delta: 'ten' }));
    expect(stream.snapshot().gap).toBe(true);

    // Stopped in the middle of that turn, it counts on from before it, and
    // another turn has begun by the time this window is back.
    stream.detach();
    expect(stream.snapshot().gap).toBe(false);
    const interrupted = [stored(TURN, 'user', 'up?'), stored(TURN, 'assistant', 'Nocturne was closed.')];
    stream.attach(view([...interrupted, stored('turn2', 'user', 'and now?')], 22, 'turn2', { storedAt: 20 }));
    expect(stream.snapshot().gap).toBe(false);

    // Its beginning is not here, and this window did come late to it.
    stream.receive(event(23, { type: 'text', delta: 'down.' }, 'turn2'));
    expect(stream.snapshot().live?.blocks).toEqual([{ type: 'text', text: 'down.' }]);
    expect(stream.snapshot().live?.partial).toBe(true);
  });

  it('ends a step whose start was lost without inventing one, and an answered question goes with it', () => {
    const stream = new ChatStream();
    stream.attach(view([], 0));
    stream.receive(event(1, { type: 'text', delta: 'Looking.' }));
    stream.receive(event(3, { type: 'approval_needed', call_id: 'c1', name: 'n', title: 't', detail: 'd' }));
    stream.receive(event(4, { type: 'tool_end', call_id: 'c1', status: 'ok', result_summary: '3 lines' }));
    expect(stream.snapshot().live?.approvals).toEqual([]);
    expect(stream.snapshot().live?.blocks).toEqual([{ type: 'text', text: 'Looking.' }, { type: 'missed' }]);
  });

  it('draws nothing for the end of a turn whose message was already read', () => {
    // The engine stores the message and then says `done`. A read in between
    // holds the message at the number before, and the end comes after it: an
    // empty turn stood under the finished one until the next read.
    const stream = new ChatStream();
    stream.attach(view([], 0));
    stream.receive(event(1, { type: 'text', delta: 'Yes.' }));
    stream.attach(view([stored(TURN, 'user', 'up?'), stored(TURN, 'assistant', 'Yes.')], 1));
    stream.receive(event(2, { type: 'done', stop: 'end' }));
    expect(stream.snapshot().live).toBeNull();
    expect(stream.snapshot().gap).toBe(false);
  });

  it('keeps what a turn says and little more, and one turn however many go unread', () => {
    // Everything this stream holds on to. It is never read, so nothing is
    // ever thrown away because of a read.
    const kept = (stream: ChatStream) => JSON.stringify(stream).length;
    const stream = new ChatStream();
    for (let seq = 1; seq <= 10_000; seq += 1) stream.receive(event(seq, { type: 'text', delta: 'x' }));
    expect(kept(stream)).toBeGreaterThan(10_000);
    expect(kept(stream)).toBeLessThan(22_000);

    const many = new ChatStream();
    const sizes = Array.from({ length: 50 }, (_unused, turn) => {
      for (let n = 1; n <= 20; n += 1) many.receive(event(turn * 20 + n, { type: 'notice', text: 'x' }, `turn${turn}`));
      return kept(many);
    });
    expect(sizes.at(-1)).toBeLessThan((sizes[0] ?? 0) * 1.2);
  });

  it('adds up the usage of every model call in the turn', () => {
    const stream = new ChatStream();
    stream.attach(view([], 0));
    stream.receive(event(1, { type: 'usage', input_tokens: 1200, output_tokens: 30 }));
    stream.receive(event(2, { type: 'usage', input_tokens: 1500, output_tokens: 20 }));
    expect(stream.snapshot().live?.usage).toEqual({ input_tokens: 2700, output_tokens: 50 });
  });

  it('keeps a model endpoint failure with its code, and stops answering', () => {
    const stream = new ChatStream();
    stream.attach(view([], 0));
    stream.sent(TURN, 'hello?');
    stream.receive(event(1, { type: 'error', code: 'unavailable', message: 'the GPU fell over' }));
    stream.receive(event(2, { type: 'done', stop: 'end' }));

    expect(stream.snapshot().live?.blocks[0]).toEqual({
      type: 'error',
      code: 'unavailable',
      message: 'the GPU fell over',
    });
    expect(isAnswering(stream.snapshot())).toBe(false);
  });

  it('starts a new live turn when the next one begins', () => {
    const stream = new ChatStream();
    stream.attach(view([], 0));
    stream.receive(event(1, { type: 'text', delta: 'first answer' }));
    stream.receive(event(2, { type: 'done', stop: 'end' }));
    stream.receive(event(3, { type: 'text', delta: 'second answer' }, 'turn2'));

    expect(stream.snapshot().live?.turn_id).toBe('turn2');
    expect(liveText(stream)).toBe('second answer');
  });

  it('says a turn is still running after a reload, from the chat the backend returned', () => {
    const stream = new ChatStream();
    stream.attach(view([stored(TURN, 'user', 'hi')], 3));
    expect(isAnswering(stream.snapshot(), TURN)).toBe(true);
    expect(isAnswering(stream.snapshot(), null)).toBe(false);
  });
});
