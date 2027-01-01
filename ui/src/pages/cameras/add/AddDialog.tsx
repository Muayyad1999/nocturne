/**
 * Adding cameras: one address, forty rows of a spreadsheet, a file.
 *
 * What was pasted is read at once and every row says what would become of it;
 * nothing is written before the button is pressed, and no camera is asked.
 */

import { FileUp, Plus } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { useNavigate } from 'react-router';
import { rpc } from '@/api/client';
import { failedTitle, toRpcError, type RpcError } from '@/api/errors';
import { useRpc } from '@/api/hooks';
import type {
  CameraAdded,
  CameraAddParams,
  ImportField,
  ImportRead,
  NewBox,
  NewCamera,
} from '@/api/types/cameras/add';
import type { Credential } from '@/api/types/core';
import { Badge } from '@/design/Badge';
import { Button } from '@/design/Button';
import { Checkbox } from '@/design/Checkbox';
import { Dialog } from '@/design/Dialog';
import { ErrorState } from '@/design/ErrorState';
import { Field } from '@/design/Field';
import { ProgressBar } from '@/design/ProgressBar';
import { Select } from '@/design/Select';
import { Table, type TableColumn } from '@/design/Table';
import { Tabs, TabPanel } from '@/design/Tabs';
import { Textarea } from '@/design/Textarea';
import { useSaving, useSwitches } from '../frame/data';
import { showOnly } from '../list/chosen';
import { errorKey, Sheet } from '../sheet/Sheet';
import type { SheetValues } from '../sheet/cells';
import { ADD, BOXES, FIELD, joinedBy, differs, RESULT, ROW_STATE } from '../words/add';
import { LIST } from '../words/list';
import { EDIT } from '../words/one';
import { readList, takeIn, TYPED, typedRows, type Columns, type Source } from './list';
import styles from './Add.module.css';

const SETTLE_MS = 300;
const START_ROWS = 3;

type What = 'new' | 'here' | 'wrong';
const TONE = { new: 'ok', here: 'info', wrong: 'crit' } as const;

interface PreviewRow {
  key: string;
  row: number;
  camera: NewCamera;
  what: What;
  notes: string[];
  /** Words of this line are held back, and a person may take them. */
  held: boolean;
}

/** One line a row: what it is, and what would become of it. */
function previewOf(rows: readonly NewCamera[], dry: CameraAdded | null, read: ImportRead | null): PreviewRow[] {
  if (!dry) return [];
  const joined = new Map(dry.joined.map((one) => [one.row, one]));
  const refused = new Map(dry.refused.map((one) => [one.row, one]));
  const held = new Set(read?.held);
  const names = new Map(dry.added.map((one) => [one.row, one.name]));
  return rows.map((camera, index) => {
    const here = joined.get(camera.row);
    const wrong = refused.get(camera.row);
    const notes = [
      ...(wrong ? [wrong.why, ...(wrong.where ? [wrong.where] : [])] : []),
      ...(here ? [`${here.name}, ${joinedBy(here.by)}`, ...(here.where ? [here.where] : [])] : []),
      ...(here?.differs ?? []).map((one) => differs(one.field, one.here, one.list)),
      ...dry.remarks.filter((one) => one.row === camera.row).map((one) => one.why),
      ...(read?.problems ?? []).filter((one) => one.row === camera.row).map((one) => one.why),
      ...(read && camera.notes ? [ADD.note(camera.notes)] : []),
    ];
    return {
      key: `${camera.row} ${index}`,
      row: camera.row,
      // The name it would get, where a pattern or its address gives one.
      camera: { ...camera, name: names.get(camera.row) ?? camera.name },
      what: wrong ? 'wrong' : here ? 'here' : 'new',
      notes,
      held: held.has(camera.row),
    };
  });
}

