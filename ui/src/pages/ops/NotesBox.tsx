/**
 * The part of a handover a person writes, with the name under it.
 *
 * The assistant can offer another wording of it. It is given these words and
 * nothing else of the shift, and what it answers is a proposal beside them
 * until somebody takes it.
 */

import { Sparkles, Wand2 } from 'lucide-react';
import type { ReactNode, Ref } from 'react';
import { useHasMethod } from '@/api/hooks';
import { Button } from '@/design/Button';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Panel } from '@/design/Panel';
import { Textarea } from '@/design/Textarea';
import { toast } from '@/design/Toast';
import { useTidyNotes } from './data';
import styles from './Handover.module.css';

export interface NotesBoxProps {
  notes: string;
  onNotes: (notes: string) => void;
  author: string;
  onAuthor: (author: string) => void;
  /** Whose name it is that is asked for. */
  authorLabel: string;
  authorHint: string;
  /** Pressed to save without a name. */
  authorMissing: boolean;
  authorRef: Ref<HTMLInputElement>;
  /** The shift the words are about, for the assistant. */
  period: { since: number; until: number };
  /** While they are on their way nothing more is typed: it would not arrive. */
  sending: boolean;
  /** Where the words are meanwhile. */
  children?: ReactNode;
}

export function NotesBox({
  notes,
  onNotes,
  author,
  onAuthor,
  authorLabel,
  authorHint,
  authorMissing,
  authorRef,
  period,
  sending,
  children,
}: NotesBoxProps) {
  const tidy = useTidyNotes();
  // "Tidy my notes" only exists where there is an assistant to ask.
  const hasAssistant = useHasMethod('ai.send') === true;
  const proposed = tidy.text !== '' || tidy.running || tidy.error !== null;

  return (
    <>
      <Panel
        title="Notes for the next shift"
        actions={
          hasAssistant ? (
            <Button
              size="sm"
              variant="ai"
              icon={Wand2}
              loading={tidy.running}
              disabled={notes.trim() === ''}
              onClick={() => tidy.ask({ notes, period })}
            >
              Tidy my notes
            </Button>
          ) : undefined
        }
      >
        <div className={styles.notes}>
          <Textarea
            aria-label="Notes for the next shift"
            rows={8}
            value={notes}
            readOnly={sending}
            placeholder="What the next shift needs to know and the sheet does not say."
            onChange={(event) => onNotes(event.target.value)}
          />
          {children}
          <Field
            label={authorLabel}
            hint={authorHint}
            error={authorMissing ? 'A handover belongs to somebody. Say who.' : undefined}
          >
            <Input
              ref={authorRef}
              size="sm"
              value={author}
              placeholder="Sara"
              onChange={(event) => onAuthor(event.target.value)}
            />
          </Field>
        </div>
      </Panel>
      {proposed && (
        <Proposal
          text={tidy.text}
          running={tidy.running}
          error={tidy.error}
          onDiscard={tidy.discard}
          onUse={() => {
            const mine = notes;
            onNotes(tidy.text.trim());
            tidy.discard();
            toast.success('The tidied wording replaced your notes', {
              action: { label: 'Undo', onSelect: () => onNotes(mine) },
            });
          }}
        />
      )}
    </>
  );
}

/**
 * Said in place of "kept in this browser" when it is not: a private window or
 * a full disk. Whoever knows it saves before looking at something else.
 */
export function NotKept() {
  return (
    <p className={styles.forgotten} role="status">
      This browser does not keep what you write: its storage is full or switched off. Save it before
      you leave this page.
    </p>
  );
}

/** The assistant's proposal: tinted `--ai`, and not used until a person says so. */
function Proposal({
  text,
  running,
  error,
  onUse,
  onDiscard,
}: {
  text: string;
  running: boolean;
  error: unknown;
  onUse: () => void;
  onDiscard: () => void;
}) {
  const message = error instanceof Error ? error.message : typeof error === 'string' ? error : null;
  return (
    <Panel
      title="The assistant’s wording"
      actions={
        <>
          <Button size="sm" variant="ghost" onClick={onDiscard}>
            Discard
          </Button>
          <Button
            size="sm"
            variant="ai"
            icon={Sparkles}
            disabled={running || text.trim() === ''}
            onClick={onUse}
          >
            Use this
          </Button>
        </>
      }
    >
      <div className={styles.proposal}>
        {message !== null ? (
          <p className={styles.failed} role="alert">
            {message}
          </p>
        ) : (
          <>
            <p className={styles.proposalNote}>
              A proposal. It was given your words only, never the sheet, and nothing it writes
              can become a figure.
            </p>
            <pre className={styles.proposalText}>{text || (running ? 'Thinking…' : '')}</pre>
          </>
        )}
      </div>
    </Panel>
  );
}
