/**
 * Following a chat, over every order things can happen in.
 *
 * What the window shows is put together from two streams that nothing
 * synchronises: the events, down a socket that can drop them, and the answers
 * to `ai.chats.get`, over HTTP. The engine below stores and publishes in the
 * order `crates/nocturne-assistant` does (`turn.rs`, `chats.rs`), and
 * everything between it and the window — which of the two arrives first, what
 * is lost, when the engine is started again — is drawn at random, from fixed
 * seeds.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useConnection } from '@/api/connection';
import { RpcError } from '@/api/errors';
import type { AppEvent } from '@/api/events';
import type {
  AiChatView,
  AiEvent,
  AiEventEnvelope,
  AiStop,
  TokenUsage,
  UiBlock,
  UiMessage,
} from '@/api/types/ai';
import { seeded } from '@/dev/showcase/sample';
import { ChatStream, isAnswering, type LiveBlock, type LiveTurn, type PendingApproval } from './stream';

const client = vi.hoisted(() => ({
  rpc: (_method: string, _params: unknown): Promise<unknown> => Promise.reject(new Error('no engine')),
  handlers: new Map<string, Set<(event: AppEvent<never>) => void>>(),
}));

vi.mock('@/api/client', async () => ({
  rpc: (method: string, params: unknown) => client.rpc(method, params),
  subscribe: (topic: string, handler: (event: AppEvent<never>) => void) => {
    const set = client.handlers.get(topic) ?? new Set();
    client.handlers.set(topic, set.add(handler));
    return () => set.delete(handler);
  },
  useConnection: (await import('@/api/connection')).useConnection,
}));

const { followChat, QUIET_MS } = await import('./chat');
type ChatState = Parameters<Parameters<typeof followChat>[1]>[0];

const CHAT = 'chat1';

/** Lets everything that hangs on a settled promise run. */
async function settle(): Promise<void> {
  for (let turn = 0; turn < 8; turn += 1) await Promise.resolve();
}

function deliver(topic: string, payload: unknown): void {
  for (const handler of [...(client.handlers.get(topic) ?? [])]) handler({ topic, payload: payload as never, at: 0 });
}

// ------------------------------------------------------------- the engine

/** How a turn goes: what it says, and how it ends. */
interface Script {
  turn: string;
  /** Sent from the window under test, which then hears back from `ai.send`. */
  ours: boolean;
  events: AiEvent[];
  end:
    | 'done'
    /** The engine could not run it: `done` is said before the message is stored. */
    | 'failed'
    /** Stopped while it queued behind other chats: nothing of it is ever stored. */
    | 'never began'
    | 'still running';
}

/** The blocks the engine stores for a turn, from the events it published. */
function blocksOf(events: readonly AiEvent[]): UiBlock[] {
  const blocks: UiBlock[] = [];
  for (const event of events) {
    const last = blocks.at(-1);
    if (event.type === 'text') {
      if (last?.type === 'text') last.text += event.delta;
      else blocks.push({ type: 'text', text: event.delta });
    } else if (event.type === 'thinking') {
      if (last?.type === 'thinking') last.summary += event.delta;
      else blocks.push({ type: 'thinking', summary: event.delta });
    } else if (event.type === 'tool_start') {
      const { call_id, name, title, input_summary } = event;
      blocks.push({ type: 'tool', call_id, name, title, status: 'running', input_summary, result_summary: '' });
    } else if (event.type === 'tool_end') {
      const step = blocks.findLast((block) => block.type === 'tool' && block.call_id === event.call_id);
      if (step?.type === 'tool') Object.assign(step, { status: event.status, result_summary: event.result_summary });
    } else if (event.type === 'notice') {
      blocks.push({ type: 'notice', text: event.text });
    }
  }
  return blocks;
}

class Engine {
  readonly messages: UiMessage[] = [];
  pending: string | null = null;
  /** The chat's own number: written when a turn ends, and only then. */
  storedAt = 0;
  /** The number of the last event: in memory, so a restart forgets it. */
  private counter: number | null = null;
  /** Everything each turn said, with its numbers. */
  readonly said = new Map<string, AiEventEnvelope[]>();
  /** The questions waiting for `ai.approve`. */
  waiting: PendingApproval[] = [];
  private steps: { turn: string; run: () => void }[] = [];
  /** The turn the last step was of. */
  private at: string | null = null;

  constructor(
    scripts: Script[],
    private readonly publish: (topic: string, payload: unknown) => void,
    private readonly answerSend: (turn: string) => void,
  ) {
    for (const script of scripts) this.plan(script);
  }

  get seq(): number {
    return this.counter ?? this.storedAt;
  }

  get idle(): boolean {
    return this.steps.length === 0;
  }

  step(): void {
    const step = this.steps.shift();
    if (!step) return;
    this.at = step.turn;
    step.run();
  }

  private changed(): void {
    this.publish('ai.chats.changed', { id: CHAT });
  }

