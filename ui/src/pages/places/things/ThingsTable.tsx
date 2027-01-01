/** Things as a list: what is in a place, or what has none. Every verb works on one or forty. */

import {
  Boxes,
  ClipboardCopy,
  Copy,
  DatabaseBackup,
  Download,
  Hand,
  LogOut,
  MapPin,
  PackageX,
  Plus,
  Server,
  TerminalSquare,
  Trash,
  X,
} from 'lucide-react';
import { useDeferredValue, useMemo, useRef, useState, type ReactNode } from 'react';
import { Link, useNavigate, useSearchParams } from 'react-router';
import { useHasMethod } from '@/api/hooks';
import type { Op, Ref } from '@/api/types/places/door';
import type { ContentsParams, StateWord, ThingRow } from '@/api/types/places/tree';
import { Badge } from '@/design/Badge';
import { Button } from '@/design/Button';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Icon } from '@/design/Icon';
import type { MenuEntry } from '@/design/Menu';
import { SearchInput } from '@/design/SearchInput';
import { Select } from '@/design/Select';
import { Table, type TableColumn } from '@/design/Table';
import { toast } from '@/design/Toast';
import { Toolbar, ToolbarSpacer } from '@/design/Toolbar';
import { copyText } from '@/lib/clipboard';
import { saveFile, tellSaved } from '@/lib/download';
import { formatCount, plural } from '@/lib/format';
import { useBackup } from '@/pages/devices/useCollect';
import { useDoor } from '../door/useDoor';
import { useVerbs } from '../keys/verbs';
import { askPlace } from '../place/usePlaceActions';
import { csvFile, pasteText } from '../shared/csv';
import { momentOf } from '../shared/days';
import { endDrag, startDrag } from '../shared/drag';
import { fold } from '../shared/fold';
import { GEAR_LABELS, gearIcon } from '../shared/kinds';
import { Known, knownText } from '../shared/Known';
import { above, type Placed, type Places, wayTo } from '../shared/places';
import { KeepOffMark, STATE_ORDER, STATE_WORDS, stateLine, StateText } from '../shared/state';
import { apart, listed, middle } from '../shared/text';
import { useAllRows } from '../shared/usePlaces';
import { useHeld } from '../shared/useHeld';
import { Name, Way } from '../shared/Way';
import { PutDialog } from './PutDialog';
import { ThingDrawer } from './ThingDrawer';
import { ThingForm } from './ThingForm';
import styles from './ThingsTable.module.css';
import { useTerminal } from './useTerminal';

const BELONGS = { provider: 'the provider', building: 'the building', customer: 'a customer' } as const;
/** So many terminals at once are still meant. */
const MOST_TERMINALS = 8;

export interface ThingsTableProps {
  asked: ContentsParams;
  places: Places;
  /** The place it is the list of; missing for what has none. */
  placed?: Placed;
  /** What stands there when the list is empty. */
  empty: ReactNode;
  /** More of the bar on top. */
  children?: ReactNode;
  /** What the file is called. */
  file: string;
}

const isStateWord = (text: string | null): text is StateWord => text !== null && Object.hasOwn(STATE_WORDS, text);

