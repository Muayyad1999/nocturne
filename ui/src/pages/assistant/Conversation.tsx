import { Sparkles, X, Zap } from 'lucide-react';
import { useEffect, useState } from 'react';
import { rpc } from '@/api/client';
import { failedTitle, RpcError } from '@/api/errors';
import { useRpc } from '@/api/hooks';
import type { AiCancelled, AiPreset, AiTurnStarted, ProviderEntry } from '@/api/types/ai';
import { DockComposer, DockTranscript } from '@/app/AssistantDock';
import { openVaultGate, useGate } from '@/app/VaultGate';
import { Badge } from '@/design/Badge';
import { ErrorState } from '@/design/ErrorState';
import { Icon } from '@/design/Icon';
import { Skeleton } from '@/design/Skeleton';
import { toast } from '@/design/Toast';
import { ApprovalCard } from './ApprovalCard';
import { useLiveChat } from './chat';
import { clearContext, dismissContext, relevantPresets, useScreenContext } from './context';
import { SetupCard, type SetupCardProps } from './SetupCard';
import { isAnswering } from './stream';
import { Transcript } from './Transcript';
import type { ChatBootstrap } from './useChats';
import { useAiStatus } from './useChats';
import styles from './Assistant.module.css';

export interface ConversationProps {
  bootstrap: ChatBootstrap;
  /** Opens the provider editor. The dock sends the user to `/assistant`. */
  onAddProvider: SetupCardProps['onAdd'];
  /** `dock` is 320–640px wide and shows less around the conversation. */
  variant: 'dock' | 'page';
}

const BEHIND_THE_VAULT =
  'Your message was not sent. The assistant hides the passwords Nocturne knows from the model, and cannot while the vault is locked.';

/**
 * The conversation itself: the transcript, the approvals it is waiting on and
 * the composer. The dock and the full screen render the same component, so
 * what a person learns in one is true in the other.
 */