  private say(turn: string, event: AiEvent): void {
    this.counter = this.seq + 1;
    const envelope = { chat_id: CHAT, turn_id: turn, seq: this.counter, event };
    this.said.set(turn, [...(this.said.get(turn) ?? []), envelope]);
    this.publish('ai.event', envelope);
  }

  private store(turn: string, role: 'user' | 'assistant', blocks: UiBlock[]): void {
    this.messages.push({ id: `${this.messages.length}`, chat_id: CHAT, turn_id: turn, role, at: 0, blocks });
  }

  private plan({ turn, ours, events, end }: Script): void {
    const next = (run: () => void) => this.steps.push({ turn, run });
    const done = (stop: AiStop) => next(() => this.say(turn, { type: 'done', stop }));
    // A message is stored first, and then the chat it belongs to.
    next(() => this.store(turn, 'user', [{ type: 'text', text: `${turn}?` }]));
    next(() => {
      this.pending = turn;
      this.changed();
      if (ours) this.answerSend(turn);
    });
    if (end === 'never began') {
      done('cancelled');
      next(() => {
        this.pending = null;
        this.storedAt = this.seq;
        this.changed();
      });
      return;
    }
    for (const event of events) {
      // On the list before it is published, and off it, answered, before the
      // end of its call is told.
      if (event.type === 'approval_needed') {
        const { type: _type, ...question } = event;
        next(() => this.waiting.push(question));
      } else if (event.type === 'tool_end') {
        next(() => (this.waiting = this.waiting.filter((question) => question.call_id !== event.call_id)));
      }
      next(() => this.say(turn, event));
    }
    if (end === 'done') {
      // What the model is to remember, then the message, then the chat, which
      // no longer runs a turn, then `done`, and last the number.
      next(() => this.changed());
      next(() => this.store(turn, 'assistant', blocksOf(events)));
      next(() => {
        this.pending = null;
        this.changed();
      });
      done('end');
      next(() => {
        this.storedAt = this.seq;
        this.changed();
      });
    } else if (end === 'failed') {
      next(() => this.say(turn, { type: 'error', code: 'unavailable', message: `${turn} failed` }));
      done('end');
      next(() => this.store(turn, 'assistant', [{ type: 'notice', text: `${turn} failed` }]));
      next(() => {
        this.pending = null;
        this.storedAt = this.seq;
        this.changed();
      });
    }
  }

  /** Killed, and started again on what it had stored (`repair_interrupted`). */
  restart(): void {
    this.counter = null;
    this.waiting = [];
    // Whatever it was in the middle of, it does not go on with.
    this.steps = this.steps.filter((step) => step.turn !== this.at);
    const turn = this.pending;
    if (turn === null) return;
    const last = this.messages.at(-1);
    if (last?.role !== 'assistant' || last.turn_id !== turn) {
      this.store(turn, 'assistant', [{ type: 'notice', text: 'Nocturne was closed while this answer was being written.' }]);
    }
    this.pending = null;
    this.changed();
  }
}

// -------------------------------------------------------------- the world

/** What `ai.chats.get` reads one after the other, while the turn goes on. */
const STAGES = 4;

interface Read {
  stage: number;
  answer: Partial<AiChatView>;
  resolve: (view: AiChatView) => void;
  reject: (error: RpcError) => void;
}

interface Weather {
  /** Events can be left out by the server and lost with a socket. */
  losses: boolean;
  /** The engine can be killed and started again. */
  restarts: boolean;
}

/** A turn's worth of events, every word in them said once and only once. */
function script(turn: string, random: () => number, last: boolean): Script {
  const pick = (of: number) => Math.floor(random() * of);
  const events: AiEvent[] = [];
  let words = 0;
  const word = () => `${turn}.${(words += 1)} `;
  for (let part = 0; part < 1 + pick(5); part += 1) {
    const kind = pick(8);
    if (kind === 0) for (let n = 0; n <= pick(4); n += 1) events.push({ type: 'thinking', delta: word() });
    else if (kind === 1) events.push({ type: 'usage', input_tokens: 100, output_tokens: 1 + pick(9) });
    else if (kind === 2) events.push({ type: 'notice', text: word() });
    else if (kind === 3) for (let n = 0; n <= pick(5); n += 1) events.push({ type: 'text', delta: word() });
    else if (kind === 6) {
      // Refused for its arguments before it began: an end that no start came before.
      events.push({ type: 'tool_end', call_id: `${turn}-r${part}`, status: 'error', result_summary: word() });
    } else if (kind === 7) {
      // Two that only read what is here run side by side, and the second can be the first to end.
      const calls = ['a', 'b'].map((one) => ({ call_id: `${turn}-c${part}${one}`, name: 'list_devices', title: 'List devices' }));
      for (const call of calls) events.push({ type: 'tool_start', ...call, input_summary: word() });
      if (pick(2) === 0) calls.reverse();
      for (const { call_id } of calls) events.push({ type: 'tool_end', call_id, status: 'ok', result_summary: word() });
    } else {
      const call = { call_id: `${turn}-c${part}`, name: 'run_commands', title: 'Run commands' };
      events.push({ type: 'tool_start', ...call, input_summary: word() });
      if (kind === 5) events.push({ type: 'approval_needed', ...call, detail: word() });
      events.push({ type: 'tool_end', call_id: call.call_id, status: 'ok', result_summary: word() });
    }
  }
  const ends = ['done', 'done', 'done', 'failed', 'never began'] as const;
  let end: Script['end'] = ends[pick(ends.length)] ?? 'done';
  if (last && random() < 0.6) {
    end = 'still running';
    // More often than not it is waiting for somebody.
    if (random() < 0.7) {
      const call = { call_id: `${turn}-last`, name: 'run_commands', title: 'Run commands' };
      events.push({ type: 'tool_start', ...call, input_summary: word() });
      events.push({ type: 'approval_needed', ...call, detail: word() });
    }
  }
  return { turn, ours: random() < 0.5, events, end };
}

