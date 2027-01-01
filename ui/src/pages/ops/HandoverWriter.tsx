/**
 * Writing the handover of the shift that is going on.
 *
 * The sheet is made by the engine from what happened; the person adds a line
 * to the shift log while it does and their notes at the end. The shift begins
 * where the last handover ended and goes on until it is saved, so a line
 * written a minute before is in it.
 *
 * Nothing typed here is ever only on this page: the notes and the period stay
 * in this browser until the engine has answered that it has them. Saving
 * always makes a handover of its own. Whoever wrote one before keeps theirs.
 */

import { FileDown, Save } from 'lucide-react';
import { useEffect, useEffectEvent, useRef, useState } from 'react';
import { Link, useNavigate } from 'react-router';
import type { HandoverHead } from '@/api/types/ops';
import { Button } from '@/design/Button';
import { ErrorState } from '@/design/ErrorState';
import { Input } from '@/design/Input';
import { Select } from '@/design/Select';
import { Skeleton } from '@/design/Skeleton';
import { TimeAgo } from '@/design/TimeAgo';
import { toast } from '@/design/Toast';
import { Toolbar, ToolbarSpacer } from '@/design/Toolbar';
import { readStored, storageKey } from '@/lib/storage';
import { formatTimestamp } from '@/lib/time';
import { useAuthor } from './author';
import { useHandover, useLastHandover, useSaveHandover } from './data';
import { ExportDialog } from './ExportDialog';
import styles from './Handover.module.css';
import { HandoverSheet } from './HandoverSheet';
import { useKept } from './kept';
import { dayAndClock, toLocalInput } from './moments';
import { NotKept, NotesBox } from './NotesBox';
import opsStyles from './Ops.module.css';
import { instant, refLink } from './ops';
import { SavedHandovers } from './SavedHandovers';
import {
  EXACTLY,
  beganBefore,
  choices,
  choose,
  freshDraft,
  isDraft,
  isForgotten,
  reopened,
  shiftOf,
  titleOf,
  written,
  type Draft,
} from './shift';
import { ShiftLog } from './ShiftLog';

/** Where the draft is kept; the reader begins one here too. */
export const DRAFT = 'ops.handover.draft';

