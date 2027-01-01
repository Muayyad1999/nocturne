/** A list before it is written: counts, questions, what it makes, the rows, one button. */

import { Download, PencilLine, RotateCcw } from 'lucide-react';
import { useEffect, useEffectEvent, useRef, useState } from 'react';
import { Link } from 'react-router';
import { rpc } from '@/api/client';
import { toRpcError } from '@/api/errors';
import type { GearKind } from '@/api/types/places/door';
import type { PlacesReading, ReadAbout, ReadChoices, ReadRest, RowStatus, Separator } from '@/api/types/places/read';
import { openVaultGate } from '@/app/VaultGate';
import { Button } from '@/design/Button';
import { Field } from '@/design/Field';
import { Select } from '@/design/Select';
import { toast } from '@/design/Toast';
import { saveFile, tellSaved } from '@/lib/download';
import { formatCount, plural } from '@/lib/format';
import { useKeyOnPage } from '../keys/useKeyOnPage';
import { PlacePicker } from '../pick/PlacePicker';
import { GEAR_LABELS } from '../shared/kinds';
import type { Places } from '../shared/places';
import { useMine } from '../shared/usePlaces';
import { When } from '../shared/When';
import { Makes } from './Makes';
import { ListQuestions } from './Questions';
import { Rows } from './Rows';
import { PART, type Reading, type Said } from './useReading';
import { ABOUT, countsText, isLines, type Look, rowsOf, SEPARATORS, STATUS, statusesOf, toWrite, waitBehind, writeLabel } from './words';
import styles from './paste.module.css';

export interface PreviewProps {
  list: Reading & { reading: PlacesReading };
  places: Places;
  writing: boolean;
  /** Somebody wrote something since it was read, and it was read again. */
  isOvertaken: boolean;
  onWrite: () => void;
  /** Another list, or this one pasted again. */
  onOther: () => void;
}

