/**
 * Which chat the dock and the full screen are both looking at, and the hook
 * that keeps one chat's transcript live.
 *
 * The dock and `/assistant` are the same conversation seen through two
 * windows, so the chosen chat is one piece of state shared between them. It is
 * deliberately not persisted: a new session opens the most recent chat, which
 * is what a person coming back to the application expects.
 */

import { useEffect, useRef, useState } from 'react';
import { create } from 'zustand';
import { rpc, subscribe, useConnection } from '@/api/client';
import type { RpcError } from '@/api/errors';
import type { AiChatView, AiEventEnvelope } from '@/api/types/ai';
import { ChatStream, type ChatSnapshot } from './stream';

interface CurrentChatState {
  chatId: string | null;
  setChatId: (id: string | null) => void;
  /** *New chat* was pressed, and the engine has not made it yet. */
  starting: boolean;
}

export const useCurrentChat = create<CurrentChatState>((set) => ({
  chatId: null,
  setChatId: (chatId) => set({ chatId }),
  starting: false,
}));

/** What is known of one chat. */
export interface ChatState {
  /** The chat as the backend last described it, with its running turn. */
  view: AiChatView | null;
  snapshot: ChatSnapshot;
  /** The first read has not answered yet. */
  loading: boolean;
  /** The last read failed. What was read before it is still here. */
  error: RpcError | null;
}

const EMPTY: ChatSnapshot = { messages: [], pendingUser: null, live: null, gap: false };
const UNREAD: ChatState = { view: null, snapshot: EMPTY, loading: true, error: null };
const NO_CHAT: ChatState = { ...UNREAD, loading: false };

export interface Following {
  /** Read the chat again (what Retry does). */
  reload(): void;
  /** Tell the transcript that `ai.send` was accepted. */
  sent(turnId: string, text: string): void;
  stop(): void;
}

/** Nothing has been heard for this long while a turn is said to be running: ask. */
export const QUIET_MS = 2_000;

/**
 * Follows one chat until it is stopped: subscribes **first**, then reads it,
 * so nothing that happens while the read is in flight is lost (`stream.ts`).
 * A gap in `seq`, the end of a turn, events the backend left out and the
 * event stream coming back each cause another read.
 */