export function HandoverWriter() {
  const navigate = useNavigate();
  const [opened] = useState(() => Date.now());
  const draft = useKept(DRAFT, isDraft, freshDraft);
  const [author, setAuthor] = useAuthor();
  const [unsigned, setUnsigned] = useState(false);
  const [exporting, setExporting] = useState(false);
  const name = useRef<HTMLInputElement>(null);

  // The "last eight hours" of yesterday are chosen again; what was written
  // with them stays.
  const reopen = useEffectEvent(() => {
    const now = reopened(draft.value, opened);
    if (now !== draft.value) draft.keep(now);
  });
  useEffect(() => reopen(), []);

  const last = useLastHandover();
  // A list that cannot be read is no reason not to write: the period is then
  // chosen by hand, and the list says for itself that it failed.
  const newest = last.isPending ? undefined : (last.data?.handovers[0] ?? null);
  const shift = shiftOf(draft.value, newest, opened);
  const backwards = shift !== null && shift.until !== null && shift.until <= shift.since;
  const handover = useHandover(
    shift === null || backwards ? null : shift.since,
    shift?.until ?? null,
  );
  // Another window can have gone on writing while this one was saving.
  const sent = useRef('');
  const save = useSaveHandover(() => {
    if (readStored(storageKey(DRAFT), isDraft)?.notes === sent.current) draft.forget();
    toast.success('The handover is saved', {
      description: 'It waits for whoever takes over, here and on the Overview.',
    });
  });

  const send = () => {
    if (shift === null || backwards || save.isPending) return;
    if (author.trim() === '') {
      setUnsigned(true);
      name.current?.focus();
      return;
    }
    sent.current = draft.value.notes;
    save.mutate(
      {
        since: shift.since,
        ...(shift.until === null ? {} : { until: shift.until }),
        notes: draft.value.notes,
        author: author.trim(),
      },
      // Only for whoever is still on this page.
      {
        onSuccess: (stored) =>
          void navigate(refLink({ type: 'handover', id: stored.id }) ?? '/ops/handover'),
      },
    );
  };

  const write = (notes: string) =>
    draft.keep((now) => written(now, notes, shift?.since ?? 0, Date.now()));
  const before = beganBefore(draft.value, newest, Date.now());

  return (
    <>
      {newest?.waiting && <Waiting head={newest} />}
      {newest && before !== null && (
        <Later
          head={newest}
          before={before}
          onBefore={() =>
            draft.keep((now) => ({ ...choose(now, EXACTLY, Date.now()), since: before }))
          }
          onLater={() => draft.keep((now) => ({ ...now, since: newest.period.until }))}
        />
      )}

      <Toolbar>
        <Select
          aria-label="Period"
          size="sm"
          className={styles.period}
          value={shift?.choice ?? draft.value.choice}
          disabled={shift === null}
          options={choices(newest, opened)}
          onChange={(event) => {
            const choice = event.target.value;
            // "Exactly" begins with what is on the page.
            const from: Draft =
              choice === EXACTLY && shift !== null
                ? { ...draft.value, since: shift.since }
                : draft.value;
            draft.keep(choose(from, choice, Date.now()));
          }}
        />
        {shift?.choice === EXACTLY && (
          <Exactly
            since={shift.since}
            until={shift.until}
            onChange={(since, until) => draft.keep({ ...draft.value, since, until })}
          />
        )}
        <ToolbarSpacer />
        <Button
          variant="secondary"
          icon={FileDown}
          disabled={shift === null || backwards}
          onClick={() => setExporting(true)}
        >
          Export
        </Button>
        <Button
          variant="primary"
          icon={Save}
          loading={save.isPending}
          disabled={shift === null || backwards}
          onClick={send}
        >
          Save handover
        </Button>
      </Toolbar>

      {shift !== null && !backwards && (
        <p className={opsStyles.facts}>
          <span title={formatTimestamp(shift.since)}>
            From <b>{dayAndClock(shift.since)}</b>
          </span>
          <span title={shift.until === null ? undefined : formatTimestamp(shift.until)}>
            to <b>{shift.until === null ? 'now' : dayAndClock(shift.until)}</b>
            {shift.until === null && ', and it goes on until it is saved'}
            {/* The engine does not tell what has not happened yet. */}
            {shift.until !== null &&
              shift.until > Date.now() &&
              ', which is still to come: saved before that, it ends when it is saved'}
          </span>
          {handover.data && (
            <span className={opsStyles.muted}>
              read <TimeAgo at={instant(handover.data.generated_at)} />
            </span>
          )}
        </p>
      )}
      {backwards && (
        <p className={styles.failed} role="alert">
          This shift ends before it begins. Its end has to be the later one.
        </p>
      )}
      {save.isError && (
        <p className={styles.notArrived} role="alert">
          <b>The handover is not saved.</b> {save.error.message} What you wrote is still here.
        </p>
      )}

      <div className={styles.desk}>
        <div className={styles.writing}>
          {shift !== null && !backwards && <ShiftLog since={shift.since} until={shift.until} />}
          <NotesBox
            notes={draft.value.notes}
            onNotes={write}
            author={author}
            onAuthor={(typed) => {
              setUnsigned(false);
              setAuthor(typed);
            }}
            authorLabel="Your name"
            authorHint="The handover is yours: it stands in the list, on the sheet and in the document."
            authorMissing={unsigned && author.trim() === ''}
            authorRef={name}
            period={{ since: shift?.since ?? opened, until: shift?.until ?? opened }}
            sending={save.isPending}
          >
            {draft.refused ? (
              <NotKept />
            ) : (
              <KeptHere draft={draft.value} onDrop={() => write('')} onBack={write} />
            )}
          </NotesBox>
        </div>

        <div className={styles.main}>
          {handover.isError && handover.data && (
            <p className={styles.forgotten} role="status" data-testid="handover-stale">
              What happened could not be read again: {handover.error.message} This is how it stood{' '}
              {dayAndClock(handover.data.generated_at)}.
            </p>
          )}
          {handover.isError && !handover.data ? (
            <ErrorState
              title="What happened could not be read"
              error={handover.error}
              onRetry={() => void handover.refetch()}
            />
          ) : handover.data ? (
            <HandoverSheet
              sheet={handover.data.sheet}
              // Its lines stand beside it, where they are written.
              without={['log']}
            />
          ) : (
            !backwards && <SheetSkeleton />
          )}
        </div>

        <div className={styles.before}>
          <SavedHandovers />
        </div>
      </div>

      {shift !== null && !backwards && (
        <ExportDialog
          open={exporting}
          onClose={() => setExporting(false)}
          method="handover.export"
          params={{
            since: shift.since,
            ...(shift.until === null ? {} : { until: shift.until }),
            notes: draft.value.notes,
            author: author.trim(),
          }}
          at={shift.until ?? opened}
          title="Export this handover"
          description="The sheet as it stands, with your notes and your name. It is not saved by this."
        />
      )}
    </>
  );
}

