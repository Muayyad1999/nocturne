/**
 * The chat list, and getting hold of a chat to talk in.
 *
 * The dock opens the most recent conversation; an empty installation needs one
 * made. That one `ai.chats.create` is also how the UI learns the backend's own
 * sentence about having no model: `create` asks for the default provider
 * first, so with nothing configured it answers `unavailable` with the three
 * ways to add one — and creates nothing. No probe, no invented copy.
 */

import { useEffect, useRef, useState } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import { rpc } from '@/api/client';
import { RpcError } from '@/api/errors';
import { invalidateMethods, useEvent, useRpc } from '@/api/hooks';
import type { AiStatus, Chat } from '@/api/types/ai';
import { useCurrentChat } from './chat';

export function useChats() {
  return useRpc<Chat[]>('ai.chats.list', undefined, { invalidateOn: ['ai.chats.changed'] });
}

export function useAiStatus() {
  return useRpc<AiStatus>('ai.status', undefined, { invalidateOn: ['ai.providers.changed'] });
}

export interface ChatBootstrap {
  chatId: string | null;
  chats: Chat[];
  loading: boolean;
  /** Why there is no chat: the backend's own words when no model is set up. */
  unavailable: RpcError | null;
  /** Any other failure of the list or the create. */
  error: RpcError | null;
  /**
   * A fresh conversation was asked for and is being made. The one on the
   * screen is the old one still, and the next message is not for it.
   */
  starting: boolean;
  /** Starts a fresh conversation and selects it. */
  newChat: () => Promise<void>;
  /** Makes sure there is a chat to send into, creating one if need be. */
  ensureChat: () => Promise<string>;
  select: (id: string) => void;
}

/**
 * The conversation being made, if one is. One for all windows and not one
 * each: the dock and the screen show the same conversation, and both find
 * the list empty at the same moment.
 */
let creating: Promise<string> | null = null;

/** Keeps a chat selected, creating the first one when there is none. */
export function useChatBootstrap(): ChatBootstrap {
  const queryClient = useQueryClient();
  const chats = useChats();
  const chatId = useCurrentChat((state) => state.chatId);
  const setChatId = useCurrentChat((state) => state.setChatId);
  const starting = useCurrentChat((state) => state.starting);
  const [unavailable, setUnavailable] = useState<RpcError | null>(null);
  const [error, setError] = useState<RpcError | null>(null);
  // One automatic create per reason to try: a provider appearing is a new one.
  const tried = useRef<string>('');
  // The open conversation, once the list had it.
  const listed = useRef<string | null>(null);

  /**
   * Single-flight. The first message of a session can ask for a chat from two
   * places at once — the effect below that opens one when the list is empty,
   * and the composer when Enter is pressed before that has answered — and two
   * chats would mean the answer arriving in the one nobody is looking at.
   */
  const create = (fromChatId?: string): Promise<string> => {
    if (creating) return creating;
    const started = rpc<Chat>('ai.chats.create', fromChatId ? { from_chat_id: fromChatId } : {})
      .then(async (chat) => {
        await invalidateMethods(queryClient, ['ai.chats.']);
        setChatId(chat.id);
        setUnavailable(null);
        setError(null);
        return chat.id;
      })
      .finally(() => {
        creating = null;
      });
    creating = started;
    return started;
  };

  const known = chats.data;
  useEffect(() => {
    if (!known) return;
    if (chatId && known.some((chat) => chat.id === chatId)) {
      listed.current = chatId;
      // There is one to talk in, whichever window got hold of it. What went
      // wrong before would otherwise stand in front of it in this one.
      setError(null);
      return;
    }
    const newest = known[0];
    if (newest) {
      setChatId(newest.id);
      return;
    }
    // The only one there was has been deleted: a reason of its own to make
    // another, and none to go on showing what is gone. One the list has not
    // had yet is another matter: it was made a moment ago.
    if (chatId && chatId === listed.current) {
      setChatId(null);
      tried.current = '';
    }
    if (tried.current === 'empty') return;
    tried.current = 'empty';
    void create().catch((failure: RpcError) => {
      if (failure.code === 'unavailable') setUnavailable(failure);
      else setError(failure);
    });
    // `create` and `setChatId` are stable enough for this: the effect only
    // needs to run when the list or the selection changes.
  }, [known, chatId]);

  // A provider was added: creating a chat is worth trying again.
  useEvent('ai.providers.changed', () => {
    tried.current = '';
    setUnavailable(null);
  });

  return {
    chatId,
    chats: known ?? [],
    starting,
    loading: chats.isPending,
    unavailable,
    error: error ?? (chats.error as RpcError | null),
    newChat: async () => {
      useCurrentChat.setState({ starting: true });
      try {
        await create();
      } catch (failure) {
        if (failure instanceof RpcError && failure.code === 'unavailable') setUnavailable(failure);
        else if (failure instanceof RpcError) setError(failure);
      } finally {
        useCurrentChat.setState({ starting: false });
      }
    },
    // A message belongs in the conversation that is being made, if one is:
    // pressing Enter right after *New chat* must not put it in the old one.
    // Otherwise the store, never the closure, says which chat is current.
    ensureChat: async () =>
      creating ?? useCurrentChat.getState().chatId ?? (await create()),
    select: (id) => setChatId(id),
  };
}