class World {
  readonly engine: Engine;
  readonly scripts: Script[];
  readonly log: string[] = [];
  /** Published and still on its way to this window. */
  private frames: { topic: string; payload: unknown }[] = [];
  private reads: Read[] = [];
  private sends: string[] = [];
  private online = true;
  /** The socket has died, and neither end of it has noticed. */
  private deaf = false;
  /** Questions that were found though nothing came down the socket. */
  found = 0;
  /** The events that reached this window, oldest first. */
  readonly arrived: AiEventEnvelope[] = [];
  state: ChatState | null = null;
  private checked: ChatState | null = null;
  /** The questions that were on the screen when it was last looked at. */
  private asking: PendingApproval[] = [];
  readonly following: ReturnType<typeof followChat>;
  private readonly random: () => number;

  constructor(
    seed: number,
    private readonly weather: Weather,
  ) {
    const random = seeded(seed);
    this.random = random;
    const turns = 1 + Math.floor(random() * 3);
    this.scripts = Array.from({ length: turns }, (_unused, index) => script(`t${index + 1}`, random, index === turns - 1));
    this.engine = new Engine(
      this.scripts,
      (topic, payload) => {
        if (this.online && !this.deaf) this.frames.push({ topic, payload });
      },
      (turn) => this.sends.push(turn),
    );
    client.rpc = () =>
      new Promise<unknown>((resolve, reject) => {
        this.reads.push({ stage: 0, answer: {}, resolve, reject });
      });
    this.following = followChat(CHAT, (state) => {
      this.state = state;
    });
  }

  /** One thing that can happen now, by name. */
  private possible(): [name: string, happen: () => void][] {
    const { engine, frames, reads, weather } = this;
    const can: [string, () => void][] = [];
    const often = (times: number, name: string, happen: () => void) => {
      for (let n = 0; n < times; n += 1) can.push([name, happen]);
    };
    if (!engine.idle) often(6, 'engine', () => engine.step());
    if (this.online && frames.length > 0) often(5, 'frame', () => this.frame());
    for (const read of reads) {
      if (read.stage < STAGES) often(3, `read stage ${read.stage}`, () => this.compute(read));
      else often(3, 'answer', () => this.answer(read));
      if (weather.losses) often(1, 'read fails', () => this.fail(read));
    }
    if (this.sends.length > 0) often(3, 'send answered', () => this.sent());
    often(1, 'a second', () => vi.advanceTimersByTime(1_000));
    often(1, 'another chat', () => this.other());
    if (weather.losses) {
      if (this.online) {
        if (frames.length > 0) often(1, 'lagged', () => this.lag());
        often(1, 'socket drops', () => this.drop());
        if (!this.deaf) often(1, 'socket dies unnoticed', () => this.deafen());
      } else often(4, 'socket returns', () => this.restore());
    }
    if (weather.restarts && this.online && !engine.idle) {
      often(1, 'engine restarts', () => {
        this.drop();
        engine.restart();
        // What it was asked before, it does not answer.
        for (const read of [...reads]) this.fail(read);
      });
    }
    return can;
  }

  private frame(): void {
    const frame = this.frames.shift();
    if (!frame) return;
    // Whether or not it changes what is shown: that is what is in question.
    this.checked = null;
    if (frame.topic === 'ai.event') {
      const envelope = frame.payload as AiEventEnvelope;
      if (envelope.chat_id === CHAT) this.arrived.push(envelope);
    }
    deliver(frame.topic, frame.payload);
  }

  /** `ai.chats.get` reads the number, the chat, its messages and the questions, in this order. */
  private compute(read: Read): void {
    const { engine } = this;
    if (read.stage === 0) read.answer.seq = engine.seq;
    else if (read.stage === 1) {
      read.answer.chat = {
        id: CHAT,
        title: 'a chat',
        created_at: 0,
        updated_at: 0,
        provider_id: 'p',
        provider_kind: 'openai',
        model: 'm',
        messages: engine.messages.length,
        seq: engine.storedAt,
        generation: 1,
        pending_turn: engine.pending,
        prefix: '',
      };
      read.answer.seq = Math.max(read.answer.seq ?? 0, engine.storedAt);
    } else if (read.stage === 2) read.answer.messages = structuredClone(engine.messages);
    else {
      // Of the turn the chat was running when it was read, and of no other.
      const same = engine.pending !== null && engine.pending === read.answer.chat?.pending_turn;
      read.answer.approvals = same ? structuredClone(engine.waiting) : [];
    }
    read.stage += 1;
  }