/** The newest handover, as long as nobody has said that they took it over. */
function Waiting({ head }: { head: HandoverHead }) {
  return (
    <p className={styles.waiting} data-testid="handover-waiting">
      <span>
        <b>
          {titleOf(head)}, {dayAndClock(head.created_at)}:
        </b>{' '}
        nobody has taken over yet.
      </span>
      <Link className={styles.link} to={refLink({ type: 'handover', id: head.id }) ?? '/ops/handover'}>
        Read it
      </Link>
    </p>
  );
}

/** Somebody saved theirs while this one was being written. */
function Later({
  head,
  before,
  onBefore,
  onLater,
}: {
  head: HandoverHead;
  before: number;
  onBefore: () => void;
  onLater: () => void;
}) {
  return (
    <p className={styles.waiting} role="status" data-testid="handover-later">
      <span>
        <b>{head.author === '' ? 'Somebody' : head.author} saved a handover while you were writing.</b>{' '}
        Yours now begins where that one ends, {dayAndClock(head.period.until)}.
      </span>
      <Button size="sm" onClick={onBefore}>
        Begin {dayAndClock(before)}, as before
      </Button>
      <Button size="sm" variant="ghost" onClick={onLater}>
        Leave it so
      </Button>
    </p>
  );
}

function Exactly({
  since,
  until,
  onChange,
}: {
  since: number;
  until: number | null;
  onChange: (since: number, until: number | null) => void;
}) {
  const at = (text: string) => {
    const moment = new Date(text).getTime();
    return Number.isFinite(moment) ? moment : null;
  };
  return (
    <>
      <Input
        size="sm"
        type="datetime-local"
        aria-label="Shift start"
        className={opsStyles.when}
        value={toLocalInput(since)}
        onChange={(event) => {
          const start = at(event.target.value);
          if (start !== null) onChange(start, until);
        }}
      />
      <Input
        size="sm"
        type="datetime-local"
        aria-label="Shift end; empty is now"
        title="Empty: it goes on until it is saved"
        className={opsStyles.when}
        value={until === null ? '' : toLocalInput(until)}
        onChange={(event) => onChange(since, at(event.target.value))}
      />
    </>
  );
}

/** Where the words are until they are saved, and how old they are. */
function KeptHere({
  draft,
  onDrop,
  onBack,
}: {
  draft: Draft;
  onDrop: () => void;
  onBack: (notes: string) => void;
}) {
  if (draft.notes === '') {
    return (
      <p className={styles.quiet}>
        What you write stays in this browser until you save it, also over a look at another page.
      </p>
    );
  }
  const old = isForgotten(draft, Date.now());
  return (
    <p className={old ? styles.forgotten : styles.quiet} role={old ? 'status' : undefined}>
      {old
        ? `You wrote this ${dayAndClock(draft.typed_at as number)} and never saved it.`
        : 'Kept in this browser until you save it.'}{' '}
      <button
        type="button"
        className={styles.quietButton}
        onClick={() => {
          const mine = draft.notes;
          onDrop();
          toast.info('What you wrote is thrown away', {
            action: { label: 'Undo', onSelect: () => onBack(mine) },
          });
        }}
      >
        Throw it away
      </button>
    </p>
  );
}

export function SheetSkeleton() {
  return (
    <div className={styles.main} aria-busy="true">
      <Skeleton width={140} height={16} />
      <Skeleton shape="block" height={96} />
      <Skeleton width={120} height={16} />
      <Skeleton shape="block" height={64} />
      <Skeleton width={160} height={16} />
      <Skeleton shape="block" height={120} />
    </div>
  );
}
