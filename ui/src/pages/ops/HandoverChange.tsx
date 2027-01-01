/**
 * Changing a handover that is saved already: its words, and its hours.
 *
 * It stays its writer's. Somebody else can add what they forgot, and the
 * handover says who did. What happened that night is not made again unless
 * the hours change, because the records have moved on since and the sheet is
 * what was handed over.
 *
 * It is saved with the state it was opened in. When somebody has changed it
 * meanwhile the engine says so and nothing is stored; both texts are then on
 * the page, and the next save goes over what was just read, not over what
 * nobody has seen.
 */

import { Clock3, CornerDownLeft, Save, X } from 'lucide-react';
import { useRef, useState } from 'react';
import { useNavigate } from 'react-router';
import type { SavedHandover } from '@/api/types/ops';
import { Button } from '@/design/Button';
import { ErrorState } from '@/design/ErrorState';
import { Input } from '@/design/Input';
import { Panel } from '@/design/Panel';
import { toast } from '@/design/Toast';
import { Toolbar, ToolbarSpacer } from '@/design/Toolbar';
import { useAuthor } from './author';
import { handoverInConflict, useSaveHandover, useSavedHandover } from './data';
import styles from './Handover.module.css';
import { HandoverSheet } from './HandoverSheet';
import { SheetSkeleton } from './HandoverWriter';
import { useKept } from './kept';
import { dayAndClock, span, toLocalInput } from './moments';
import { NotKept, NotesBox } from './NotesBox';
import opsStyles from './Ops.module.css';
import { titleOf } from './shift';

export function HandoverChange({ id, onDone }: { id: string; onDone: () => void }) {
  const saved = useSavedHandover(id);
  // The form begins with what is stored now, which is not what an earlier look
  // left in the cache, and is not moved by what is stored later: that is what
  // `seen_at` is there to find out.
  const [opened, setOpened] = useState<SavedHandover | null>(null);
  if (opened === null && saved.isSuccess && !saved.isFetching) setOpened(saved.data);

  if (opened !== null) return <Form opened={opened} onDone={onDone} />;
  if (saved.isError) {
    return (
      <ErrorState
        title="The handover could not be read"
        error={saved.error}
        onRetry={() => void saved.refetch()}
      />
    );
  }
  return <SheetSkeleton />;
}

/** What this browser keeps of a change, with the state it was made on. */
interface Changing {
  notes: string;
  seen_at: number;
  /**
   * The hours, only where this person moved them. The ones it was opened with
   * are not kept: a colleague may have moved them since, and hours nobody
   * here has touched must not go over theirs.
   */
  since: number | null;
  until: number | null;
}

function isChanging(value: unknown): value is Changing {
  if (typeof value !== 'object' || value === null) return false;
  const change = value as Record<string, unknown>;
  return (
    typeof change.notes === 'string' &&
    Number.isFinite(change.seen_at) &&
    ['since', 'until'].every((name) => change[name] === null || Number.isFinite(change[name]))
  );
}