export function Conversation({ bootstrap, onAddProvider, variant }: ConversationProps) {
  const { chatId, starting, unavailable } = bootstrap;
  const status = useAiStatus();
  const chat = useLiveChat(chatId);
  const presets = useRpc<AiPreset[]>('ai.presets');
  const providers = useRpc<ProviderEntry[]>('ai.providers.list', undefined, {
    invalidateOn: ['ai.providers.changed'],
  });
  const { context, chips } = useScreenContext();
  const [sending, setSending] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);

  // The composer is deliberately not remounted when the chat changes — a
  // half-typed message must survive the list refreshing underneath it — so
  // what belonged to the old conversation is cleared by hand.
  useEffect(() => {
    setRefused(null);
    setSending(false);
  }, [chatId]);
  useEffect(() => {
    if (starting) setSending(false);
  }, [starting]);

  // While the vault is locked the engine takes no message (`vault_locked`).
  // Said here before it is asked, with the question that settles it.
  const locked = useGate() !== null;
  useEffect(() => {
    if (!locked) setRefused(null);
  }, [locked]);

  const configured = status.data?.configured ?? false;
  // An answer that is still being written in the old conversation holds back
  // nothing that is meant for the new one: Enter right after *New chat* would
  // do nothing, and say nothing.
  const answering = !starting && isAnswering(chat.snapshot, chat.view?.chat.pending_turn);
  const provider = providers.data?.find((entry) => entry.id === chat.view?.chat.provider_id);

  const send = (text: string): false | Promise<boolean> => {
    // Known to have no model. While that is not known yet, the message is
    // sent like any other: kept in the field it would be there to be sent
    // once more, though the engine has it.
    if (status.data && !configured) {
      // The composer explains itself rather than failing: the words are the
      // backend's own, and what was typed stays in the field.
      setRefused(unavailable?.message ?? null);
      void bootstrap
        .ensureChat()
        .then((id) => startTurn(id, text))
        .catch((failure: unknown) => {
          if (failure instanceof RpcError) setRefused(failure.message);
        });
      return false;
    }
    if (locked) {
      setRefused(BEHIND_THE_VAULT);
      openVaultGate();
      return false;
    }
    setSending(true);
    return bootstrap
      .ensureChat()
      .then((id) => startTurn(id, text))
      .then(
        () => true,
        (failure: unknown) => {
          if (failure instanceof RpcError) {
            if (failure.code === 'unavailable') setRefused(failure.message);
            else toast.error(failedTitle('That message was not sent', failure), { description: failure.message });
          }
          return false;
        },
      )
      .finally(() => setSending(false));
  };

  const startTurn = async (id: string, text: string) => {
    const started = await rpc<AiTurnStarted>('ai.send', { chat_id: id, text, context });
    chat.sent(id, started.turn_id, text);
    clearContext();
    setRefused(null);
  };

  const stop = () => {
    if (!chatId) return;
    void rpc<AiCancelled>('ai.cancel', { chat_id: chatId }).catch((failure: RpcError) => {
      toast.error(failedTitle('The assistant could not be stopped', failure), { description: failure.message });
    });
  };

  const quick = relevantPresets(presets.data ?? [], context);

  const body = () => {
    if (!configured && !chatId) {
      return <SetupCard sentence={unavailable?.message} onAdd={onAddProvider} />;
    }
    if (bootstrap.error) {
      return (
        <ErrorState
          size="compact"
          title="The assistant could not be reached"
          error={bootstrap.error}
          onRetry={() => void bootstrap.newChat()}
        />
      );
    }
    // Only when there is nothing to show. A conversation that was read keeps
    // its place while it is read again: the turn goes on whether or not that
    // read is answered, and the question it is waiting on is in here.
    if (chat.error && !chat.view) {
      return (
        <ErrorState
          size="compact"
          title="This conversation could not be read"
          error={chat.error}
          onRetry={chat.reload}
        />
      );
    }
    if (chat.loading || bootstrap.loading) {
      return (
        <div className={styles.loading} aria-busy="true" aria-label="Loading the conversation">
          <Skeleton width="40%" />
          <Skeleton width="85%" height={48} shape="block" />
          <Skeleton width="60%" />
        </div>
      );
    }
    const { messages, pendingUser, live } = chat.snapshot;
    if (messages.length === 0 && !pendingUser && !live) {
      return (
        <div className={styles.welcome}>
          <span className={styles.setupIcon}>
            <Icon icon={Sparkles} size={18} />
          </span>
          <h2 className={styles.welcomeTitle}>Ask about your network</h2>
          <p className={styles.setupText}>
            It reads the inventory, the devices, the configurations, monitoring and the logs, and
            shows you every step it took. It can draft a change; applying one is still your
            decision.
          </p>
          {refused && <p className={styles.refused}>{refused}</p>}
        </div>
      );
    }
    return (
      <Transcript
        messages={messages}
        pendingUser={pendingUser}
        live={live}
        footer={
          <>
            {chat.error && (
              <ErrorState
                size="compact"
                title="This conversation could not be read again"
                error={chat.error}
                onRetry={chat.reload}
              />
            )}
            {chatId &&
              (live?.approvals ?? []).map((approval) => (
                <ApprovalCard key={approval.call_id} chatId={chatId} approval={approval} />
              ))}
            {refused && <p className={styles.refused}>{refused}</p>}
          </>
        }
      />
    );
  };

  return (
    <>
      <DockTranscript waiting={(chat.snapshot.live?.approvals.length ?? 0) > 0}>{body()}</DockTranscript>
      <DockComposer
        onSubmit={send}
        pending={sending || answering}
        onStop={answering ? stop : undefined}
        placeholder={
          configured ? 'Ask about your network' : 'Ask anything — you will need a model first'
        }
        above={
          <div className={styles.above}>
            {chips.length > 0 && (
              <div className={styles.chips}>
                {chips.map((chip) => (
                  <span key={chip.id} className={styles.chip}>
                    {chip.label}
                    {chip.detail && <span className={styles.chipDetail}>{chip.detail}</span>}
                    <button
                      type="button"
                      aria-label={`Remove ${chip.label}`}
                      onClick={() => dismissContext(chip.id)}
                    >
                      <Icon icon={X} size={11} />
                    </button>
                  </span>
                ))}
              </div>
            )}
            {quick.length > 0 && chat.snapshot.messages.length === 0 && !answering && (
              <div className={styles.quick}>
                {quick.slice(0, variant === 'dock' ? 3 : 6).map((preset) => (
                  <button
                    key={preset.id}
                    type="button"
                    className={styles.quickAction}
                    title={preset.description}
                    onClick={() => send(preset.prompt)}
                  >
                    <Icon icon={Zap} size={11} />
                    {preset.title}
                  </button>
                ))}
              </div>
            )}
          </div>
        }
        hint={
          provider ? (
            <>
              <Badge tone="ai">{provider.model}</Badge>
              <span>
                {variant === 'dock'
                  ? provider.name
                  : `${provider.name} · Enter sends, Shift+Enter for a new line${
                      status.data?.redaction
                        ? ' · secrets in what it reads are hidden from the model, what you type is not'
                        : ''
                    }`}
              </span>
            </>
          ) : undefined
        }
      />
    </>
  );
}