  private answer(read: Read): void {
    this.reads = this.reads.filter((other) => other !== read);
    read.resolve(read.answer as AiChatView);
  }

  private fail(read: Read): void {
    this.reads = this.reads.filter((other) => other !== read);
    read.reject(new RpcError('unavailable', 'the engine did not answer'));
  }

  private sent(): void {
    const turn = this.sends.shift();
    if (turn !== undefined) this.following.sent(turn, `${turn}?`);
  }

  /** Another conversation, over the same socket, in numbers of its own. */
  private other(): void {
    const call = { call_id: 'OTHER', name: 'OTHER', title: 'OTHER' };
    const seq = 1 + Math.floor(this.random() * 40);
    deliver('ai.event', { chat_id: 'chat2', turn_id: 'OTHER', seq, event: { type: 'text', delta: 'OTHER' } });
    deliver('ai.event', { chat_id: 'chat2', turn_id: 't1', seq: seq + 1, event: { type: 'approval_needed', ...call, detail: 'OTHER' } });
    deliver('ai.chats.changed', { id: 'chat2' });
  }

  /** The bus drops the oldest it still had for this window, and says how many. */
  private lag(): void {
    const missed = 1 + Math.floor(this.random() * this.frames.length);
    this.frames.splice(0, missed, { topic: 'events.lagged', payload: { missed } });
  }

  private drop(): void {
    this.online = false;
    this.deaf = false;
    this.frames = [];
    useConnection.setState({ state: 'offline' });
  }

  private deafen(): void {
    this.deaf = true;
    this.frames = [];
  }

  private restore(): void {
    // The server subscribes the new socket before the window learns it is open.
    this.online = true;
    useConnection.setState({ state: 'online' });
  }

  private async happen([name, happen]: [string, () => void]): Promise<void> {
    this.log.push(name);
    happen();
    await settle();
    this.check();
  }

  /** What has to be true of the screen at every moment. */
  private check(): void {
    const { state, engine } = this;
    if (!state || state === this.checked) return;
    this.checked = state;
    const { messages, live } = state.snapshot;

    // Nothing is said twice: not by the history and the live turn together,
    // not by the live turn alone.
    const words = JSON.stringify([messages, live?.blocks ?? [], live?.approvals ?? []]).match(/t\d+\.\d+ /g) ?? [];
    expect(words.length, 'a word is on screen twice').toBe(new Set(words).size);
    expect(JSON.stringify(state), 'something of another chat is shown').not.toContain('OTHER');

    // Nor does a question leave the screen while it waits, not for a moment
    // and whatever put it there, an event or a read: a person is about to
    // click on it.
    const asking = live?.approvals ?? [];
    for (const question of this.asking) {
      const waits = engine.waiting.some((waiting) => waiting.call_id === question.call_id);
      if (waits) expect(asking, 'a question left the screen while it waited').toContainEqual(question);
    }
    this.asking = asking;

    // Nor does one stay whose end has arrived: a click on it would fail.
    for (const { call_id } of asking) {
      const over = this.arrived.some(({ turn_id, event }) =>
        event.type === 'done' ? turn_id === live?.turn_id : event.type === 'tool_end' && event.call_id === call_id,
      );
      expect(over, 'a question stayed on the screen after its end').toBe(false);
    }

    // And one that has arrived is there for as long as it waits, whatever else
    // is going on.
    for (const { event } of this.arrived) {
      if (event.type !== 'approval_needed' || !state.view) continue;
      const question = engine.waiting.find((waiting) => waiting.call_id === event.call_id);
      if (question) expect(asking, 'a question that arrived is not shown').toContainEqual(question);
    }

    // The turn that spoke last is on the screen as soon as the chat has been
    // read at all, and until the history has its answer.
    const arrived = new Set(this.arrived);
    const truth = (turn: string) => withHoles(engine.said.get(turn) ?? [], arrived);
    const speaking = this.arrived.at(-1)?.turn_id;
    if (state.view && speaking !== undefined && !messages.some((message) => message.role === 'assistant' && message.turn_id === speaking)) {
      if (truth(speaking).some((block) => block.type !== 'missed')) {
        expect(live?.turn_id, 'something that arrived is not shown').toBe(speaking);
      }
    }
    if (!live) return;

    // And what is there is that turn exactly as far as it has arrived, with a
    // mark wherever some of it is missing: no sentence is made out of two
    // pieces that do not belong together. Only that its beginning is missing
    // can take the next read to find out.
    const drawn = drawnOf(live);
    const expected = truth(live.turn_id);
    if (this.arrived.some(({ turn_id }) => turn_id === live.turn_id)) {
      const unknown = expected[0]?.type === 'missed' && drawn[0]?.type !== 'missed';
      expect(drawn).toEqual(unknown ? expected.slice(1) : expected);
    } else expect(live.blocks, 'more is shown than a read can bring').toEqual([]);
  }