export function Preview({ list, places, writing, isOvertaken, onWrite, onOther }: PreviewProps) {
  const { reading, view, isWhole, busy, error, say, look } = list;
  const { counts } = reading;
  const [goTo, setGoTo] = useState<{ n: number; times: number } | null>(null);
  const disabled = busy || writing;
  const { write, leave } = toWrite(counts);
  const canWrite = write > 0 && reading.hash !== undefined && reading.vault_locked !== true;
  const rows = isWhole ? rowsOf(reading.rows, view.look) : reading.rows;
  const total = isWhole ? rows.length : reading.total;
  const lab = reading.in ? places.byRef.get(reading.in.ref)?.row.lab_id : undefined;

  useKeyOnPage('mod+enter', () => {
    if (canWrite && !disabled) onWrite();
  });

  /** A row somebody wants to see, which may be in a part that is not here yet. */
  const wanted = useRef<number | null>(null);
  const showRow = (n: number) => {
    if (rows.some((row) => row.n === n)) {
      setGoTo((before) => ({ n, times: (before?.times ?? 0) + 1 }));
      return;
    }
    wanted.current = n;
    // Not on screen: in the list of all of them it is, in this part or, where
    // lines are empty and have a number all the same, in an earlier one.
    look({ look: 'all', offset: isWhole ? 0 : Math.floor(Math.max(0, n - 1) / PART) * PART });
  };
  const goOn = useEffectEvent(() => {
    const n = wanted.current;
    if (n === null || busy) return;
    const isEarlier = error === null && view.offset > 0 && (rows[0]?.n ?? 0) > n;
    if (isEarlier) {
      look({ look: 'all', offset: Math.max(0, view.offset - PART) });
      return;
    }
    wanted.current = null;
    if (rows.some((row) => row.n === n)) setGoTo((before) => ({ n, times: (before?.times ?? 0) + 1 }));
  });
  useEffect(() => goOn(), [reading, view, busy, error]);
  const take = (what: { column: number } | { row: number }, yes: boolean) => {
    const before = reading.choices.take ?? {};
    const change = (all: readonly number[] | undefined, one: number) => [...(all ?? []).filter((n) => n !== one), ...(yes ? [one] : [])];
    void say({
      take:
        'column' in what
          ? { ...before, all: false, columns: change(before.columns, what.column) }
          : { ...before, rows: change(before.rows, what.row) },
    });
  };

  return (
    <div className={styles.preview}>
      <header className={styles.head}>
        <h2 aria-live="polite">{countsText(reading)}</h2>
        <p className={styles.quiet}>
          {reading.name ? <bdi>{reading.name}</bdi> : 'Your list'}: {plural(reading.lines, 'line')}
          {counts.skipped > 0 && `, ${formatCount(counts.skipped)} of them no row of the table`}.{' '}
          {reading.step === undefined ? 'Nothing is written yet; it' : 'It'} waits here until <When at={reading.until} />.
        </p>
        {(reading.titles ?? []).map((title) => (
          <p key={title} className={styles.quiet} dir="auto">
            {title}
          </p>
        ))}
      </header>

      {isOvertaken && (
        <p role="status" className={styles.notice}>
          Somebody wrote something while this list waited. It was read again: look once more, then write it.
        </p>
      )}
      {/* With rows to write it was taken back, or more was answered: the counts say how it is. */}
      {reading.step !== undefined && write === 0 && (
        <p role="status" className={styles.notice}>
          {leave > 0
            ? `What could be written is written. ${plural(leave, 'row')} ${leave === 1 ? 'is' : 'are'} left: answer and write them, or take them back to the spreadsheet.`
            : 'This list is written.'}{' '}
          <Link to={reading.in ? `/places/p/${encodeURIComponent(reading.in.ref.replace(/^place:/, ''))}` : '/places'}>See it in Places</Link>
        </p>
      )}
      {error && (
        <p role="alert" className={styles.wrong}>
          That could not be read: {error.message}{' '}
          <Button size="sm" onClick={() => void list.again()}>
            Try again
          </Button>
        </p>
      )}
      {reading.vault_locked && (
        <p role="alert" className={styles.wrong}>
          This list has codes or passwords for the vault, and the vault is locked. Unlock it, or leave those columns out.{' '}
          <Button size="sm" onClick={openVaultGate}>
            Unlock…
          </Button>
        </p>
      )}

      <Settings reading={reading} places={places} disabled={disabled} onSay={(said) => void say(said)} />

      <ListQuestions
        questions={reading.questions}
        places={places}
        {...(lab === undefined ? {} : { lab })}
        disabled={disabled}
        behind={waitBehind(reading)}
        onAnswer={(ask, answer) => void say({ answers: { [ask]: answer } })}
        onRow={showRow}
      />

      <Makes key={reading.id} reading={reading} disabled={disabled} onKinds={(kinds) => void say({ kinds })} />

      {reading.differing > 0 && (
        <div className={styles.notice}>
          <span>
            {plural(reading.differing, 'row')} {reading.differing === 1 ? 'says' : 'say'} something else than what is written. What
            is written stays, unless you say otherwise.
          </span>
          <Button size="sm" disabled={disabled} onClick={() => void say({ take: { all: reading.choices.take?.all !== true } })}>
            {reading.choices.take?.all ? 'Keep what is written' : 'Take the list’s everywhere'}
          </Button>
        </div>
      )}

      <LookAt reading={reading} look={view.look} disabled={disabled && !isWhole} onLook={(next) => look({ look: next, offset: 0 })} />
      {rows.length === 0 ? (
        <p className={styles.none}>{view.look === 'open' ? 'Nothing is open.' : 'No row of this kind.'}</p>
      ) : (
        <Rows
          reading={reading}
          rows={rows}
          disabled={disabled}
          goTo={goTo}
          onColumn={(index, as) => void say({ columns: { [index]: as } })}
          onCell={(n, column, text) => void say({ cells: [{ n, column, text }] })}
          onLeave={(n, isLeft) => {
            const before = (reading.choices.leave ?? []).filter((one) => one !== n);
            void say({ leave: isLeft ? [...before, n] : before });
          }}
          onTake={take}
        />
      )}
      {!isWhole && total > PART && (
        <nav className={styles.parts} aria-label="Parts of the list">
          <Button size="sm" disabled={disabled || view.offset === 0} onClick={() => look({ ...view, offset: Math.max(0, view.offset - PART) })}>
            Earlier
          </Button>
          <span>
            {formatCount(view.offset + 1)} to {formatCount(Math.min(total, view.offset + PART))} of {formatCount(total)}
          </span>
          <Button size="sm" disabled={disabled || view.offset + PART >= total} onClick={() => look({ ...view, offset: view.offset + PART })}>
            Later
          </Button>
        </nav>
      )}

      <div className={styles.bar} role="region" aria-label="Write">
        <Button variant="ghost" icon={RotateCcw} disabled={writing} onClick={onOther}>
          Another list
        </Button>
        {(leave > 0 || reading.step !== undefined) && <Rest id={reading.id} count={leave} />}
        <span className={styles.barText} role="status">
          {busy ? 'Reading it again…' : write === 0 ? 'Nothing to write' : 'One step, with Undo'}
        </span>
        <Button variant="primary" icon={PencilLine} loading={writing} disabled={!canWrite || busy} title="Ctrl+Enter" onClick={onWrite}>
          {writeLabel(counts)}
        </Button>
      </div>
    </div>
  );
}