export function ThingsTable({ asked, places, placed, empty, children, file }: ThingsTableProps) {
  const navigate = useNavigate();
  const [params, setParams] = useSearchParams();
  const door = useDoor();
  const query = useAllRows<ThingRow>('places.contents', [asked], { also: 'devices.changed', health: true });
  const backup = useBackup();
  const canBackUp = useHasMethod('config.backup') === true;
  const openTerminal = useTerminal();
  const searchRef = useRef<HTMLInputElement>(null);
  const partRef = useRef<HTMLDivElement>(null);
  const [picked, setPicked] = useState<ReadonlySet<Ref>>(new Set());
  const [putting, setPutting] = useState<readonly { ref: Ref; name: string }[] | null>(null);
  const [adding, setAdding] = useState(false);

  const q = params.get('q') ?? '';
  const word = params.get('state');
  const kind = params.get('kind') ?? '';
  const withAside = params.get('aside') === 'yes';
  const thing = params.get('thing');
  const say = (name: string, value: string | null, replace = true) =>
    setParams(
      (before) => {
        const next = new URLSearchParams(before);
        if (value === null || value === '') next.delete(name);
        else next.set(name, value);
        return next;
      },
      { replace },
    );

  // ------------------------------------------------------------------- rows

  const all = useMemo(() => query.data ?? [], [query.data]);
  const aside = all.filter((row) => row.standing === 'retired').length;
  const wayOf = useMemo(
    () => (row: ThingRow) => {
      const at = row.place && places.byRef.get(row.place.ref);
      return at ? wayTo(at) : (row.place?.name ?? '');
    },
    [places],
  );
  const words = useDeferredValue(q);
  const filtered = useMemo(() => {
    const wanted = words.split(/\s+/).map((one) => fold(one).key).filter((one) => one !== '');
    return all.filter((row) => {
      if (row.standing === 'retired' && !withAside) return false;
      if (isStateWord(word) && row.state.word !== word) return false;
      if (kind !== '' && row.kind !== kind) return false;
      if (wanted.length === 0) return true;
      const text = fold([row.name, GEAR_LABELS[row.kind], row.model, row.at, wayOf(row)].join(' ')).key;
      return wanted.every((one) => text.includes(one));
    });
  }, [all, words, word, kind, withAside, wayOf]);
  const held = useHeld(filtered, (row) => row.ref, `${words} ${word} ${kind} ${withAside}`);
  const { rows } = held;
  const byRef = useMemo(() => new Map(rows.map((row) => [row.ref, row])), [rows]);
  // A selection only ever means what is on the screen.
  const selected = useMemo(() => new Set([...picked].filter((ref) => byRef.has(ref))), [picked, byRef]);
  const chosen = rows.filter((row) => selected.has(row.ref));
  const kinds = useMemo(
    () =>
      [...new Set(all.map((row) => row.kind))]
        .map((one) => ({ value: one as string, label: GEAR_LABELS[one] }))
        .sort((a, b) => a.label.localeCompare(b.label)),
    [all],
  );

  // ------------------------------------------------------------ what is done

  const namesOf = (many: readonly ThingRow[]) => listed(many.map((row) => row.name));
  const takeOut = (many: readonly ThingRow[]) =>
    void door.apply(
      { ops: many.map((row): Op => ({ op: 'gear.save', ref: row.ref, place: null })) },
      { title: `Take ${namesOf(many)} out of ${placed ? apart(placed.row.name) : 'its place'}` },
    );
  const retire = (many: readonly ThingRow[]) =>
    void door.apply(
      { ops: many.map((row): Op => ({ op: 'gear.retire', ref: row.ref })) },
      {
        title: `Put ${namesOf(many)} aside`,
        done: `${namesOf(many)} ${many.length === 1 ? 'is' : 'are'} put aside`,
        more: () => 'The history stays, and the name still finds it.',
      },
    );
  const remove = (many: readonly ThingRow[]) =>
    void door.apply(
      { ops: many.map((row): Op => ({ op: 'gear.remove', ref: row.ref })) },
      { title: `Remove ${namesOf(many)}`, forGood: true },
    );

  const heads = ['Name', 'State', 'Kind', 'Model', 'Ports', 'Place', 'Where', 'Known', 'Do not touch'];
  const cells = (row: ThingRow) => [
    row.name,
    stateLine(row.state),
    GEAR_LABELS[row.kind],
    row.model ?? '',
    row.ports ?? '',
    wayOf(row),
    row.at ?? '',
    row.place ? knownText(row.basis) : '',
    row.keep_off ? 'yes' : '',
  ];
  const copy = async (many: readonly ThingRow[]) => {
    const [only] = many;
    const text =
      many.length === 1 && only
        ? [only.name, wayOf(only), only.at, stateLine(only.state)].filter(Boolean).join(', ')
        : pasteText(heads, many.map(cells));
    if (await copyText(text)) toast.success('Copied', { description: plural(many.length, 'line') });
  };
  const save = (many: readonly ThingRow[]) => {
    const now = Date.now();
    tellSaved(
      saveFile(`${file} as of ${momentOf(now).replace(':', '.')}.csv`, csvFile(heads, many.map(cells)), 'text/csv;charset=utf-8'),
    );
  };

  const menu = (row: ThingRow): MenuEntry[] => {
    const many = selected.has(row.ref) && chosen.length > 1 ? chosen : [row];
    const devices = many.flatMap((one) => one.device_id ?? []);
    const isOne = many.length === 1;
    const records = many.filter((one) => one.device_id === undefined);
    return [
      ...(isOne ? ([{ label: 'Open', icon: Boxes, shortcut: 'enter', onSelect: () => say('thing', row.ref, false) }] satisfies MenuEntry[]) : []),
      { label: 'Place…', icon: MapPin, shortcut: 'p', onSelect: () => setPutting(many) },
      ...(many.some((one) => one.place)
        ? ([{ label: 'Take it out of its place', icon: LogOut, onSelect: () => takeOut(many) }] satisfies MenuEntry[])
        : []),
      ...(isOne
        ? ([
            {
              label: 'Do not touch…',
              icon: Hand,
              onSelect: () => askPlace({ ask: 'keep_off', ref: row.ref, name: row.name }),
            },
          ] satisfies MenuEntry[])
        : []),
      { label: isOne ? 'Copy as a line' : 'Copy as lines', icon: Copy, shortcut: 'y', onSelect: () => void copy(many) },
      ...(devices.length > 0
        ? ([
            { type: 'separator' },
            ...(isOne
              ? ([{ label: 'Open the device', icon: Server, onSelect: () => void navigate(`/devices/${devices[0]}`) }] satisfies MenuEntry[])
              : []),
            ...(openTerminal && devices.length <= MOST_TERMINALS
              ? ([
                  {
                    label: devices.length === 1 ? 'Terminal' : `Terminals on these ${devices.length}`,
                    icon: TerminalSquare,
                    onSelect: () => openTerminal(devices),
                  },
                ] satisfies MenuEntry[])
              : []),
            ...(canBackUp
              ? ([{ label: 'Back up', icon: DatabaseBackup, onSelect: () => backup.start(devices) }] satisfies MenuEntry[])
              : []),
          ] satisfies MenuEntry[])
        : []),
      { type: 'separator' },
      { label: 'Put aside', icon: PackageX, onSelect: () => retire(many) },
      // A device goes in the inventory, with everything that hangs on it there.
      ...(records.length === many.length
        ? ([{ label: 'Remove…', icon: Trash, tone: 'danger', onSelect: () => remove(many) }] satisfies MenuEntry[])
        : []),
    ];
  };

  useVerbs(
    [
      { key: '/', label: 'Find in this list', run: () => searchRef.current?.focus() },
      { key: 'p', label: 'Place…', run: () => chosen.length > 0 && setPutting(chosen) },
      { key: 'y', label: 'Copy as lines', run: () => void (rows.length > 0 && copy(chosen.length > 0 ? chosen : rows)) },
      ...(placed && !placed.closed ? [{ key: 'n', label: 'Add a thing here', run: () => setAdding(true) }] : []),
    ],
    { part: partRef, rank: 1 },
  );

  // ----------------------------------------------------------------- columns

  const isDeep = asked.deep === true;
  const columns = useMemo<TableColumn<ThingRow>[]>(
    () => [
      {
        id: 'name',
        header: 'Name',
        width: 180,
        required: true,
        sortValue: (row) => row.name,
        cell: (row) => {
          const many = selected.has(row.ref) ? rows.filter((one) => selected.has(one.ref)) : [row];
          return (
            <span
              className={styles.name}
              draggable
              title={row.name}
              onDragStart={(event) =>
                startDrag(
                  event,
                  { what: 'things', items: many.map((one) => ({ ref: one.ref, name: one.name })) },
                  many.map((one) => one.name).join('\n'),
                )
              }
              onDragEnd={endDrag}
            >
              <Icon icon={gearIcon(row.kind)} size={14} />
              <Link
                to={`?${new URLSearchParams([...[...params].filter(([key]) => key !== 'thing'), ['thing', row.ref]])}`}
                draggable={false}
              >
                <Name>{middle(row.name, 48)}</Name>
              </Link>
              {row.keep_off && <KeepOffMark />}
              {row.belongs && (
                <Badge variant="outline" title={`It belongs to ${BELONGS[row.belongs]}`}>
                  {row.belongs}
                </Badge>
              )}
              {row.standing && <Badge variant="outline">{row.standing === 'spare' ? 'spare' : 'put aside'}</Badge>}
            </span>
          );
        },
      },
      {
        id: 'state',
        header: 'State',
        width: 130,
        sortValue: (row) => STATE_ORDER.indexOf(row.state.word),
        cell: (row) => <StateText state={row.state} />,
      },
      {
        id: 'kind',
        header: 'Kind',
        width: 150,
        sortValue: (row) => GEAR_LABELS[row.kind],
        cell: (row) => GEAR_LABELS[row.kind],
      },
      ...(isDeep
        ? [
            {
              id: 'place',
              header: 'Place',
              width: 200,
              sortValue: wayOf,
              cell: (row: ThingRow) => {
                const at = row.place && places.byRef.get(row.place.ref);
                return at ? (
                  <span className={styles.way} title={wayTo(at)}>
                    <Known basis={row.basis} />
                    <Way names={[...above(at), at].slice(-2).map((one) => one.row.name)} />
                  </span>
                ) : (
                  <span className={styles.none}>none</span>
                );
              },
            },
          ]
        : []),
      {
        id: 'at',
        header: 'Where',
        width: 110,
        sortValue: (row) => row.at,
        cell: (row) => (row.at ? <Name>{row.at}</Name> : ''),
      },
      {
        id: 'model',
        header: 'Model',
        mono: true,
        sortValue: (row) => row.model,
        cell: (row) => row.model ?? '',
      },
      {
        id: 'ports',
        header: 'Ports',
        width: 90,
        mono: true,
        defaultHidden: true,
        sortValue: (row) => row.ports,
        cell: (row) => row.ports ?? '',
      },
    ],
    [selected, rows, params, isDeep, placed, places, wayOf],
  );

  const isFiltered = q !== '' || isStateWord(word) || kind !== '';
  const clear = () =>
    setParams(
      (before) => {
        const next = new URLSearchParams(before);
        for (const name of ['q', 'state', 'kind']) next.delete(name);
        return next;
      },
      { replace: true },
    );
  const shown = rows.filter((row) => row.standing !== 'retired').length;
  const total = all.length - aside;

  return (
    <div ref={partRef} className={styles.things}>
      <Toolbar>
        {chosen.length > 0 ? (
          <>
            <span className={styles.chosen} role="status">
              {formatCount(chosen.length)} selected
            </span>
            <Button size="sm" variant="primary" icon={MapPin} onClick={() => setPutting(chosen)}>
              Place…
            </Button>
            <Button size="sm" icon={ClipboardCopy} onClick={() => void copy(chosen)}>
              Copy
            </Button>
            <Button size="sm" icon={Download} onClick={() => save(chosen)}>
              Save as CSV
            </Button>
            <Button size="sm" icon={PackageX} onClick={() => retire(chosen)}>
              Put aside
            </Button>
            <Button size="sm" variant="ghost" icon={X} onClick={() => setPicked(new Set())}>
              Clear
            </Button>
          </>
        ) : (
          <>
            <SearchInput
              ref={searchRef}
              size="sm"
              className={styles.search}
              aria-label="Find in this list"
              placeholder="Name, kind, model, place"
              value={q}
              onChange={(text) => say('q', text)}
            />
            {children}
            <Select
              size="sm"
              className={styles.select}
              aria-label="State"
              value={isStateWord(word) ? word : ''}
              options={[
                { value: '', label: 'Any state' },
                ...STATE_ORDER.map((one) => ({ value: one, label: STATE_WORDS[one].one })),
              ]}
              onChange={(event) => say('state', event.target.value)}
            />
            {kinds.length > 1 && (
              <Select
                size="sm"
                className={styles.select}
                aria-label="Kind"
                value={kind}
                options={[{ value: '', label: 'Any kind' }, ...kinds]}
                onChange={(event) => say('kind', event.target.value)}
              />
            )}
            {aside > 0 && (
              <Button size="sm" variant="ghost" aria-pressed={withAside} onClick={() => say('aside', withAside ? null : 'yes')}>
                {withAside ? 'Hide' : 'Show'} {formatCount(aside)} put aside
              </Button>
            )}
            {placed && !placed.closed && (
              <Button size="sm" icon={Plus} onClick={() => setAdding(true)}>
                Add a thing
              </Button>
            )}
            <ToolbarSpacer />
            {held.waiting > 0 && (
              <Button size="sm" variant="ghost" onClick={held.show}>
                {formatCount(held.waiting)} new
              </Button>
            )}
            <span className={styles.count} aria-live="polite">
              {query.isPending ? 'Loading…' : isFiltered ? `${formatCount(shown)} of ${formatCount(total)}` : plural(total, 'thing')}
            </span>
            {rows.length > 0 && (
              <Button size="sm" variant="ghost" icon={Download} onClick={() => save(rows)}>
                Save as CSV
              </Button>
            )}
          </>
        )}
      </Toolbar>
      {query.isError && all.length > 0 && (
        <p className={styles.stale} role="status">
          As of {momentOf(query.dataUpdatedAt)}: the list could not be read again ({query.error.message}).
        </p>
      )}
      {query.isError && all.length === 0 ? (
        <ErrorState title="What is here could not be read" error={query.error} onRetry={() => void query.refetch()} />
      ) : (
        <div className={styles.table} {...held.busy}>
        <Table
          id="places.things"
          fill
          aria-label={placed ? `Things in ${placed.row.name}` : 'Things'}
          columns={columns}
          rows={rows}
          rowKey={(row) => row.ref}
          loading={query.isPending}
          defaultSort={{ columnId: 'name', direction: 'asc' }}
          selection={{ selected, onChange: setPicked }}
          onRowActivate={(row) => say('thing', row.ref, false)}
          rowActions={menu}
          empty={
            isFiltered ? (
              <EmptyState
                size="compact"
                icon={Boxes}
                title="Nothing here fits"
                action={
                  <Button size="sm" icon={X} onClick={clear}>
                    Show everything
                  </Button>
                }
              />
            ) : (
              empty
            )
          }
        />
        </div>
      )}
      {putting && (
        <PutDialog
          things={putting}
          places={places}
          onClose={() => setPutting(null)}
          onDone={() => {
            setPutting(null);
            setPicked(new Set());
          }}
        />
      )}
      {adding && placed && <ThingForm into={placed} places={places} onClose={() => setAdding(false)} />}
      {thing && (
        <ThingDrawer
          key={thing}
          of={thing}
          places={places}
          onClose={() => say('thing', null)}
          onPut={(row) => setPutting([row])}
        />
      )}
    </div>
  );
}
