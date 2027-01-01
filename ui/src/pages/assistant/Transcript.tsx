import { Brain, ChevronRight, Info, OctagonExclamationPoint, Sparkles, User } from 'lucide-react';
import { useState, type ReactNode } from 'react';
import type { TokenUsage, UiMessage } from '@/api/types/ai';
import { Icon } from '@/design/Icon';
import { Spinner } from '@/design/Spinner';
import { formatCount } from '@/lib/format';
import type { LiveBlock, LiveTurn } from './stream';
import { AssistantText } from './Text';
import { ToolStep } from './ToolStep';
import styles from './Transcript.module.css';

function Thinking({ summary }: { summary: string }) {
  const [open, setOpen] = useState(false);
  return (
    <div className={styles.thinking} data-open={open || undefined}>
      <button
        type="button"
        className={styles.thinkingHeader}
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        <Icon icon={ChevronRight} size={13} className={styles.stepChevron} />
        <Icon icon={Brain} size={13} />
        Thinking
      </button>
      {open && <p className={styles.thinkingBody}>{summary}</p>}
    </div>
  );
}

function Notice({ children, tone = 'info' }: { children: ReactNode; tone?: 'info' | 'crit' }) {
  return (
    <p className={styles.notice} data-tone={tone}>
      <Icon icon={tone === 'crit' ? OctagonExclamationPoint : Info} size={13} />
      <span>{children}</span>
    </p>
  );
}

function Blocks({ blocks }: { blocks: readonly LiveBlock[] }) {
  // The second thought is the second thought, in the running answer and in
  // the stored one. Its place among all the blocks is not the same in both:
  // the engine leaves out a text of nothing but line breaks, and there is no
  // mark in there for what this window missed.
  const count = new Map<string, number>();
  return (
    <>
      {blocks.map((block) => {
        const nth = (count.get(block.type) ?? 0) + 1;
        count.set(block.type, nth);
        const key = `${block.type} ${nth}`;
        switch (block.type) {
          case 'text':
            return <AssistantText key={key} text={block.text} />;
          case 'thinking':
            return <Thinking key={key} summary={block.summary} />;
          case 'tool':
            return <ToolStep key={block.call_id} block={block} />;
          case 'notice':
            return <Notice key={key}>{block.text}</Notice>;
          case 'missed':
            return (
              <Notice key={key}>
                Some of this answer did not reach this window. The engine has all of it, and it
                appears here when the turn ends.
              </Notice>
            );
          case 'error':
            return (
              <Notice key={key} tone="crit">
                {block.message} ({block.code})
              </Notice>
            );
        }
      })}
    </>
  );
}

function Usage({ usage }: { usage: TokenUsage }) {
  // A turn that has not reported any tokens yet has nothing to say here.
  if (usage.input_tokens + usage.output_tokens === 0) return null;
  return (
    <p className={styles.usage}>
      {formatCount(usage.input_tokens)} in · {formatCount(usage.output_tokens)} out
    </p>
  );
}

function Turn({
  role,
  children,
  usage,
}: {
  role: 'user' | 'assistant';
  children: ReactNode;
  usage?: TokenUsage | null;
}) {
  return (
    <article className={styles.turn} data-role={role}>
      <span className={styles.avatar} aria-hidden="true">
        <Icon icon={role === 'user' ? User : Sparkles} size={13} />
      </span>
      <div className={styles.body}>
        <h3 className="visually-hidden">{role === 'user' ? 'You' : 'The assistant'}</h3>
        {children}
        {usage && <Usage usage={usage} />}
      </div>
    </article>
  );
}

/**
 * An answer, running or stored. One component for both: when the stored one
 * takes the running one's place, React keeps what is in it only if it finds
 * the same parts in the same places.
 */
function Answer({
  blocks,
  usage,
  partial = false,
  working = false,
}: {
  blocks: readonly LiveBlock[];
  usage?: TokenUsage | null;
  partial?: boolean;
  working?: boolean;
}) {
  return (
    <Turn role="assistant" usage={usage}>
      {partial && (
        <Notice>
          This answer was already being written when this window attached. What came before is
          with the engine and appears here when the turn ends.
        </Notice>
      )}
      <Blocks blocks={blocks} />
      {working && (
        <p className={styles.working}>
          <Spinner size={13} label={null} />
          Working
        </p>
      )}
    </Turn>
  );
}

export interface TranscriptProps {
  messages: readonly UiMessage[];
  pendingUser: { turn_id: string; text: string } | null;
  live: LiveTurn | null;
  /** Shown under the live turn: the approval cards, the stop button. */
  footer?: ReactNode;
}

/**
 * The conversation: what was said, what the assistant thought, and every tool
 * call as a step that opens.
 *
 * The stored messages come from `ai.chats.get`; the live turn is built from
 * the event stream and is thrown away the moment the stored copy of it
 * arrives, so nothing is ever shown twice. To the reader the two are one
 * answer: they have one key, and so do the blocks in them, or a step that
 * somebody has just opened would close, and lose the focus, at the moment the
 * answer is finished.
 */
export function Transcript({ messages, pendingUser, live, footer }: TranscriptProps) {
  const used = new Set<string>();
  // One message a turn and role is what the engine writes, not what it
  // promises: another one goes by its own id.
  const keyOf = (role: string, turn: string, otherwise: string) => {
    const key = used.has(`${role} ${turn}`) ? otherwise : `${role} ${turn}`;
    used.add(key);
    return key;
  };
  // One list, because React looks for a key only in the list it was in.
  const turns = messages.map((message) => {
    const key = keyOf(message.role, message.turn_id, message.id);
    return message.role === 'user' ? (
      <Turn key={key} role="user" usage={message.usage}>
        <UserText blocks={message.blocks} />
      </Turn>
    ) : (
      <Answer key={key} blocks={message.blocks} usage={message.usage} />
    );
  });
  if (pendingUser) {
    turns.push(
      <Turn key={keyOf('user', pendingUser.turn_id, 'pending')} role="user">
        <p className={styles.userText}>{pendingUser.text}</p>
      </Turn>,
    );
  }
  if (live) {
    turns.push(
      <Answer
        key={keyOf('assistant', live.turn_id, 'live')}
        blocks={live.blocks}
        usage={live.usage}
        partial={live.partial}
        working={live.running && live.approvals.length === 0}
      />,
    );
  }
  return (
    <div className={styles.transcript}>
      {turns}
      {footer}
    </div>
  );
}

function UserText({ blocks }: { blocks: UiMessage['blocks'] }) {
  return (
    <>
      {blocks.map((block, index) =>
        block.type === 'text' ? (
          <p key={`${index}-text`} className={styles.userText}>
            {block.text}
          </p>
        ) : block.type === 'notice' ? (
          <Notice key={`${index}-notice`}>{block.text}</Notice>
        ) : null,
      )}
    </>
  );
}
