/**
 * One line for the shift log: typed, Enter, written down.
 *
 * It is used where somebody has a telephone in the other hand, so it is one
 * field and a key; whom they called, when it was and what it is about are
 * there for whoever has a second. What is typed stays in this browser until
 * the engine has it: the field empties when the answer comes, not when Enter
 * is pressed.
 */

import { PenLine, Phone, X } from 'lucide-react';
import { useRef, useState, type FormEvent, type ReactNode, type Ref } from 'react';
import type { LogLine } from '@/api/types/ops';
import { Button } from '@/design/Button';
import { Icon } from '@/design/Icon';
import { Input } from '@/design/Input';
import { useMergedRefs } from '@/lib/refs';
import { useAuthor } from './author';
import { useAddLogLine } from './data';
import { useKept } from './kept';
import styles from './ShiftLog.module.css';
import { freshLine, isTyped, lineToSend, type About } from './logLine';

/** The engine's own limit (`shiftlog.rs`). */
const MAX_CHARS = 2_000;

export interface LogComposerProps {
  /** What the line is about, by id. */
  about?: About;
  /** The same for a person, with a way to say that it is not. */
  aboutLabel?: ReactNode;
  onNotAbout?: () => void;
  /** The engine has it. */
  onWritten?: (line: LogLine) => void;
  /** Reaches the field, for whoever opens this with a key. */
  ref?: Ref<HTMLInputElement>;
  autoFocus?: boolean;
}

export function LogComposer({
  about = {},
  aboutLabel,
  onNotAbout,
  onWritten,
  ref,
  autoFocus = false,
}: LogComposerProps) {
  const typed = useKept('ops.log.line', isTyped, freshLine);
  const [author, setAuthor] = useAuthor();
  const [missing, setMissing] = useState<'words' | 'time' | 'author' | null>(null);
  // Asked for once. After that the name stands beside the button, and a
  // press on it changes it: at six the next person sits at this keyboard.
  const [naming, setNaming] = useState(author === '');
  const text = useRef<HTMLInputElement>(null);
  const name = useRef<HTMLInputElement>(null);
  const time = useRef<HTMLInputElement>(null);
  const field = useMergedRefs(text, ref);

  const add = useAddLogLine((stored) => {
    typed.forget();
    setNaming(false);
    onWritten?.(stored);
  });
  const line = typed.value;
  const calling = line.called !== null;

  const write = (event: FormEvent) => {
    event.preventDefault();
    if (add.isPending) return;
    const ready = lineToSend(line, author, about, Date.now());
    if ('missing' in ready) {
      setMissing(ready.missing);
      if (ready.missing === 'author') setNaming(true);
      const where = { words: text, time, author: name }[ready.missing];
      // The name's field may only be there after this render.
      requestAnimationFrame(() => where.current?.focus());
      return;
    }
    setMissing(null);
    add.mutate(ready.send, { onSuccess: () => text.current?.focus() });
  };

  const change = (part: Partial<typeof line>) => {
    setMissing(null);
    typed.keep({ ...line, ...part });
  };

  return (
    <form className={styles.composer} onSubmit={write} aria-label="Write a line in the shift log">
      {aboutLabel !== undefined && (
        <p className={styles.about}>
          About {aboutLabel}
          {onNotAbout && (
            <button
              type="button"
              className={styles.notAbout}
              aria-label="It is not about that"
              title="It is not about that"
              onClick={onNotAbout}
            >
              <Icon icon={X} size={12} />
            </button>
          )}
        </p>
      )}
      {calling && (
        <Input
          size="sm"
          aria-label="Whom did you call?"
          placeholder="whom: CampusFibre, the guard at gate 2"
          value={line.called ?? ''}
          readOnly={add.isPending}
          onChange={(event) => change({ called: event.target.value })}
        />
      )}
      <Input
        ref={field}
        // The dialog this may stand in puts the focus here.
        data-autofocus={autoFocus || undefined}
        aria-label={calling ? 'What did they say?' : 'What happened?'}
        placeholder={calling ? 'what they said' : 'What happened, or what somebody said'}
        maxLength={MAX_CHARS}
        value={line.text}
        readOnly={add.isPending}
        invalid={missing === 'words'}
        onChange={(event) => change({ text: event.target.value })}
      />
      <div className={styles.composerRow}>
        <Button
          size="sm"
          variant="ghost"
          icon={Phone}
          aria-pressed={calling}
          onClick={() => change({ called: calling ? null : '' })}
        >
          I called…
        </Button>
        <label className={styles.time}>
          at
          <input
            ref={time}
            type="time"
            className={styles.timeField}
            aria-label="When it happened; empty is now"
            title="When it happened. Empty is now, and a time that is still to come today is yesterday's."
            aria-invalid={missing === 'time' || undefined}
            value={line.time}
            readOnly={add.isPending}
            onChange={(event) => change({ time: event.target.value })}
          />
          {line.time === '' && <span className={styles.now}>now</span>}
        </label>
        <div className={styles.sign}>
          {naming ? (
            <Input
              ref={name}
              size="sm"
              className={styles.name}
              aria-label="Your name"
              placeholder="your name"
              value={author}
              invalid={missing === 'author'}
              onChange={(event) => {
                setMissing(null);
                setAuthor(event.target.value);
              }}
            />
          ) : (
            <button
              type="button"
              className={styles.as}
              title="It is stored with this name. Press to change it."
              onClick={() => {
                setNaming(true);
                requestAnimationFrame(() => name.current?.focus());
              }}
            >
              as {author}
            </button>
          )}
          <Button size="sm" type="submit" icon={PenLine} loading={add.isPending}>
            Write it down
          </Button>
        </div>
      </div>
      {missing !== null && (
        <p className={styles.failed} role="alert">
          {
            {
              words: 'Say what happened, or whom you called.',
              time: 'That is not a time of day.',
              author: 'Say who is writing. This browser remembers it.',
            }[missing]
          }
        </p>
      )}
      {add.isError && (
        <p className={styles.failed} role="alert">
          It was not written down: {add.error.message} Your line is still here.
        </p>
      )}
    </form>
  );
}