  /** Lets chance decide until the engine has nothing more to say. */
  async run(): Promise<void> {
    for (let moments = 0; moments < 600 && !(this.engine.idle && this.frames.length === 0); moments += 1) {
      const can = this.possible();
      const next = can[Math.floor(this.random() * can.length)];
      if (next) await this.happen(next);
    }
  }

  /** The weather clears: everything on its way arrives, everything asked is answered. */
  async calm(): Promise<void> {
    if (!this.online) await this.happen(['socket returns', () => this.restore()]);
    await this.drain();
    if (this.deaf) {
      // Nothing comes down the socket, and nobody says so. What this window
      // knows to be running it has asked about all the same.
      const { pending, waiting } = this.engine;
      if (pending !== null && this.knows(pending)) {
        expect(this.state?.snapshot.live?.approvals ?? [], 'a question was not found behind a dead socket').toEqual(waiting);
        this.found += waiting.length;
      }
      await this.happen(['socket drops', () => this.drop()]);
      await this.happen(['socket returns', () => this.restore()]);
      await this.drain();
    }
    if (this.state?.error) {
      // The chat could not be read, and says so with a Retry button. It does
      // not come to that when a turn was heard: its question would be behind it.
      expect(this.heard(), 'a turn was heard, and the read that failed was not repeated').toBe(false);
      await this.happen(['a person presses Retry', () => this.following.reload()]);
      await this.drain();
    }
  }

  /** Something of the turn that is running reached this window. */
  private heard(): boolean {
    return this.arrived.some((envelope) => envelope.turn_id === this.engine.pending);
  }

  /** This window was told that the turn runs: by its events, by a read, or by the answer to its own message. */
  private knows(turn: string): boolean {
    const ours = this.scripts.some((script) => script.turn === turn && script.ours);
    return ours || this.heard() || this.state?.view?.chat.pending_turn === turn;
  }

  private async drain(): Promise<void> {
    for (let round = 0; round < 4; round += 1) {
      for (let moments = 0; moments < 2_000; moments += 1) {
        const read = this.reads[0];
        if (!this.engine.idle) await this.happen(['engine', () => this.engine.step()]);
        else if (this.sends.length > 0) await this.happen(['send answered', () => this.sent()]);
        else if (this.frames.length > 0) await this.happen(['frame', () => this.frame()]);
        else if (read && read.stage < STAGES) await this.happen([`read stage ${read.stage}`, () => this.compute(read)]);
        else if (read) await this.happen(['answer', () => this.answer(read)]);
        else break;
      }
      await this.happen(['a second', () => vi.advanceTimersByTime(1_000)]);
    }
  }
}

/** The live blocks for a turn of which only some events arrived, from the whole of it. */
function withHoles(all: readonly AiEventEnvelope[], arrived: ReadonlySet<AiEventEnvelope>): LiveBlock[] {
  const blocks: LiveBlock[] = [];
  let hole = false;
  for (const envelope of all) {
    if (!arrived.has(envelope)) {
      hole = true;
      continue;
    }
    if (hole && blocks.at(-1)?.type !== 'missed') blocks.push({ type: 'missed' });
    const { event } = envelope;
    const last = hole ? undefined : blocks.at(-1);
    hole = false;
    if (event.type === 'text' && last?.type === 'text') last.text += event.delta;
    else if (event.type === 'thinking' && last?.type === 'thinking') last.summary += event.delta;
    else if (event.type === 'tool_end') {
      const step = blocks.findLast((block) => block.type === 'tool' && block.call_id === event.call_id);
      if (step?.type === 'tool') Object.assign(step, { status: event.status, result_summary: event.result_summary });
    } else if (event.type === 'error') blocks.push({ type: 'error', code: event.code, message: event.message });
    else blocks.push(...blocksOf([event]));
  }
  return blocks;
}

/** The live blocks, with the notice that this window came late as the mark it is of a missing beginning. */
function drawnOf(live: LiveTurn): LiveBlock[] {
  return live.partial ? [{ type: 'missed' }, ...live.blocks] : live.blocks;
}

/** What a turn cost, from all of its events. */
function used(all: readonly AiEventEnvelope[]): TokenUsage | null {
  const calls = all.flatMap(({ event }) => (event.type === 'usage' ? [event] : []));
  if (calls.length === 0) return null;
  const sum = (of: (call: TokenUsage) => number) => calls.reduce((total, call) => total + of(call), 0);
  return { input_tokens: sum((call) => call.input_tokens), output_tokens: sum((call) => call.output_tokens) };
}

