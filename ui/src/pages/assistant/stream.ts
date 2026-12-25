/**
 * The attach protocol for a chat, on its own so it can be reasoned about and
 * tested.
 *
 * A turn's output reaches the UI twice: live, as `ai.event` increments, and
 * afterwards as the message the backend stored. The backend keeps the turn
 * that is running in memory until it ends, so the two never hold the same
 * thing at the same time, and neither can stand in for the other:
 *
 *   * `ai.chats.get` brings the stored history, and of the running turn only
 *     the questions it is waiting on, whatever number it was answered at;
 *   * the events are all there is of the rest of the running turn. One that
 *     arrived is kept, and shown, whatever a read says and whether or not a
 *     read is answered at all.
 *
 * So a read never decides what becomes of an event, and an event never waits
 * for a read. What ties the two together is the turn: the moment the history
 * holds the message of a turn, everything heard of that turn is thrown away
 * and nothing more of it is kept, so the full answer lands exactly once.
 *
 * A question is the one thing a person has to see while it is asked, so it is
 * the one thing both bring: up to the number a read was answered at, the
 * backend's list says which are waiting, and after it the events do.
 *
 * `seq` rises by one per chat. Three things are read from it:
 *
 *   * within a turn, which events were heard already and in what order they
 *     go, however they arrived;
 *   * what is missing. A turn with a hole in it is drawn with the hole marked
 *     (`missed`), never as though the words on either side of it belonged
 *     together, and one whose beginning was before this window attached says
 *     so (`partial`). Both are replaced in full when the turn ends;
 *   * that something happened while nobody was listening: `gap` asks the
 *     caller to read the chat again, because a turn may have ended in there.
 *
 * The numbers belong to one run of the backend. It stores them only when a
 * turn ends, so one that was stopped in the middle of a turn and started again
 * counts on from an earlier number: a number seen before says nothing about a
 * turn not seen before.
 */

import type {
  AiChatView,
  AiEvent,
  AiEventEnvelope,
  AiQuestion,
  AiStop,
  TokenUsage,
  UiBlock,
  UiMessage,
} from '@/api/types/ai';

/** A tool call waiting for `ai.approve`. */
export type PendingApproval = AiQuestion;

/**
 * A model endpoint failure. The backend stores it as a notice, but while the
 * turn is live it is worth more than a notice: it carries the code.
 */
export interface ErrorBlock {
  type: 'error';
  code: string;
  message: string;
}

/** Events were lost here: what comes next does not follow on from what is above. */
export interface MissedBlock {
  type: 'missed';
}

export type LiveBlock = UiBlock | ErrorBlock | MissedBlock;

/** The turn that is being answered right now. */
export interface LiveTurn {
  turn_id: string;
  blocks: LiveBlock[];
  /** Null too when some of the turn is missing: a sum over the rest would be a wrong number. */
  usage: TokenUsage | null;
  running: boolean;
  stop: AiStop | null;
  approvals: PendingApproval[];
  /**
   * The turn was already under way when this window attached, so its first
   * part is in the backend's store and not here.
   */
  partial: boolean;
}

/** The message this window sent, before the backend's copy of it arrives. */
export interface PendingUserMessage {
  turn_id: string;
  text: string;
  at: number;
}

export interface ChatSnapshot {
  /** The stored history, oldest first. */
  messages: UiMessage[];
  /** What this window sent and has not read back yet. */
  pendingUser: PendingUserMessage | null;
  live: LiveTurn | null;
  /** Events were missed: read the chat again. */
  gap: boolean;
}

/**
 * A stretch of a turn with nothing missing inside it. Text that follows on
 * from text is one stretch, so what is kept of a turn is as long as what is
 * shown of it, however many events it came in.
 */
interface Heard {
  from: number;
  to: number;
  event: AiEvent;
}

/** What has been heard of one turn, in the order of its numbers. */
interface Turn {
  id: string;
  heard: Heard[];
  /**
   * A number this turn began after, as close to it as is known. Null while
   * nothing is known: then nothing is said about whether its beginning is
   * here.
   */
  after: number | null;
}

/** What the backend said was waiting for an answer, and the number it said so at. */
interface Waiting {
  turn_id: string;
  seq: number;
  questions: PendingApproval[];
}

/** The later of two numbers, either of which may not be known. */
function later(a: number | null, b: number | null): number | null {
  if (a === null || b === null) return a ?? b;
  return Math.max(a, b);
}

/** `next` told on from `event`, or null when the two are separate things. */
function continued(event: AiEvent, next: AiEvent): AiEvent | null {
  if (event.type === 'text' && next.type === 'text') return { type: 'text', delta: event.delta + next.delta };
  if (event.type === 'thinking' && next.type === 'thinking') {
    return { type: 'thinking', delta: event.delta + next.delta };
  }
  return null;
}