const previewColumns = (onTake: (row: number) => void): TableColumn<PreviewRow>[] => [
  {
    id: 'what',
    header: ADD.becomes,
    width: 88,
    sortValue: (row) => row.what,
    cell: (row) => (
      <Badge tone={TONE[row.what]} variant="outline">
        {ROW_STATE[row.what]}
      </Badge>
    ),
  },
  { id: 'number', header: ADD.number, width: 72, align: 'right', sortValue: (row) => row.camera.number, cell: (row) => row.camera.number },
  { id: 'name', header: FIELD.name, sortValue: (row) => row.camera.name, cell: (row) => <span title={row.camera.name}>{row.camera.name}</span> },
  { id: 'address', header: FIELD.address, width: 128, mono: true, sortValue: (row) => row.camera.address, cell: (row) => row.camera.address ?? row.camera.mac },
  {
    id: 'place',
    header: ADD.hangsOn,
    sortValue: (row) => row.camera.hangs_on,
    cell: (row) => [row.camera.building, row.camera.hangs_on, row.camera.port].filter(Boolean).join(' · '),
  },
  {
    id: 'notes',
    header: ADD.remarks,
    cell: (row) => (
      <span className={styles.notes}>
        {row.held && (
          <Button
            size="sm"
            aria-label={ADD.takeNoteOf(row.camera.name)}
            title={ADD.takeNoteHelp}
            onClick={() => onTake(row.row)}
          >
            {ADD.takeNote}
          </Button>
        )}
        <span className={styles.note} title={row.notes.join('\n')}>
          {row.notes.join(' · ')}
        </span>
      </span>
    ),
  },
];

/** `SW-9 Gi1/0/7` and `SW-9` are on `SW-9`; `SW-9-EAST` is not. */
function begins(cell: string | undefined, name: string): boolean {
  const text = cell?.trim().toLowerCase() ?? '';
  return text.startsWith(name.toLowerCase()) && !/^[\p{L}\p{N}_.-]/u.test(text.slice(name.length));
}

interface BoxDraft {
  take: boolean;
  building: string;
  hangs_on: string;
}

export interface AddDialogProps {
  onClose: () => void;
}