/** Runs `scenario` for every seed, and says which one and what happened in it when it fails. */
async function forEverySeed(count: number, weather: Weather, scenario: (world: World) => void): Promise<void> {
  // `VITE_SEEDS=20` looks twenty times as far, by hand.
  const seeds = count * Number(import.meta.env.VITE_SEEDS ?? 1);
  for (let seed = 1; seed <= seeds; seed += 1) {
    useConnection.setState({ state: 'online' });
    const world = new World(seed, weather);
    try {
      await world.run();
      await world.calm();
      scenario(world);
    } catch (error) {
      const scripts = world.scripts.map(({ turn, end, events }) => `${turn} (${end}): ${events.map((event) => event.type).join(' ')}`);
      const message = error instanceof Error ? error.message : String(error);
      throw new Error(`seed ${seed}: ${message}\n${scripts.join('\n')}\n${world.log.join(', ')}`, { cause: error });
    } finally {
      world.following.stop();
    }
  }
}

/** A second or two of work, which a machine that is busy with other things can make many of. */
const PATIENT = { timeout: 120_000 };

describe('following a chat', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    client.handlers.clear();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it('ends as though everything had arrived in order, whichever of the reads and the events came first', PATIENT, async () => {
    let running = 0;
    let asking = 0;
    await forEverySeed(600, { losses: false, restarts: false }, ({ engine, scripts, state }) => {
      const inOrder = new ChatStream();
      const chat = { ...(state?.view?.chat as AiChatView['chat']), pending_turn: null, seq: 0 };
      inOrder.attach({ chat, messages: [], seq: 0, approvals: [] });
      for (const { turn } of scripts) for (const envelope of engine.said.get(turn) ?? []) inOrder.receive(envelope);
      inOrder.attach(state?.view as AiChatView);

      expect(state?.view?.messages).toEqual(engine.messages);
      expect(state?.snapshot).toEqual(inOrder.snapshot());
      expect(state?.snapshot.live?.partial ?? false).toBe(false);
      expect(state?.snapshot.live?.approvals ?? []).toEqual(engine.waiting);
      expect(isAnswering(state!.snapshot, state?.view?.chat.pending_turn)).toBe(engine.pending !== null);
      if (engine.pending !== null) running += 1;
      if (engine.waiting.length > 0) asking += 1;
    });
    // Both kinds of ending were really there to be got wrong.
    expect(running).toBeGreaterThan(100);
    expect(asking).toBeGreaterThan(60);
  });

  it('loses nothing that arrived, and marks what did not, when events are dropped and the engine starts again', PATIENT, async () => {
    let holes = 0;
    let begun = 0;
    let asking = 0;
    let found = 0;
    await forEverySeed(1_500, { losses: true, restarts: true }, (world) => {
      const { engine, state } = world;
      const snapshot = state!.snapshot;
      found += world.found;
      expect(state?.error).toBeNull();
      expect(snapshot.messages).toEqual(engine.messages);
      expect(snapshot.pendingUser).toBeNull();
      expect(snapshot.gap).toBe(false);
      expect(isAnswering(snapshot, state?.view?.chat.pending_turn)).toBe(engine.pending !== null);

      const { live } = snapshot;
      if (engine.pending === null) {
        // Every answer is in the history, and nothing is left beside it.
        expect(live).toBeNull();
        return;
      }
      const all = engine.said.get(engine.pending) ?? [];
      const arrived = new Set(world.arrived.filter((envelope) => all.includes(envelope)));
      // What the turn is waiting on is on the screen, whether or not the
      // event that asked it arrived, and nothing that has been answered is.
      expect(live?.approvals ?? []).toEqual(engine.waiting);
      if (engine.waiting.length > 0) asking += 1;
      if (arrived.size === 0) {
        expect(live?.blocks ?? []).toEqual([]);
        return;
      }
      if (!live) throw new Error('the running turn is not shown');
      expect(live.turn_id).toBe(engine.pending);
      expect(live.running).toBe(true);

      // The turn exactly, with a mark wherever some of it is missing.
      const expected = withHoles(all, arrived);
      expect(drawnOf(live)).toEqual(expected);

      const missing = all.some((envelope) => !arrived.has(envelope));
      if (missing && expected.some((block) => block.type === 'missed')) expect(live.usage).toBeNull();
      if (!missing) expect(live.usage).toEqual(used(all));
      if (expected.slice(1).some((block) => block.type === 'missed')) holes += 1;
      if (all[0] && !arrived.has(all[0])) begun += 1;
    });
    expect(holes).toBeGreaterThan(20);
    expect(begun).toBeGreaterThan(20);
    expect(asking).toBeGreaterThan(100);
    expect(found).toBeGreaterThan(20);
  });
});

// ------------------------------------------------------------------ at once

