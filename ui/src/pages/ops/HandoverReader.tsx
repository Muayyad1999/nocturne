/**
 * A saved handover, read as it was that night: who wrote it, from when to
 * when, their words, and the sheet of what happened.
 *
 * Reading it changes nothing. Whoever takes over says so with their name;
 * whoever has something to add writes a handover of their own from its end
 * on. Changing one is in the menu, for the hand that wrote it.
 */

import {
  ArrowRight,
  Check,
  FileDown,
  MoreHorizontal,
  PenLine,
  Trash2,
  Undo2,
} from 'lucide-react';
import { useRef, useState, type FormEvent } from 'react';
import { useNavigate } from 'react-router';
import type { SavedHandover } from '@/api/types/ops';
import { Button, IconButton } from '@/design/Button';
import { confirm } from '@/design/Dialog';
import { DropdownMenu } from '@/design/DropdownMenu';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Input } from '@/design/Input';
import { Panel } from '@/design/Panel';
import { toast } from '@/design/Toast';
import { Toolbar, ToolbarSpacer } from '@/design/Toolbar';
import { readStored, storageKey, writeStored } from '@/lib/storage';
import { formatTimestamp } from '@/lib/time';
import { useAuthor } from './author';
import {
  handoverInConflict,
  useDeleteHandover,
  useGiveBack,
  useLastHandover,
  useSavedHandover,
  useStillHere,
  useTakeOver,
} from './data';
import { ExportDialog } from './ExportDialog';
import styles from './Handover.module.css';
import { HandoverSheet } from './HandoverSheet';
import { DRAFT, SheetSkeleton } from './HandoverWriter';
import { dayAndClock } from './moments';
import opsStyles from './Ops.module.css';
import { SavedHandovers } from './SavedHandovers';
import { EXACTLY, LAST, choose, freshDraft, isDraft, isWaiting, titleOf } from './shift';

export function HandoverReader({ id, onChange }: { id: string; onChange: () => void }) {
  const navigate = useNavigate();
  const saved = useSavedHandover(id);
  const last = useLastHandover();
  const newest = last.data?.handovers[0];
  const stillHere = useStillHere();
  const remove = useDeleteHandover(() => {
    if (stillHere()) void navigate('/ops/handover');
  });

  // Once it was read it stays on the page: an engine that is away for a moment
  // takes nothing from whoever is reading. Only one that is gone goes.
  if (saved.isError && (!saved.data || saved.error.code === 'not_found')) {
    return (
      <div className={styles.desk} data-reading>
        <div className={styles.main}>
          {saved.error.code === 'not_found' ? (
            <EmptyState
              icon={Trash2}
              title="That handover is not here any more"
              description="Somebody deleted it, or the address is not complete. The others are in the list."
              action={
                <Button onClick={() => void navigate('/ops/handover')}>Write a handover</Button>
              }
            />
          ) : (
            <ErrorState
              title="The handover could not be read"
              error={saved.error}
              onRetry={() => void saved.refetch()}
            />
          )}
        </div>
        <div className={styles.before}>
          <SavedHandovers current={id} />
        </div>
      </div>
    );
  }
  if (!saved.data) return <SheetSkeleton />;
  return (
    <Read
      saved={saved.data}
      // An older one that nobody signed for is history; only the newest one
      // is still waiting for somebody. A list that cannot be read is no
      // reason to keep that somebody from saying so.
      isNewest={last.isPending ? undefined : newest === undefined || newest.id === id}
      onChange={onChange}
      onDelete={() => remove.mutate({ id })}
    />
  );
}