const LOOKS: readonly RowStatus[] = ['new', 'changed', 'differs', 'same', 'left', 'skipped'];

/** Which rows are shown: first those with something open, and all of them with one press. */
function LookAt({ reading, look, disabled, onLook }: { reading: PlacesReading; look: Look; disabled: boolean; onLook: (look: Look) => void }) {
  const { counts } = reading;
  const sum = (all: readonly RowStatus[]) => all.reduce((count, status) => count + counts[status], 0);
  const all = sum(Object.keys(counts) as RowStatus[]);
  const open = sum(statusesOf('open') ?? []);
  const offered: { look: Look; label: string; count: number }[] = [
    { look: 'open', label: counts.stopped === 0 ? 'Waiting' : counts.ask === 0 ? 'Cannot be written' : 'Not ready', count: open },
    { look: 'all', label: 'Show all', count: all },
    ...LOOKS.map((status) => ({ look: status as Look, label: LOOK_WORDS[status] ?? STATUS[status].word, count: counts[status] })),
  ];
  return (
    <div className={styles.looks} role="group" aria-label="Which rows">
      {offered
        .filter((one) => one.count > 0 || one.look === look)
        .map((one) => (
          <Button
            key={one.look}
            size="sm"
            variant={one.look === look ? 'secondary' : 'ghost'}
            aria-pressed={one.look === look}
            disabled={disabled}
            onClick={() => onLook(one.look)}
          >
            {one.label} {formatCount(one.count)}
          </Button>
        ))}
    </div>
  );
}

const LOOK_WORDS: Partial<Record<RowStatus, string>> = {
  new: 'New',
  changed: 'Changed',
  differs: 'Different',
  same: 'The same',
  left: 'Left out',
  skipped: 'Not of the table',
};