/** The chat as a read has it. `storedAt` is the number its last turn ended with, when that is not the last one there is. */
function asRead(what: {
  answers?: string[];
  seq?: number;
  storedAt?: number;
  running?: string;
  asking?: PendingApproval[];
}): AiChatView {
  const messages = (what.answers ?? []).map((text, index): UiMessage => ({
    id: `${index}`,
    chat_id: CHAT,
    turn_id: `t${index + 1}`,
    role: 'assistant',
    at: 0,
    blocks: [{ type: 'text', text }],
  }));
  return {
    chat: {
      id: CHAT,
      title: 'a chat',
      created_at: 0,
      updated_at: 0,
      provider_id: 'p',
      provider_kind: 'openai',
      model: 'm',
      messages: messages.length,
      seq: what.storedAt ?? what.seq ?? 0,
      generation: 1,
      pending_turn: what.running ?? null,
      prefix: '',
    },
    messages,
    seq: what.seq ?? 0,
    approvals: what.asking ?? [],
  };
}

/** A window on the chat, with the test in the engine's place: each read waits until it is answered here. */
function open() {
  const reads: { answer: (view: AiChatView) => Promise<void>; fail: () => Promise<void> }[] = [];
  client.rpc = () =>
    new Promise<unknown>((resolve, reject) => {
      reads.push({
        answer: (view) => (resolve(view), settle()),
        fail: () => (reject(new RpcError('unavailable', 'the engine did not answer')), settle()),
      });
    });
  const seen: { state: ChatState | null } = { state: null };
  const following = followChat(CHAT, (state) => (seen.state = state));
  const hear = (turn_id: string, seq: number, event: AiEvent) => deliver('ai.event', { chat_id: CHAT, turn_id, seq, event });
  return { reads, seen, following, hear };
}

/*
 * The scenarios above say where the window ends up, and the watch it keeps on
 * a turn that has gone quiet gets it there in two seconds at the latest. These
 * say what it does not wait for, and what nothing but the watch can find.
 */