function Form({ opened, onDone }: { opened: SavedHandover; onDone: () => void }) {
  const kept = useKept<Changing>(`ops.handover.change.${opened.id}`, isChanging, () => ({
    notes: opened.notes,
    seen_at: opened.updated_at,
    since: null,
    until: null,
  }));
  const navigate = useNavigate();
  const [author, setAuthor] = useAuthor();
  const [unsigned, setUnsigned] = useState(false);
  const [hours, setHours] = useState(false);
  const name = useRef<HTMLInputElement>(null);
  const save = useSaveHandover(() => kept.forget());
  // As it is now, from the engine's refusal: shown until it is dealt with.
  const theirs = handoverInConflict(save.error);

  const change = kept.value;
  const since = change.since ?? opened.period.since;
  const until = change.until ?? opened.period.until;
  const moved = since !== opened.period.since || until !== opened.period.until;
  const backwards = until <= since;
  const somebodyElse =
    opened.author !== '' &&
    author.trim() !== '' &&
    // As the engine compares them: a name is the same however it is typed.
    author.trim().toLowerCase() !== opened.author.trim().toLowerCase();

  const send = () => {
    if (save.isPending || backwards) return;
    if (author.trim() === '') {
      setUnsigned(true);
      name.current?.focus();
      return;
    }
    save.mutate(
      {
        id: opened.id,
        seen_at: change.seen_at,
        notes: change.notes,
        author: author.trim(),
        ...(moved ? { since, until } : {}),
      },
      {
        onSuccess: () => {
          toast.success('The change is saved');
          onDone();
        },
        onError: (error) => {
          // Both texts are on the page now. Whatever is saved next was
          // written by somebody who has seen the other one.
          const now = handoverInConflict(error);
          if (now) kept.keep((mine) => ({ ...mine, seen_at: now.updated_at }));
        },
      },
    );
  };

  return (
    <>
      <Toolbar>
        <h3 className={styles.title}>Changing the {titleOf(opened).replace(/^H/, 'h')}</h3>
        <ToolbarSpacer />
        <Button
          variant="ghost"
          icon={X}
          onClick={() => {
            const mine = change;
            kept.forget();
            onDone();
            if (mine.notes !== opened.notes || moved) {
              toast.info('It is left as it was', {
                action: {
                  label: 'Undo',
                  onSelect: () => {
                    kept.keep(mine);
                    void navigate(`/ops/handover?saved=${encodeURIComponent(opened.id)}&change=1`);
                  },
                },
              });
            }
          }}
        >
          Leave it as it was
        </Button>
        <Button
          variant="primary"
          icon={Save}
          loading={save.isPending}
          disabled={backwards}
          onClick={send}
        >
          Save the change
        </Button>
      </Toolbar>

      <p className={opsStyles.sentence}>
        {somebodyElse
          ? `It is ${opened.author}’s and stays ${opened.author}’s; it will say that ${author.trim()} changed it.`
          : 'What happened stays on it as it was handed over. Only your words change.'}
      </p>

      {save.isError && theirs === null && (
        <p className={styles.notArrived} role="alert">
          <b>The change is not saved.</b> {save.error.message} What you wrote is still here.
        </p>
      )}

      {theirs !== null && (
        <section className={styles.conflict} role="alert" data-testid="handover-conflict">
          <p className={styles.conflictHead}>
            <b>
              {theirs.changed_by ?? (theirs.author === '' ? 'Somebody' : theirs.author)} changed this
              handover {dayAndClock(theirs.updated_at)}, after you opened it.
            </b>{' '}
            Nothing of yours is saved yet. This is how it reads now:
          </p>
          <p className={styles.words}>{theirs.notes === '' ? '(no notes)' : theirs.notes}</p>
          {(moved ||
            theirs.period.since !== opened.period.since ||
            theirs.period.until !== opened.period.until) && (
            <p className={styles.quiet}>
              Its hours are {span(theirs.period.since, theirs.period.until)} now
              {moved ? '; yours go over them when you save.' : ', and stay so.'}
            </p>
          )}
          <div className={opsStyles.wrapRow}>
            <Button
              size="sm"
              icon={CornerDownLeft}
              disabled={theirs.notes === ''}
              onClick={() => {
                kept.keep((mine) => ({ ...mine, notes: together(theirs.notes, mine.notes) }));
                save.reset();
              }}
            >
              Put it before mine
            </Button>
            <Button
              size="sm"
              onClick={() => {
                const mine = change.notes;
                kept.keep((now) => ({ ...now, notes: theirs.notes }));
                save.reset();
                toast.info('Your wording is replaced', {
                  action: {
                    label: 'Undo',
                    onSelect: () => kept.keep((now) => ({ ...now, notes: mine })),
                  },
                });
              }}
            >
              Take it instead of mine
            </Button>
            <span className={styles.quiet}>or save yours over it, now that you have read it.</span>
          </div>
        </section>
      )}

      <div className={styles.desk}>
        <div className={styles.writing}>
          <NotesBox
            notes={change.notes}
            onNotes={(notes) => kept.keep((now) => ({ ...now, notes }))}
            author={author}
            onAuthor={(typed) => {
              setUnsigned(false);
              setAuthor(typed);
            }}
            authorLabel="Who changes it"
            authorHint="Stored with the handover when it is not its writer."
            authorMissing={unsigned && author.trim() === ''}
            authorRef={name}
            period={{ since, until }}
            sending={save.isPending}
          >
            {kept.refused ? (
              <NotKept />
            ) : (
              <p className={styles.quiet}>Kept in this browser until you save it.</p>
            )}
          </NotesBox>
          <Panel title="Its hours">
            <div className={styles.notes}>
              <p className={styles.quiet}>{span(since, until)}</p>
              {hours || moved ? (
                <>
                  <div className={opsStyles.wrapRow}>
                    <Hour
                      label="Shift start"
                      value={since}
                      onChange={(at) => kept.keep((now) => ({ ...now, since: at }))}
                    />
                    <Hour
                      label="Shift end"
                      value={until}
                      onChange={(at) => kept.keep((now) => ({ ...now, until: at }))}
                    />
                  </div>
                  <p className={backwards ? styles.failed : styles.quiet}>
                    {backwards
                      ? 'It ends before it begins. Its end has to be the later one.'
                      : 'With other hours the sheet is made again from the records as they are now.'}
                  </p>
                </>
              ) : (
                <Button size="sm" variant="ghost" icon={Clock3} onClick={() => setHours(true)}>
                  Change its hours…
                </Button>
              )}
            </div>
          </Panel>
        </div>
        <div className={styles.main}>
          <HandoverSheet sheet={opened.data.sheet} />
        </div>
      </div>
    </>
  );
}

function Hour({
  label,
  value,
  onChange,
}: {
  label: string;
  value: number;
  onChange: (at: number) => void;
}) {
  return (
    <Input
      size="sm"
      type="datetime-local"
      aria-label={label}
      className={opsStyles.when}
      value={toLocalInput(value)}
      onChange={(event) => {
        const at = new Date(event.target.value).getTime();
        if (Number.isFinite(at)) onChange(at);
      }}
    />
  );
}

/** Theirs and mine under one another, without saying twice what mine has already. */
function together(theirs: string, mine: string): string {
  if (mine.includes(theirs.trim())) return mine;
  return `${theirs.trimEnd()}\n\n${mine.trimStart()}`.trim();
}