/** What the list is about, where it all is, and how it was cut into cells. */
function Settings({
  reading,
  places,
  disabled,
  onSay,
}: {
  reading: PlacesReading;
  places: Places;
  disabled: boolean;
  onSay: (said: Said) => void;
}) {
  const { mine } = useMine();
  const { as, separator, header, choices, file } = reading;
  const heads = [...new Set([header ?? 0, 0, 1, 2, 3, 4, 5])].sort((a, b) => a - b);
  return (
    <details className={styles.settings} open={choices.in !== undefined || as === 'units' ? true : undefined}>
      <summary>
        Read as {ABOUT.find((one) => one.value === as)?.label ?? as}
        {reading.in && (
          <>
            , all in <bdi>{reading.in.name}</bdi>
          </>
        )}
        <span className={styles.quiet}> Change</span>
      </summary>
      <div className={styles.fields}>
        <Field label="What it is about">
          <Select value={as} options={ABOUT} disabled={disabled} onChange={(event) => onSay({ as: event.target.value as ReadAbout })} />
        </Field>
        <Field label="All of it is in" hint="A place for the rows that say none, or only a floor.">
          <PlacePicker
            places={places}
            make={false}
            nowhere={false}
            clearable
            disabled={disabled}
            recent={mine?.recent}
            favourites={mine?.favourites}
            value={reading.in ? { is: 'place', ref: reading.in.ref } : null}
            onChange={(choice) => onSay({ in: choice?.is === 'place' ? choice.ref : null })}
          />
        </Field>
        {as === 'things' && (
          <Field label="What nobody says is">
            <Select
              value={choices.kind ?? ''}
              disabled={disabled}
              onChange={(event) => onSay({ kind: event.target.value === '' ? null : (event.target.value as GearKind) })}
            >
              <option value="">asked, or guessed by its name</option>
              {Object.entries(GEAR_LABELS)
                .filter(([kind]) => kind !== 'unknown')
                .map(([kind, label]) => (
                  <option key={kind} value={kind}>
                    {label}
                  </option>
                ))}
            </Select>
          </Field>
        )}
        {as === 'connect' && (
          <Field label="How two ranges meet">
            <Select
              value={choices.order ?? 'straight'}
              disabled={disabled}
              options={ORDERS}
              onChange={(event) => onSay({ order: event.target.value as NonNullable<ReadChoices['order']> })}
            />
          </Field>
        )}
        {!isLines(as) && (
          <>
            <Field label="Between two cells stands">
              <Select
                value={separator}
                options={SEPARATORS}
                disabled={disabled}
                onChange={(event) => onSay({ separator: event.target.value as Separator })}
              />
            </Field>
            <Field label="The headings are in">
              <Select value={String(header ?? 0)} disabled={disabled} onChange={(event) => onSay({ header: Number(event.target.value) })}>
                {heads.map((n) => (
                  <option key={n} value={n}>
                    {n === 0 ? 'no row: there are none' : `row ${n}`}
                  </option>
                ))}
              </Select>
            </Field>
          </>
        )}
        {file && <Encoding file={file} disabled={disabled} onSay={onSay} />}
      </div>
    </details>
  );
}

const ORDERS = [
  { value: 'straight', label: '1 to 1, 2 to 2' },
  { value: 'reversed', label: '1 to the last, 2 to the one before' },
  { value: 'pairs_crossed', label: '1 to 2, 2 to 1' },
  { value: 'upper_then_lower', label: 'the upper row first, then the lower' },
];

function Encoding({
  file,
  disabled,
  onSay,
}: {
  file: NonNullable<PlacesReading['file']>;
  disabled: boolean;
  onSay: (said: Said) => void;
}) {
  const others = file.others ?? [];
  if (others.length === 0) return null;
  return (
    <Field
      label="The file is saved in"
      {...(file.doubtful ? { hint: 'The file does not say. If letters look wrong, try another one.' } : {})}
    >
      <Select value={file.encoding} disabled={disabled} onChange={(event) => onSay({ encoding: event.target.value })}>
        {!others.some((one) => one.encoding === file.encoding) && <option value={file.encoding}>{file.encoding}</option>}
        {others.map((one) => (
          <option key={one.encoding} value={one.encoding}>
            {one.label}
          </option>
        ))}
      </Select>
    </Field>
  );
}

/** The rows that are not written, for whoever has the spreadsheet. */
function Rest({ id, count }: { id: string; count: number }) {
  const [busy, setBusy] = useState(false);
  const save = async () => {
    setBusy(true);
    try {
      const rest = await rpc<ReadRest>('places.read.rest', { id });
      if (rest.rows === 0) toast.info('Nothing is left over');
      else tellSaved(saveFile(rest.name, rest.csv, 'text/csv;charset=utf-8'));
    } catch (thrown) {
      toast.error('The rest could not be saved', { description: toRpcError(thrown).message });
    }
    setBusy(false);
  };
  if (count === 0) return null;
  return (
    <Button icon={Download} loading={busy} aria-label={`The other ${formatCount(count)} as CSV`} onClick={() => void save()}>
      {/* One text: the parts of a button stand apart. */}
      <span>
        <span className={styles.wide}>The other </span>
        {formatCount(count)} as CSV
      </span>
    </Button>
  );
}
