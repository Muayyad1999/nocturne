/**
 * The attach protocol for a chat, on its own so it can be reasoned about and
 * tested.
 *
 * A turn's output reaches the UI twice: live, as `ai.event` increments, and
 * afterwards as the message the backend stored. `seq` rises by one per chat
 * and is persisted, so a window that comes back can tell whether it missed
 * anything. The rules this implements:
 *
 *   * events that arrive before the `ai.chats.get` answer are held, not
 *     dropped;
 *   * an event this window has already applied is ignored, and so is one of a
 *     turn whose stored message the snapshot holds, so a reload can never show
 *     a sentence twice. The snapshot's `seq` alone covers nothing of the turn
 *     that is running: that turn is not stored until it ends, so its events
 *     are applied when they come, however the read that overtook them on the
 *     way was numbered — a question the turn is waiting on included, which no
 *     read could bring back;
 *   * a jump in `seq` means the window was not listening: `gap` is raised and
 *     the caller reads the chat again rather than rendering a hole. What
 *     arrives from the jump on is held, as before the first read, and applied
 *     on top of that read: the read cannot bring back anything of the turn
 *     that is running, so an event of it that did arrive is all there will
 *     be of it — the question the turn is waiting on included;
 *   * the live turn is thrown away the moment the stored history contains the
 *     message for it — which the backend appends *before* it sends `done`, so
 *     the full answer always lands, exactly once.
 *
 * What cannot be recovered is the part of a running turn that streamed before
 * this window attached: the backend keeps it in memory until the turn ends.
 * That turn is marked `partial`, said so on screen, and replaced in full when
 * `done` arrives.
 */

import type {
  AiChatView,
  AiEventEnvelope,
  AiStop,
  TokenUsage,
  UiBlock,
  UiMessage,
} from '@/api/types/ai';

/** A tool call waiting for `ai.approve`. */
export interface PendingApproval {
  call_id: string;
  name: string;
  title: string;
  /** The arguments, as the backend summarised them for a human to read. */
  detail: string;
}

/**
 * A model endpoint failure. The backend stores it as a notice, but while the
 * turn is live it is worth more than a notice: it carries the code.
 */
export interface ErrorBlock {
  type: 'error';
  code: string;
  message: string;
}

export type LiveBlock = UiBlock | ErrorBlock;

/** The turn that is being answered right now. */
export interface LiveTurn {
  turn_id: string;
  blocks: LiveBlock[];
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
  /** The highest `seq` applied to this snapshot. */
  seq: number;
}

function lastBlock(blocks: LiveBlock[]): LiveBlock | undefined {
  return blocks[blocks.length - 1];
}

/** Keeps one chat's transcript in step with the backend's numbering. */
export class ChatStream {
  private messages: UiMessage[] = [];
  private turnsInHistory = new Set<string>();
  private pendingUser: PendingUserMessage | null = null;
  private live: LiveTurn | null = null;
  /** The last event number this window applied, or passed over as stored. */
  private applied = 0;
  /** The highest event number the last read was answered at. */
  private covered = 0;
  private held: AiEventEnvelope[] = [];
  private attached = false;
  private gap = false;
  /**
   * A turn that was already running when this window last read the chat: its
   * beginning was published before anyone here was listening.
   */
  private joinedTurn: string | null = null;

  snapshot(): ChatSnapshot {
    return {
      messages: this.messages,
      pendingUser: this.pendingUser,
      live: this.live,
      gap: this.gap,
      seq: Math.max(this.applied, this.covered),
    };
  }

  get isAttached(): boolean {
    return this.attached;
  }

  /**
   * Record that `ai.send` was accepted. The user's message is stored by the
   * backend but never announced on the event stream, so it is shown from here
   * until the next read brings it back.
   */
  sent(turn_id: string, text: string, at: number = Date.now()): void {
    this.pendingUser = { turn_id, text, at };
  }

  /**
   * The answer to `ai.chats.get`. Safe to call again at any time — that is
   * what `done`, a raised `gap` and a reconnect each do.
   */
  attach(view: AiChatView): void {
    this.messages = view.messages;
    this.turnsInHistory = new Set(
      view.messages.filter((message) => message.role === 'assistant').map((message) => message.turn_id),
    );
    if (this.pendingUser) {
      const read = view.messages.some(
        (message) => message.role === 'user' && message.turn_id === this.pendingUser?.turn_id,
      );
      if (read) this.pendingUser = null;
    }
    // A live turn whose stored message has arrived is finished with; one that
    // is still running keeps streaming on top of this snapshot.
    if (this.live && this.turnsInHistory.has(this.live.turn_id)) this.live = null;

    // A turn is only missing its beginning if events could have been missed:
    // the first read of this chat, or a read answering a gap. A read that
    // lands while the stream is healthy teaches nothing new about what was
    // published, so a turn that starts around it is still whole here.
    const couldHaveMissed = !this.attached || this.gap;
    const pending = view.chat.pending_turn ?? null;
    this.joinedTurn =
      couldHaveMissed &&
      pending !== null &&
      this.live?.turn_id !== pending &&
      this.pendingUser?.turn_id !== pending
        ? pending
        : this.joinedTurn;

    // Only ever forward: a read that answers late must not re-open what an
    // earlier one covered. What this window applied is kept apart from it.
    if (view.seq > this.covered) this.covered = view.seq;
    this.gap = false;
    this.attached = true;

    const held = [...this.held].sort((a, b) => a.seq - b.seq);
    this.held = [];
    for (const event of held) this.receive(event);
  }