describe('a window that has missed something', () => {
  const question: PendingApproval = { call_id: 'c1', name: 'run_commands', title: 'Run commands', detail: 'show version' };
  let window: ReturnType<typeof open>;

  beforeEach(() => {
    vi.useFakeTimers();
    client.handlers.clear();
    useConnection.setState({ state: 'online' });
    window = open();
  });
  afterEach(() => {
    window.following.stop();
    vi.useRealTimers();
  });

  it('reads the chat as soon as the server says that it left events out, with nothing more to come', async () => {
    await window.reads[0]?.answer(asRead({}));
    // A turn somebody asked for elsewhere, from its first word to its last.
    // Nothing was running when this window last looked, so nothing else tells it.
    deliver('events.lagged', { missed: 40 });
    expect(window.reads).toHaveLength(2);
    await window.reads[1]?.answer(asRead({ answers: ['Gi0/3 is down.'], seq: 40 }));
    expect(window.seen.state?.snapshot.messages).toHaveLength(1);
  });

  it('shows what it reads while the server goes on leaving events out, and asks one thing at a time', async () => {
    // A window that cannot keep up is told so at nearly every event. To begin
    // anew each time would show it nothing, and keep the engine busy with it.
    const notices = () => {
      for (let notice = 0; notice < 50; notice += 1) deliver('events.lagged', { missed: 1 });
    };
    notices();
    expect(window.reads).toHaveLength(1);
    await window.reads[0]?.answer(asRead({ running: 't1', seq: 7, asking: [question] }));
    expect(window.seen.state?.loading).toBe(false);
    expect(window.seen.state?.snapshot.live?.approvals).toEqual([question]);

    // That was asked before the last of them, so it is asked again. Once.
    expect(window.reads).toHaveLength(2);
    notices();
    expect(window.reads).toHaveLength(2);
    await window.reads[1]?.answer(asRead({ answers: ['Gi0/3 is down.'], seq: 60 }));
    expect(window.seen.state?.snapshot).toMatchObject({ live: null, messages: [{ turn_id: 't1' }] });
    expect(window.reads).toHaveLength(3);
    await window.reads[2]?.answer(asRead({ answers: ['Gi0/3 is down.'], seq: 60 }));
    expect(window.reads).toHaveLength(3);

    // It has caught up, so the numbers count again: a hole is asked about at once.
    window.hear('t2', 62, { type: 'text', delta: 'is down.' });
    expect(window.reads).toHaveLength(4);
  });

  it('knows that it came late to a turn that began among what was left out, though an older read is answered first', async () => {
    deliver('events.lagged', { missed: 40 });
    await window.reads[0]?.answer(asRead({ seq: 3 }));
    await window.reads[1]?.answer(asRead({ running: 't2', storedAt: 30, seq: 44 }));
    window.hear('t2', 45, { type: 'text', delta: 'is down.' });
    expect(window.seen.state?.snapshot.live).toMatchObject({ partial: true, blocks: [{ type: 'text', text: 'is down.' }] });
  });

  it('does not wait for a read that the connection took with it, nor believe its answer afterwards', async () => {
    useConnection.setState({ state: 'offline' });
    useConnection.setState({ state: 'online' });
    expect(window.reads).toHaveLength(2);
    await window.reads[1]?.answer(asRead({ running: 't1', seq: 7, asking: [question] }));
    expect(window.seen.state?.snapshot.live?.approvals).toEqual([question]);
    await window.reads[0]?.answer(asRead({}));
    expect(window.seen.state?.snapshot.live?.approvals).toEqual([question]);
  });

  it('reads the chat as soon as the numbers show a hole', async () => {
    await window.reads[0]?.answer(asRead({ running: 't1', seq: 3 }));
    window.hear('t1', 4, { type: 'text', delta: 'The port is ' });
    expect(window.reads).toHaveLength(1);
    window.hear('t1', 6, { type: 'text', delta: 'down.' });
    expect(window.reads).toHaveLength(2);
  });

  it('reads the chat as soon as a turn ends, and shows its answer until it has', async () => {
    await window.reads[0]?.answer(asRead({}));
    window.hear('t1', 1, { type: 'text', delta: 'Gi0/3 is down.' });
    expect(window.reads).toHaveLength(1);
    window.hear('t1', 2, { type: 'done', stop: 'end' });
    expect(window.reads).toHaveLength(2);
    expect(window.seen.state?.snapshot.live?.blocks).toEqual([{ type: 'text', text: 'Gi0/3 is down.' }]);
    await window.reads[1]?.answer(asRead({ answers: ['Gi0/3 is down.'], seq: 2 }));
    expect(window.seen.state?.snapshot.live).toBeNull();
    expect(window.seen.state?.snapshot.messages).toHaveLength(1);
  });

  it('asks about a turn that nothing is heard of, and leaves a chat alone in which nothing runs', async () => {
    await window.reads[0]?.answer(asRead({ running: 't1', seq: 3 }));
    // Its question went by, and nobody said that anything had.
    vi.advanceTimersByTime(QUIET_MS + 1_000);
    expect(window.reads).toHaveLength(2);
    await window.reads[1]?.answer(asRead({ running: 't1', seq: 5, asking: [question] }));
    expect(window.seen.state?.snapshot.live?.approvals).toEqual([question]);
    vi.advanceTimersByTime(QUIET_MS + 1_000);
    expect(window.reads).toHaveLength(3);
    await window.reads[2]?.answer(asRead({ answers: ['Then I leave it at that.'], seq: 9 }));
    vi.advanceTimersByTime(600_000);
    expect(window.reads).toHaveLength(3);
  });

  it('asks what became of its own message when nothing is heard of it, and not before that is strange', async () => {
    await window.reads[0]?.answer(asRead({}));
    // The socket has died without a word, as one does when a laptop changes
    // networks. The message went over a connection of its own.
    vi.advanceTimersByTime(600_000);
    window.following.sent('t1', 'read the version');
    vi.advanceTimersByTime(QUIET_MS - 1);
    expect(window.reads).toHaveLength(1);
    vi.advanceTimersByTime(1_001);
    expect(window.reads).toHaveLength(2);
    await window.reads[1]?.answer(asRead({ running: 't1', seq: 5, asking: [question] }));
    expect(window.seen.state?.snapshot.live?.approvals).toEqual([question]);
  });

  it('asks once more about its own message though it has read it back, and lets a turn that never began be', async () => {
    // The engine stores the message before the chat that names its turn, and
    // reads them the other way round: what a read brings can be the one
    // without the other.
    const unanswered = asRead({});
    const blocks: UiBlock[] = [{ type: 'text', text: 'read the version' }];
    unanswered.messages = [{ id: '0', chat_id: CHAT, turn_id: 't1', role: 'user', at: 0, blocks }];
    await window.reads[0]?.answer(unanswered);
    window.following.sent('t1', 'read the version');
    vi.advanceTimersByTime(QUIET_MS);
    expect(window.reads).toHaveLength(2);
    await window.reads[1]?.fail();
    vi.advanceTimersByTime(QUIET_MS);
    expect(window.reads).toHaveLength(3);
    // Stopped while it waited for its place: there is nothing to wait for.
    await window.reads[2]?.answer(unanswered);
    vi.advanceTimersByTime(600_000);
    expect(window.reads).toHaveLength(3);
  });

  it('asks again about a hole when the read that was to close it fails, though nothing runs any more', async () => {
    await window.reads[0]?.answer(asRead({ seq: 3 }));
    // Of a turn somebody asked for elsewhere, only the last word arrives.
    window.hear('t1', 9, { type: 'done', stop: 'end' });
    expect(window.reads).toHaveLength(2);
    await window.reads[1]?.fail();
    vi.advanceTimersByTime(QUIET_MS + 1_000);
    expect(window.reads).toHaveLength(3);
    await window.reads[2]?.answer(asRead({ answers: ['Gi0/3 is down.'], seq: 9 }));
    expect(window.seen.state).toMatchObject({ error: null, snapshot: { gap: false, live: null } });
    vi.advanceTimersByTime(600_000);
    expect(window.reads).toHaveLength(3);
  });
});