function Read({
  saved,
  isNewest,
  onChange,
  onDelete,
}: {
  saved: SavedHandover;
  /** `undefined` while that is not known. */
  isNewest: boolean | undefined;
  onChange: () => void;
  onDelete: () => void;
}) {
  const navigate = useNavigate();
  const [exporting, setExporting] = useState(false);
  const takeOver = useTakeOver();
  const by = saved.taken_over?.by;
  const giveBack = useGiveBack(() =>
    toast.success('Nobody has taken it over', {
      description: 'It waits on the Overview again.',
      action:
        by === undefined
          ? undefined
          : { label: 'Undo', onSelect: () => takeOver.mutate({ id: saved.id, author: by }) },
    }),
  );
  const title = titleOf(saved);

  const mineFromThere = () => {
    const key = storageKey(DRAFT);
    const draft = readStored(key, isDraft) ?? freshDraft();
    // The words somebody is writing stay; only the shift begins there.
    const now = Date.now();
    writeStored(
      key,
      isNewest
        ? choose(draft, LAST, now)
        : { ...choose(draft, EXACTLY, now), since: saved.period.until },
    );
    void navigate('/ops/handover');
  };

  const takeAway = async () => {
    const sure = await confirm({
      title: `Delete the ${title.replace(/^H/, 'h')}?`,
      description:
        'Its notes and its sheet are gone for everybody. The alerts, incidents and changes it tells of stay where they are.',
      confirmLabel: 'Delete it',
      tone: 'danger',
    });
    if (sure) onDelete();
  };

  return (
    <article className={styles.reader} aria-label={title}>
      <Toolbar>
        <h3 className={styles.title}>{title}</h3>
        <ToolbarSpacer />
        <Button variant="ghost" icon={PenLine} onClick={() => void navigate('/ops/handover')}>
          Write a handover
        </Button>
        <Button variant="secondary" icon={FileDown} onClick={() => setExporting(true)}>
          Export
        </Button>
        <Button variant="secondary" icon={ArrowRight} onClick={mineFromThere}>
          Write mine from there on
        </Button>
        <DropdownMenu
          aria-label="More for this handover"
          trigger={
            <IconButton
              icon={MoreHorizontal}
              variant="secondary"
              aria-label="More for this handover"
            />
          }
          items={[
            { label: 'Change it…', icon: PenLine, onSelect: onChange },
            ...(saved.taken_over
              ? [
                  {
                    label: 'Nobody has taken it over',
                    icon: Undo2,
                    onSelect: () => giveBack.mutate({ id: saved.id }),
                  },
                ]
              : []),
            {
              label: 'Delete it…',
              icon: Trash2,
              tone: 'danger' as const,
              onSelect: () => void takeAway(),
            },
          ]}
        />
      </Toolbar>

      <Facts saved={saved} />

      {isWaiting(saved) &&
        isNewest !== undefined &&
        (isNewest ? (
          <TakeOver saved={saved} />
        ) : (
          <p className={styles.quiet}>Nobody said they took it over.</p>
        ))}

      <div className={styles.desk} data-reading>
        <div className={styles.main}>
          {saved.notes.trim() !== '' && (
            <Panel title="Notes for the next shift">
              <p className={styles.words} data-testid="handover-notes">
                {saved.notes}
              </p>
            </Panel>
          )}
          {saved.data.happened === undefined && (
            <p className={styles.quiet}>
              An earlier version saved this one. It kept no shift log, no planned work and nothing
              of what people wrote when they took an alert, so none of that is on it.
            </p>
          )}
          <HandoverSheet sheet={saved.data.sheet} />
        </div>
        <div className={styles.before}>
          <SavedHandovers current={saved.id} />
        </div>
      </div>

      <ExportDialog
        open={exporting}
        onClose={() => setExporting(false)}
        method="handover.export"
        params={{ id: saved.id }}
        at={saved.period.until}
        title="Export this handover"
        description="The notes and the sheet as they are here, with your clock."
      />
    </article>
  );
}

function Facts({ saved }: { saved: SavedHandover }) {
  const changed = saved.updated_at !== saved.created_at;
  return (
    <p className={opsStyles.facts} data-testid="handover-facts">
      <span title={formatTimestamp(saved.period.since)}>
        From <b>{dayAndClock(saved.period.since)}</b>
      </span>
      <span title={formatTimestamp(saved.period.until)}>
        to <b>{dayAndClock(saved.period.until)}</b>
      </span>
      <span title={formatTimestamp(saved.created_at)}>
        saved <b>{dayAndClock(saved.created_at)}</b>
      </span>
      {changed && (
        <span title={formatTimestamp(saved.updated_at)}>
          changed <b>{dayAndClock(saved.updated_at)}</b>
          {saved.changed_by && (
            <>
              {' '}
              by <b>{saved.changed_by}</b>
            </>
          )}
        </span>
      )}
      {saved.taken_over && (
        <span className={styles.taken} title={formatTimestamp(saved.taken_over.at)}>
          <Check size={14} aria-hidden="true" /> taken over by <b>{saved.taken_over.by}</b>,{' '}
          {dayAndClock(saved.taken_over.at)}
        </span>
      )}
    </p>
  );
}

/** Whoever comes next says so, once, with their name. */
function TakeOver({ saved }: { saved: SavedHandover }) {
  const [author, setAuthor] = useAuthor();
  // On the desk's own computer the remembered name is the one of whoever
  // has just handed over, and nobody takes over from themselves.
  const [name, setName] = useState(author === saved.author ? '' : author);
  const [unsigned, setUnsigned] = useState(false);
  const field = useRef<HTMLInputElement>(null);
  const giveBack = useGiveBack();
  const takeOver = useTakeOver((stored) => {
    const by = stored.taken_over?.by ?? '';
    setAuthor(by);
    toast.success(`${by} has taken over`, {
      action: { label: 'Undo', onSelect: () => giveBack.mutate({ id: stored.id }) },
    });
  });
  const before = handoverInConflict(takeOver.error);

  const take = (event: FormEvent) => {
    event.preventDefault();
    if (takeOver.isPending) return;
    const by = name.trim();
    if (by === '') {
      setUnsigned(true);
      field.current?.focus();
      return;
    }
    takeOver.mutate({ id: saved.id, author: by });
  };

  return (
    <form className={styles.takeOver} onSubmit={take} aria-label="Take this handover over">
      <p className={styles.takeOverWords}>
        <b>Nobody has taken over yet.</b> Read it, then say so. Until then it stands on the
        Overview.
      </p>
      <Input
        ref={field}
        className={styles.takeOverName}
        aria-label="Your name"
        placeholder="your name"
        value={name}
        invalid={unsigned}
        onChange={(event) => {
          setUnsigned(false);
          setName(event.target.value);
        }}
      />
      <Button type="submit" variant="primary" icon={Check} loading={takeOver.isPending}>
        I have taken over
      </Button>
      {(unsigned || takeOver.isError) && (
        <p className={styles.failed} role="alert">
          {unsigned
            ? 'Say who takes over.'
            : (before?.taken_over && `${before.taken_over.by} has done that already, ${dayAndClock(before.taken_over.at)}.`) ||
              takeOver.error?.message}
        </p>
      )}
    </form>
  );
}