export function followChat(chatId: string, show: (state: ChatState) => void): Following {
  const stream = new ChatStream();
  let state = UNREAD;
  let live = true;
  let lastHeard = Date.now();

  const update = (change: Partial<ChatState>) => {
    state = { ...state, ...change, snapshot: stream.snapshot() };
    show(state);
  };

  let reading = false;
  let readAgain = false;
  /** Events were left out since the read in flight was asked. */
  let behind = false;
  /** How many reads were asked, and which was the last to be answered. */
  let asked = 0;
  let answered = 0;
  /** The first read that knows of the message this window sent last. */
  let due = 0;

  /** Asks now. Only the answer to the newest question counts. */
  const ask = () => {
    asked += 1;
    const mine = asked;
    const current = () => live && mine === asked;
    reading = true;
    readAgain = false;
    behind = false;
    lastHeard = Date.now();
    void rpc<AiChatView>('ai.chats.get', { id: chatId })
      .then(
        (view) => {
          if (!current()) return;
          answered = mine;
          stream.attach(view);
          // Worth showing, but asked before the hole. What a turn did in
          // there is for the next read to find out, as after any other time
          // of not listening.
          if (behind) stream.detach();
          update({ view, error: null, loading: false });
        },
        (error: RpcError) => {
          if (current()) update({ error, loading: false });
        },
      )
      .finally(() => {
        if (!current()) return;
        reading = false;
        if (readAgain) ask();
      });
  };

  const read = () => {
    // A read asked for while one is in flight is not dropped: the answer in
    // flight was computed before the event that asked, so it cannot settle
    // it.
    if (reading) readAgain = true;
    else ask();
  };

  /**
   * The server left events out for this window, over a connection that
   * works. The read in flight, if there is one, is waited for, and another
   * follows it: to a window that cannot keep up the server says this again at
   * nearly every event, and one that began anew each time would be shown
   * nothing, and be one more thing the engine has to keep up with.
   */
  const leftOut = () => {
    stream.detach();
    behind = true;
    read();
  };

  /**
   * The event stream was gone, and is back. The read in flight, if there is
   * one, is given up rather than waited for: it was asked over a connection
   * that has died since, and may not be answered for minutes.
   */
  const reconnected = () => {
    stream.detach();
    ask();
  };

  // Subscribe before the read, so nothing that happens while it is in flight
  // is lost.
  const stops = [
    subscribe<AiEventEnvelope>('ai.event', ({ payload }) => {
      if (payload.chat_id !== chatId) return;
      lastHeard = Date.now();
      stream.receive(payload);
      update({});
      // A turn that has just ended, or an event we were not there for, is
      // only settled by reading the chat back.
      if (payload.event.type === 'done' || state.snapshot.gap) read();
    }),
    // A message was stored, or the chat was renamed or deleted elsewhere.
    subscribe<{ id: string }>('ai.chats.changed', ({ payload }) => {
      if (payload.id === chatId) read();
    }),
    // The server drops events for a window that has fallen too far behind,
    // and says so on the same socket, which stays open: nothing reconnects.
    // The numbers show the hole once another event of this chat arrives. When
    // the end of a turn was the last there was to hear, none ever does.
    subscribe('events.lagged', leftOut),
    // The stream can drop and come back without a single event arriving (a
    // turn that ended while the socket was down). Taken from the store, not
    // from a render: what comes down the new socket must find the window
    // already knowing that it was not listening.
    useConnection.subscribe((connection, previous) => {
      if (connection.state === 'online' && previous.state !== 'online') reconnected();
    }),
  ];

  /*
   * What no event announces is found by asking. While a turn is running, by
   * the backend's word or by its events, or the numbers say that something is
   * missing, and nothing is arriving, read the chat again. Nothing else
   * repeats a read that failed, and the question a turn is waiting on is not
   * on the screen before the chat has been read.
   *
   * The same goes for a message the backend has taken until a read asked
   * after that is answered. `ai.send` has a connection of its own, and its
   * answer can be the only sign of the turn there is: a socket that died
   * without a word (a laptop that changed networks) passes for a quiet one
   * for a minute or two.
   */
  const watchdog = setInterval(() => {
    if (reading || Date.now() - lastHeard < QUIET_MS) return;
    if (state.view?.chat.pending_turn || stream.answering || state.snapshot.gap || answered < due) read();
  }, 1_000);

  ask();

  return {
    reload: read,
    sent(turnId, text) {
      lastHeard = Date.now();
      due = asked + 1;
      stream.sent(turnId, text);
      update({});
    },
    stop() {
      live = false;
      clearInterval(watchdog);
      for (const stop of stops) stop();
    },
  };
}

export interface LiveChat extends ChatState {
  /** Read the chat again (what Retry does). */
  reload: () => void;
  /**
   * Tell the transcript that `ai.send` was accepted for a chat. The chat is
   * named because the call takes a while, and the window may be showing
   * another one by the time it is answered.
   */
  sent: (chatId: string, turnId: string, text: string) => void;
}

/** The chat `chatId`, live. */
export function useLiveChat(chatId: string | null): LiveChat {
  const [shown, setShown] = useState<{ chatId: string | null; state: ChatState }>({ chatId: null, state: NO_CHAT });
  const following = useRef<{ chatId: string; chat: Following } | null>(null);

  useEffect(() => {
    if (!chatId) return;
    const chat = followChat(chatId, (state) => setShown({ chatId, state }));
    following.current = { chatId, chat };
    return () => {
      following.current = null;
      chat.stop();
    };
  }, [chatId]);

  // Until the chat just chosen has something to show, not a frame of the one
  // before it: an approval card would send its answer to the wrong chat.
  const state = shown.chatId === chatId ? shown.state : chatId ? UNREAD : NO_CHAT;
  return {
    ...state,
    reload: () => following.current?.chat.reload(),
    sent: (id, turnId, text) => {
      if (following.current?.chatId === id) following.current.chat.sent(turnId, text);
    },
  };
}