/** Puts an event where its number says it goes, once. */
function hear(heard: Heard[], seq: number, event: AiEvent): void {
  // From the end: events arrive in order, so this is hardly ever a search.
  let at = heard.length;
  while (at > 0 && (heard[at - 1]?.from ?? 0) > seq) at -= 1;
  const before = heard[at - 1];
  if (before && seq <= before.to) return;
  const joined = before && before.to === seq - 1 ? continued(before.event, event) : null;
  if (before && joined) heard[at - 1] = { from: before.from, to: seq, event: joined };
  else heard.splice(at, 0, { from: seq, to: seq, event });
}

/** What is known of a running turn, as it goes on screen. */
function draw(turn: Turn, joined: boolean, waiting: Waiting | null): LiveTurn | null {
  const first = turn.heard[0];
  let approvals = waiting?.questions ?? [];
  if (!first && approvals.length === 0) return null;

  const begun = first ? turn.after !== null && first.from > turn.after + 1 : joined;
  const partial = begun && joined;
  const blocks: LiveBlock[] = [];
  // One mark says it, however many pieces are missing in a row, and none is
  // needed below the notice that the beginning is not here.
  const missed = () => {
    if (blocks.length === 0 ? !partial : blocks.at(-1)?.type !== 'missed') blocks.push({ type: 'missed' });
  };
  if (begun) missed();
  let whole = !begun;
  let counted = false;
  const usage: TokenUsage = { input_tokens: 0, output_tokens: 0 };
  let stop: AiStop | null = null;

  let expected = first?.from ?? 0;
  for (const { from, to, event } of turn.heard) {
    if (from > expected) {
      missed();
      whole = false;
    }
    expected = to + 1;

    // What draws nothing, a count of tokens say, does not break off a text.
    const above = blocks.at(-1);
    switch (event.type) {
      case 'text':
        if (above?.type === 'text') above.text += event.delta;
        else blocks.push({ type: 'text', text: event.delta });
        break;
      case 'thinking':
        if (above?.type === 'thinking') above.summary += event.delta;
        else blocks.push({ type: 'thinking', summary: event.delta });
        break;
      case 'tool_start':
        blocks.push({
          type: 'tool',
          call_id: event.call_id,
          name: event.name,
          title: event.title,
          status: 'running',
          input_summary: event.input_summary,
          result_summary: '',
        });
        break;
      case 'tool_end': {
        // The start can be what was lost: then there is no step to complete,
        // and the mark where it would have been stands for both.
        const index = blocks.findLastIndex(
          (block) => block.type === 'tool' && block.call_id === event.call_id,
        );
        const step = blocks[index];
        if (step?.type === 'tool') {
          blocks[index] = {
            ...step,
            status: event.status,
            result_summary: event.result_summary,
            ...(event.link ? { link: event.link } : {}),
          };
        }
        approvals = approvals.filter((approval) => approval.call_id !== event.call_id);
        break;
      }
      case 'approval_needed':
        // The backend's list goes further than this. A question that is not
        // on it has been answered, and what was lost is the end of its call.
        if (waiting && to <= waiting.seq) break;
        approvals = [
          ...approvals.filter((approval) => approval.call_id !== event.call_id),
          { call_id: event.call_id, name: event.name, title: event.title, detail: event.detail },
        ];
        break;
      case 'notice':
        blocks.push({ type: 'notice', text: event.text });
        break;
      case 'usage':
        counted = true;
        usage.input_tokens += event.input_tokens;
        usage.output_tokens += event.output_tokens;
        break;
      case 'error':
        blocks.push({ type: 'error', code: event.code, message: event.message });
        break;
      case 'done':
        stop = event.stop;
        approvals = [];
        break;
    }
  }

  // Stopped before it began. There is nothing of it to show, and the backend
  // stores no message for it that would take its place.
  if (stop !== null && blocks.every((block) => block.type === 'missed')) return null;

  return {
    turn_id: turn.id,
    blocks,
    usage: whole && counted ? usage : null,
    running: stop === null,
    stop,
    approvals,
    partial,
  };
}

/** Keeps one chat's transcript in step with the backend. */
export class ChatStream {
  private messages: UiMessage[] = [];
  /** The turns whose answer is in the history. */
  private stored = new Set<string>();
  private pendingUser: PendingUserMessage | null = null;

  /**
   * The turn that is being answered. One is enough: a chat answers one turn
   * at a time, so hearing of another means that this one is over.
   */
  private turn: Turn | null = null;
  private live: LiveTurn | null = null;
  private waiting: Waiting | null = null;
  /** The turn that was already running when this window attached. */
  private joined: string | null = null;

  /** The chat has been read since this window last knew it was not listening. */
  private attached = false;
  /** … or at all. Until then nothing is known about what it holds. */
  private read = false;

  /** The highest number heard since then, of any turn. */
  private last: number | null = null;
  /** The number the last read was answered at. */
  private covered = 0;
  /** The highest number that never arrived, as far as the numbers tell. */
  private missing = 0;
  /** A number the next turn begins after (see {@link Turn.after}). */
  private after: number | null = null;