export function AddDialog({ onClose }: AddDialogProps) {
  const navigate = useNavigate();
  const { offerUndo } = useSaving();
  const [mode, setMode] = useState<'paste' | 'type'>('paste');
  const [source, setSource] = useState<Source>({ kind: 'text', text: '' });
  const [columns, setColumns] = useState<Columns | null>(null);
  const [take, setTake] = useState<readonly number[]>([]);
  const [again, setAgain] = useState(0);
  const [read, setRead] = useState<ImportRead | null>(null);
  const [readError, setReadError] = useState<RpcError | null>(null);
  const [reading, setReading] = useState(false);
  const [typed, setTyped] = useState<SheetValues>({});
  const [lines, setLines] = useState(START_ROWS);
  const [dry, setDry] = useState<CameraAdded | null>(null);
  const [dryError, setDryError] = useState<RpcError | null>(null);
  const [boxes, setBoxes] = useState<Readonly<Record<string, BoxDraft>>>({});
  const [login, setLogin] = useState('');
  const [passwords, setPasswords] = useState(false);
  const [progress, setProgress] = useState<{ done: number; total: number } | null>(null);
  const [failed, setFailed] = useState<RpcError>();
  const [result, setResult] = useState<CameraAdded | null>(null);

  const keys = useMemo(() => Array.from({ length: lines }, (_, index) => `${index}`), [lines]);
  const fromGrid = useMemo(() => typedRows(typed, keys), [typed, keys]);
  const rows = mode === 'type' ? fromGrid.rows : (read?.rows ?? NOBODY);
  const how = mode === 'type' ? 'typed' : 'import';
  const filled = source.kind === 'file' || source.text.trim() !== '';

  const credentials = useRpc<Credential[]>('credentials.list');
  const switches = useSwitches();

  // Read while one pastes. Not through the cache of queries: a list may hold
  // passwords, and what is cached outlives this dialog.
  useEffect(() => {
    if (mode !== 'paste' || !filled) {
      setRead(null);
      setReadError(null);
      setReading(false);
      return;
    }
    let current = true;
    setReading(true);
    const timer = setTimeout(() => {
      readList(source, columns, take)
        .then((answer) => {
          if (!current) return;
          setRead(answer);
          setReadError(null);
        })
        .catch((error: unknown) => {
          if (!current) return;
          setRead(null);
          setReadError(toRpcError(error));
        })
        .finally(() => {
          if (current) setReading(false);
        });
    }, SETTLE_MS);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [mode, source, columns, take, filled, again]);

  // What would happen, asked of the engine and not guessed here.
  useEffect(() => {
    if (rows.length === 0) {
      setDry(null);
      setDryError(null);
      return;
    }
    let current = true;
    const timer = setTimeout(() => {
      const params: CameraAddParams = { rows: [...rows], how, dry_run: true };
      rpc<CameraAdded>('cameras.add', params)
        .then((answer) => {
          if (!current) return;
          setDry(answer);
          setDryError(null);
        })
        .catch((error: unknown) => {
          if (!current) return;
          setDry(null);
          setDryError(toRpcError(error));
        });
    }, mode === 'type' ? SETTLE_MS : 0);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [rows, how, mode]);

  // A column nobody has anything in takes the room of the remarks.
  const numbered = rows.some((row) => row.number !== undefined);
  const placed = rows.some((row) => row.building || row.hangs_on || row.port);
  const previewed = useMemo(
    () =>
      previewColumns((row) => setTake((now) => [...now, row])).filter(
        (column) => (column.id !== 'number' || numbered) && (column.id !== 'place' || placed),
      ),
    [numbered, placed],
  );
  const unknown = dry?.boxes.filter((box) => !box.known) ?? [];
  const draftOf = (name: string, building: string | undefined): BoxDraft =>
    boxes[name] ?? { take: true, building: building ?? '', hangs_on: '' };
  const wanted: NewBox[] = unknown.flatMap((box) => {
    const draft = draftOf(box.name, box.building);
    if (!draft.take) return [];
    return [
      {
        name: box.name,
        ...(draft.building.trim() ? { building: draft.building.trim() } : {}),
        ...(draft.hangs_on.trim() ? { hangs_on: draft.hangs_on.trim() } : {}),
      },
    ];
  });
  const settled: CameraAdded | null = dry && {
    ...dry,
    // No remark that a switch is missing that is being written down here.
    remarks: dry.remarks.filter(
      (one) =>
        one.field !== 'hangs_on' ||
        !wanted.some((box) => begins(rows.find((row) => row.row === one.row)?.hangs_on, box.name)),
    ),
  };
  const preview = previewOf(rows, settled, mode === 'paste' ? read : null);
  const count = preview.filter((row) => row.what !== 'wrong').length;
  const news = preview.filter((row) => row.what === 'new').length;
  const buildings = [
    ...new Set([...(switches.data ?? []).map((row) => row.building), ...rows.map((row) => row.building ?? '')]),
  ].filter(Boolean);

  const run = async () => {
    setFailed(undefined);
    setProgress({ done: 0, total: rows.length });
    try {
      const outcome = await takeIn(
        {
          rows,
          how,
          ...(wanted.length > 0 ? { boxes: wanted } : {}),
          ...(login ? { credential_id: login } : {}),
          ...(passwords && read?.logins ? { logins: read.logins } : {}),
        },
        (job) => setProgress({ done: job.done, total: job.total }),
      );
      offerUndo(
        [RESULT.added(outcome.added.length), RESULT.joined(outcome.joined.length)].join(', '),
        outcome.step,
      );
      setResult(outcome);
    } catch (error) {
      setFailed(toRpcError(error));
      // The passwords of a list are given once: read it again for a second try.
      if (passwords) setAgain((now) => now + 1);
    } finally {
      setProgress(null);
    }
  };

  if (result) {
    return (
      <Result
        result={result}
        rows={rows.length}
        onShow={(name, ids) => {
          onClose();
          void navigate(showOnly(name, ids));
        }}
        onClose={onClose}
      />
    );
  }

  const running = progress !== null;
  return (
    <Dialog
      open
      size="lg"
      onClose={onClose}
      dismissible={!running}
      title={ADD.title}
      description={ADD.help}
      footer={
        <>
          <Button onClick={onClose} disabled={running}>
            {ADD.cancel}
          </Button>
          <Button
            variant="primary"
            icon={Plus}
            loading={running}
            disabled={count === 0 || reading || fromGrid.wrong.length > 0}
            onClick={() => void run()}
          >
            {ADD.run(news || count)}
          </Button>
        </>
      }
    >
      <div className={styles.body}>
        <Tabs
          id="cameras-add"
          aria-label={ADD.tabs}
          value={mode}
          onChange={(next) => setMode(next as typeof mode)}
          tabs={[
            { id: 'paste', label: ADD.paste },
            { id: 'type', label: ADD.type },
          ]}
        />
        <TabPanel tabs="cameras-add" value={mode} className={styles.panel}>
          {mode === 'paste' ? (
            <>
              <ListInput
                source={source}
                onSource={(next) => {
                  setColumns(null);
                  setTake([]);
                  setSource(next);
                }}
              />
              {readError && <ErrorState size="compact" title={ADD.readFailed} error={readError} />}
              {reading && !read && <p role="status">{ADD.reading}</p>}
              {read && read.columns.length > 1 && (
                <fieldset className={styles.columns}>
                  <legend>{ADD.columns}</legend>
                  <p className={styles.quiet}>{ADD.columnsHelp}</p>
                  <div className={styles.columnList}>
                    {read.columns.map((column, index) => (
                      <label key={`${index} ${column.heading}`} className={styles.column}>
                        <span className={styles.columnName} title={column.held ? ADD.behind : column.heading}>
                          {column.held ? ADD.behind : ADD.column(index, column.heading)}
                        </span>
                        <Select
                          size="sm"
                          // The label would read out every choice as well.
                          aria-label={column.held ? ADD.behind : ADD.column(index, column.heading)}
                          value={column.field ?? ''}
                          onChange={(event) => {
                            const field = (event.target.value || null) as ImportField | null;
                            setColumns(
                              read.columns.map((one, at) =>
                                // A field stands in one column; the other lets go of it.
                                at === index ? field : one.field === field ? null : (one.field ?? null),
                              ),
                            );
                          }}
                        >
                          <option value="">{ADD.leaveOut}</option>
                          {Object.entries(FIELD).map(([field, name]) => (
                            <option key={field} value={field}>
                              {name}
                            </option>
                          ))}
                        </Select>
                        {column.held && !column.field && <span className={styles.quiet}>{ADD.behindHelp}</span>}
                        {column.field && !column.sure && <span className={styles.quiet}>{ADD.unsure}</span>}
                      </label>
                    ))}
                  </div>
                </fieldset>
              )}
            </>
          ) : (
            <>
              <p className={styles.quiet}>{ADD.typeHelp}</p>
              <Sheet
                aria-label={ADD.type}
                columns={TYPED.map((field) => ({
                  id: field,
                  header: FIELD[field],
                  mono: field === 'address' || field === 'mac',
                  width: { number: 76, port: 90 }[field as string],
                  suggest:
                    field === 'building'
                      ? buildings
                      : field === 'hangs_on'
                        ? switches.data?.map((row) => row.name)
                        : undefined,
                }))}
                rows={keys.map((key) => ({ key, label: ADD.rowLabel(Number(key) + 1) }))}
                values={typed}
                errors={new Map(fromGrid.wrong.map((key) => [errorKey(key, 'number'), EDIT.badNumber]))}
                onChange={setTyped}
              />
              <div>
                <Button size="sm" icon={Plus} onClick={() => setLines((now) => now + 10)}>
                  {ADD.moreRows}
                </Button>
              </div>
            </>
          )}
        </TabPanel>

        {dryError && <ErrorState size="compact" title={ADD.checkFailed} error={dryError} />}

        {unknown.length > 0 && (
          <fieldset className={styles.boxes}>
            <legend>{BOXES.title}</legend>
            <p className={styles.quiet}>{BOXES.help}</p>
            {unknown.map((box) => {
              const draft = draftOf(box.name, box.building);
              const set = (part: Partial<BoxDraft>) =>
                setBoxes((now) => ({ ...now, [box.name]: { ...draft, ...part } }));
              return (
                <div key={box.name} className={styles.box}>
                  <Checkbox checked={draft.take} onChange={(event) => set({ take: event.target.checked })}>
                    {BOXES.take(box.name)} <span className={styles.quiet}>{BOXES.rows(box.rows)}</span>
                  </Checkbox>
                  <input
                    aria-label={`${BOXES.building}, ${box.name}`}
                    placeholder={BOXES.building}
                    list="cameras-add-buildings"
                    disabled={!draft.take}
                    value={draft.building}
                    onChange={(event) => set({ building: event.target.value })}
                  />
                  <input
                    aria-label={`${BOXES.hangsOn}, ${box.name}`}
                    placeholder={`${BOXES.hangsOn} ${BOXES.hangsOnHint}`}
                    list="cameras-add-switches"
                    disabled={!draft.take}
                    value={draft.hangs_on}
                    onChange={(event) => set({ hangs_on: event.target.value })}
                  />
                </div>
              );
            })}
            <datalist id="cameras-add-buildings">
              {buildings.map((name) => (
                <option key={name} value={name} />
              ))}
            </datalist>
            <datalist id="cameras-add-switches">
              {switches.data?.map((row) => (
                <option key={row.device_id} value={row.name} />
              ))}
            </datalist>
          </fieldset>
        )}

        {preview.length > 0 && (
          <Table
            aria-label={ADD.preview}
            columns={previewed}
            rows={preview}
            rowKey={(row) => row.key}
            maxHeight={280}
            empty={null}
          />
        )}

        {rows.length > 0 && (
          <div className={styles.options}>
            {read && mode === 'paste' && read.passwords > 0 && (
              <div>
                {read.logins ? (
                  <>
                    <Checkbox checked={passwords} onChange={(event) => setPasswords(event.target.checked)}>
                      {ADD.passwords(read.passwords)}
                    </Checkbox>
                    <p className={styles.quiet}>{ADD.passwordsHelp}</p>
                  </>
                ) : (
                  <p className={styles.quiet}>{ADD.passwordsDropped(read.passwords)}</p>
                )}
              </div>
            )}
            {(credentials.data?.length ?? 0) > 0 && (
              <Field label={ADD.login} hint={ADD.loginHelp}>
                <Select size="sm" value={login} onChange={(event) => setLogin(event.target.value)}>
                  <option value="">{ADD.noLogin}</option>
                  {credentials.data?.map((one) => (
                    <option key={one.id} value={one.id}>
                      {one.name}
                    </option>
                  ))}
                </Select>
              </Field>
            )}
            {read?.notice && mode === 'paste' && <p className={styles.quiet}>{read.notice}</p>}
          </div>
        )}

        {failed && (
          <ErrorState size="compact" title={failedTitle(ADD.failed, failed)} error={failed.message} />
        )}
        {progress && (
          <ProgressBar
            aria-label={ADD.running}
            value={progress.total > 0 ? (100 * progress.done) / progress.total : undefined}
          />
        )}
      </div>
    </Dialog>
  );
}

const NOBODY: readonly NewCamera[] = [];

/** The field a list is pasted into or a file dropped on. */
function ListInput({ source, onSource }: { source: Source; onSource: (source: Source) => void }) {
  const [over, setOver] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const take = (file: File | undefined) => {
    if (file) onSource({ kind: 'file', file });
  };
  return (
    <div
      className={styles.drop}
      data-over={over || undefined}
      onDragOver={(event) => {
        event.preventDefault();
        setOver(true);
      }}
      onDragLeave={(event) => {
        const box = event.currentTarget.getBoundingClientRect();
        const outside =
          event.clientX <= box.left ||
          event.clientX >= box.right ||
          event.clientY <= box.top ||
          event.clientY >= box.bottom;
        if (outside || event.target === input.current) setOver(false);
      }}
      onDrop={(event) => {
        setOver(false);
        // Dropped on the file field itself: its own `change` reads it. One
        // browser engine gives a dropped file to nothing else (see the import
        // of devices), so while something is dragged the field lies over all.
        if (event.target === input.current) return;
        event.preventDefault();
        take(event.dataTransfer.files[0]);
      }}
      onMouseMove={() => {
        // No page hears of the mouse during a drag: it has ended.
        if (over) setOver(false);
      }}
    >
      <div className={styles.dropHint}>
        <span>{source.kind === 'file' ? source.file.name : ADD.pasteHint}</span>
        <Button size="sm" icon={FileUp} onClick={() => input.current?.click()}>
          {ADD.chooseFile}
        </Button>
        <input
          ref={input}
          className={styles.file}
          type="file"
          accept=".csv,.tsv,.txt,text/*"
          tabIndex={-1}
          aria-hidden="true"
          title={ADD.chooseFile}
          onChange={(event) => {
            take(event.target.files?.[0]);
            event.target.value = '';
          }}
        />
      </div>
      <Textarea
        mono
        rows={6}
        data-autofocus
        aria-label={ADD.pasteLabel}
        placeholder={ADD.placeholder}
        value={source.kind === 'text' ? source.text : ''}
        onChange={(event) => onSource({ kind: 'text', text: event.target.value })}
      />
    </div>
  );
}

interface ResultProps {
  result: CameraAdded;
  rows: number;
  onShow: (name: string, ids: readonly string[]) => void;
  onClose: () => void;
}

/** What became of the list: counts that add up, and each of them a list. */
function Result({ result, rows, onShow, onClose }: ResultProps) {
  const added = result.added.flatMap((one) => one.device_id ?? []);
  const joined = result.joined.map((one) => one.device_id);
  const here = result.refused.flatMap((one) => one.device_id ?? []);
  const counts = [
    { text: RESULT.added(result.added.length), ids: added },
    { text: RESULT.joined(result.joined.length), ids: joined },
    { text: RESULT.refused(result.refused.length), ids: here },
  ].filter((one, index) => index === 0 || !one.text.startsWith('0 '));
  const all = [...new Set([...added, ...joined])];
  return (
    <Dialog
      open
      onClose={onClose}
      title={RESULT.title}
      footer={
        <>
          <Button onClick={onClose}>{ADD.close}</Button>
          {all.length > 0 && (
            <Button variant="primary" data-autofocus onClick={() => onShow(RESULT.rows(rows), all)}>
              {RESULT.show}
            </Button>
          )}
        </>
      }
    >
      <div className={styles.result}>
        <p className={styles.resultRows}>{RESULT.rows(rows)}</p>
        <ul className={styles.resultCounts}>
          {counts.map((one) => (
            <li key={one.text}>
              {one.ids.length > 0 ? (
                <Button size="sm" onClick={() => onShow(one.text, one.ids)}>
                  {one.text}
                </Button>
              ) : (
                <span>{one.text}</span>
              )}
            </li>
          ))}
        </ul>
        {result.logins > 0 && <p>{RESULT.logins(result.logins)}</p>}
        {result.refused.length > 0 && (
          <ul className={styles.refused}>
            {result.refused.map((one) => (
              <li key={`${one.row} ${one.field ?? ''}`}>
                <strong>{one.name || RESULT.row(one.row)}</strong> <span>{one.why}</span>
                {one.where && <span className={styles.quiet}> {one.where}</span>}
              </li>
            ))}
          </ul>
        )}
        {result.remarks.length > 0 && (
          <details>
            <summary>{RESULT.remarks(result.remarks.length)}</summary>
            <ul className={styles.refused}>
              {result.remarks.map((one, index) => (
                <li key={`${one.row} ${index}`}>
                  {RESULT.row(one.row)}: {one.why}
                </li>
              ))}
            </ul>
          </details>
        )}
        {all.length === 0 && <p className={styles.quiet}>{LIST.none}</p>}
      </div>
    </Dialog>
  );
}