  /**
   * Back to "nothing on screen is known", for the next attach. What is held
   * stays: it arrived, and the next read cannot bring back what it holds of a
   * running turn. The events of a socket that came back can be here before
   * the window has noticed that it went.
   */
  detach(): void {
    this.attached = false;
  }

  /** One `ai.event` for this chat. */
  receive(event: AiEventEnvelope): void {
    if (!this.attached || this.gap) {
      this.held.push(event);
      return;
    }
    // Already on screen.
    if (event.seq <= this.applied) return;
    // The read vouches for everything up to its own number, so only a jump
    // past that is a hole.
    if (event.seq > Math.max(this.applied, this.covered) + 1) {
      // Something happened while nobody was listening. Only a fresh read can
      // say what, so nothing is rendered from here until it lands.
      this.gap = true;
      this.held.push(event);
      return;
    }
    this.applied = event.seq;
    // In the stored history already, which says it whole.
    if (event.seq <= this.covered && this.turnsInHistory.has(event.turn_id)) return;
    this.apply(event);
  }

  /** Forget a `gap` that the caller has answered with a read. */
  clearGap(): void {
    this.gap = false;
  }

  private turn(envelope: AiEventEnvelope): LiveTurn {
    if (this.live?.turn_id === envelope.turn_id) return this.live;
    this.live = {
      turn_id: envelope.turn_id,
      blocks: [],
      usage: null,
      running: true,
      stop: null,
      approvals: [],
      // Whole unless the last read found this very turn already running.
      partial: this.joinedTurn === envelope.turn_id,
    };
    return this.live;
  }

  private apply(envelope: AiEventEnvelope): void {
    const event = envelope.event;
    const turn = this.turn(envelope);
    // A new object every time, so React sees the change.
    const blocks = [...turn.blocks];

    switch (event.type) {
      case 'text': {
        const last = lastBlock(blocks);
        if (last?.type === 'text') blocks[blocks.length - 1] = { type: 'text', text: last.text + event.delta };
        else blocks.push({ type: 'text', text: event.delta });
        break;
      }
      case 'thinking': {
        const last = lastBlock(blocks);
        if (last?.type === 'thinking') {
          blocks[blocks.length - 1] = { type: 'thinking', summary: last.summary + event.delta };
        } else {
          blocks.push({ type: 'thinking', summary: event.delta });
        }
        break;
      }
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
        const index = blocks.findLastIndex(
          (block) => block.type === 'tool' && block.call_id === event.call_id,
        );
        const existing = blocks[index];
        if (existing?.type === 'tool') {
          blocks[index] = {
            ...existing,
            status: event.status,
            result_summary: event.result_summary,
            ...(event.link ? { link: event.link } : {}),
          };
        }
        this.live = {
          ...turn,
          blocks,
          approvals: turn.approvals.filter((approval) => approval.call_id !== event.call_id),
        };
        return;
      }
      case 'approval_needed':
        this.live = {
          ...turn,
          approvals: [
            ...turn.approvals.filter((approval) => approval.call_id !== event.call_id),
            {
              call_id: event.call_id,
              name: event.name,
              title: event.title,
              detail: event.detail,
            },
          ],
        };
        return;
      case 'notice':
        blocks.push({ type: 'notice', text: event.text });
        break;
      case 'usage':
        this.live = {
          ...turn,
          usage: {
            input_tokens: (turn.usage?.input_tokens ?? 0) + event.input_tokens,
            output_tokens: (turn.usage?.output_tokens ?? 0) + event.output_tokens,
          },
        };
        return;
      case 'error':
        blocks.push({ type: 'error', code: event.code, message: event.message });
        break;
      case 'done':
        this.live = { ...turn, running: false, stop: event.stop, approvals: [] };
        return;
    }

    this.live = { ...turn, blocks };
  }
}

/** Every answer the window is still waiting for, across the whole snapshot. */
export function approvalsOf(snapshot: ChatSnapshot): PendingApproval[] {
  return snapshot.live?.approvals ?? [];
}

/** True while a turn of this chat is being answered. */
export function isAnswering(snapshot: ChatSnapshot, chatPendingTurn?: string | null): boolean {
  if (snapshot.live) return snapshot.live.running;
  // Between `ai.send` answering and the first event, and after a reload while
  // a turn of someone else's window is still running.
  if (snapshot.pendingUser) return true;
  return Boolean(chatPendingTurn);
}