  snapshot(): ChatSnapshot {
    return {
      messages: this.messages,
      pendingUser: this.pendingUser,
      live: this.read ? this.live : null,
      // A read vouches for everything up to its own number: it holds what
      // ended by then, and what is still running it could not hold anyway.
      gap: this.missing > this.covered,
    };
  }

  /**
   * Record that `ai.send` was accepted. The user's message is stored by the
   * backend but never announced on the event stream, so it is shown from here
   * until the next read brings it back.
   */
  sent(turn_id: string, text: string, at: number = Date.now()): void {
    // A read can be answered before the call that sent the message is.
    if (this.messages.some((message) => message.role === 'user' && message.turn_id === turn_id)) return;
    this.pendingUser = { turn_id, text, at };
  }

  /**
   * The answer to `ai.chats.get`. Safe to call again at any time — that is
   * what `done`, a raised `gap` and a reconnect each do — with answers in the
   * order they were asked for.
   */
  attach(view: AiChatView): void {
    this.messages = view.messages;
    this.stored = new Set(
      view.messages.filter((message) => message.role === 'assistant').map((message) => message.turn_id),
    );
    if (this.pendingUser) {
      const sent = this.pendingUser.turn_id;
      const readBack = view.messages.some((message) => message.role === 'user' && message.turn_id === sent);
      if (readBack) this.pendingUser = null;
    }
    if (this.turn && this.isOver(this.turn.id)) this.turn = null;

    // The chat is read before its messages: a turn that it says is running can
    // have its answer among them.
    const pending = view.chat.pending_turn;
    const running = pending && !this.isOver(pending) ? pending : null;

    // Where the running turn began: right after the number the chat was stored
    // with, which is the last one of the turn before. (Of a turn that has only
    // been heard of, this read says nothing: there may be others in between.)
    // With none running, everything up to now is behind the next one.
    this.after = running ? view.chat.seq : view.seq;
    if (this.turn?.id === running) this.turn.after = later(this.turn.after, view.chat.seq);
    // Only a read that follows a time of not listening can find a turn whose
    // beginning nobody here was told of.
    if (!this.attached) this.joined = running;

    // A question is shown though nothing else of its turn was heard here.
    this.waiting = running ? { turn_id: running, seq: view.seq, questions: view.approvals } : null;
    if (running && !this.turn) this.turn = { id: running, heard: [], after: this.after };

    this.covered = view.seq;
    this.attached = true;
    this.read = true;
    this.redraw();
  }

  /**
   * This window was not listening for a while: the stream dropped, or the
   * backend says it left events out. What was heard stays, since no read can
   * bring it back. The numbers do not: the backend may have been started
   * again, and then it counts on from an earlier one.
   */
  detach(): void {
    this.attached = false;
    this.last = null;
    this.missing = 0;
    this.after = null;
  }

  /** One `ai.event` for this chat. */
  receive({ turn_id, seq, event }: AiEventEnvelope): void {
    // Until this window is attached a read is on its way that was asked after
    // it began to listen, and what came before that is in there.
    if (this.attached && seq > (this.last ?? 0) + 1) this.missing = seq - 1;
    const before = this.last;
    this.last = later(this.last, seq);

    if (this.turn?.id !== turn_id) {
      if (this.isOver(turn_id)) {
        // The end of a turn the history has already. A read can overtake it
        // on its way, and be about the next turn and the question that one is
        // waiting on: neither may go because of this. All it tells is that
        // the next one begins after it.
        if (this.turn) this.turn.after = later(this.turn.after, seq);
        return;
      }
      this.turn = { id: turn_id, heard: [], after: later(this.after, before) };
    }
    hear(this.turn.heard, seq, event);
    this.redraw();
  }

  /** A turn has been heard that has not ended, whether or not the chat could be read. */
  get answering(): boolean {
    return this.live?.running ?? false;
  }

  /**
   * The history holds the answer to this turn, or goes on after it: a turn
   * that was stopped before it began is never answered.
   */
  private isOver(turn: string): boolean {
    const known = this.messages.some((message) => message.turn_id === turn);
    return this.stored.has(turn) || (known && this.messages.at(-1)?.turn_id !== turn);
  }

  private redraw(): void {
    const { turn, waiting } = this;
    this.live = turn && draw(turn, this.joined === turn.id, waiting?.turn_id === turn.id ? waiting : null);
  }
}

/** True while a turn of this chat is being answered. */
export function isAnswering(snapshot: ChatSnapshot, chatPendingTurn?: string | null): boolean {
  const { live, pendingUser } = snapshot;
  if (live?.running) return true;
  // Between `ai.send` answering and the first event, and after a reload while
  // a turn of someone else's window is still running.
  if (pendingUser && pendingUser.turn_id !== live?.turn_id) return true;
  if (live) return false;
  return Boolean(chatPendingTurn);
}
