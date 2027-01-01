/**
 * My cameras: every camera with its number, name, switch, port and building.
 *
 * The first thing that opens. It asks no camera: the port comes from the
 * tables of the switches, the building from what is written on the switch.
 */

import {
  ClipboardCopy,
  ClipboardList,
  Ellipsis,
  ExternalLink,
  MessageSquareText,
  Pencil,
  Plus,
  Router as RouterIcon,
  SearchX,
  Star,
  X,
} from 'lucide-react';
import {
  useCallback,
  useDeferredValue,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from 'react';
import { useNavigate, useSearchParams } from 'react-router';
import { useRpc } from '@/api/hooks';
import type { CameraRow } from '@/api/types/cameras/list';
import { registerCommand } from '@/app/CommandPalette';
import { usePageHeader } from '@/app/Header';
import { Page } from '@/app/Page';
import { Button, IconButton } from '@/design/Button';
import { DropdownMenu } from '@/design/DropdownMenu';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import type { MenuEntry } from '@/design/Menu';
import { SearchInput } from '@/design/SearchInput';
import { Select } from '@/design/Select';
import { Skeleton } from '@/design/Skeleton';
import { Table, type TableGroups, type TableView } from '@/design/Table';
import { toast } from '@/design/Toast';
import { Toolbar, ToolbarSpacer } from '@/design/Toolbar';
import { download } from '@/lib/download';
import { allowsGlobalShortcuts, isEditableTarget, matchesShortcut } from '@/lib/keyboard';
import { AddDialog } from '../add/AddDialog';
import { BoxDialog } from '../add/BoxDialog';
import { FirstSteps } from '../first/FirstSteps';
import { copyAndSay } from '../frame/Copy';
import { useCameras, useSaving } from '../frame/data';
import { BAR, COLUMNS } from '../frame/parts';
import { present, type BarButton } from '../frame/registry';
import { useNarrow } from '../frame/useNarrow';
import { useOffers } from '../offers';
import {
  COLUMN,
  countLine,
  carrierLine,
  EXPORT,
  GROUP,
  GROUP_BY,
  LIST,
  ROW,
  SELECTION,
  type GroupBy,
} from '../words/list';
import { Cards } from './Cards';
import { underHeadings } from './columns';
import { useChosenList } from './chosen';
import { CountingLine } from './CountingLine';
import { sheetOf } from './export';
import { BY, filterOf, groupByOf, isFiltered, paramsOf, partsOf, withPart, type Filter } from './filter';
import { groupOf, groupsOf } from './group';
import { KeepDialog } from './KeepDialog';
import { PasteSelection } from './PasteSelection';
import { PlaceSelect, PlaceTree } from './PlaceTree';
import styles from './List.module.css';

const rowKey = (row: CameraRow) => row.device_id;

export default function CameraListPage() {
  const [search, setSearch] = useSearchParams();
  const navigate = useNavigate();
  const narrow = useNarrow();
  const methods = useRpc<string[]>('app.methods');

  const filter = useMemo(() => filterOf(search), [search]);
  const by = groupByOf(search);
  const chosen = useChosenList(filter.shown);
  const [typed, setTyped] = useState(filter.q ?? '');
  // The field is ahead of the list by what one types; the list follows.
  const query = useDeferredValue(typed);
  const params = useMemo(
    () => paramsOf({ ...filter, q: query }, chosen?.ids),
    [filter, query, chosen],
  );
  const list = useCameras(params);
  const rows = useMemo(() => list.data?.rows ?? [], [list.data]);
  const coverage = list.data?.coverage;
  const facets = list.data?.facets;
  const everything = facets?.kinds.reduce((sum, kind) => sum + kind.count, 0);

  const change = useCallback(
    (next: URLSearchParams) => setSearch(next, { replace: true }),
    [setSearch],
  );
  const part = (key: keyof Filter, value: string | null) => change(withPart(search, key, value));
  // An address that was opened, or *Back*, says what is searched for.
  const address = filter.q ?? '';
  const [lastAddress, setLastAddress] = useState(address);
  if (address !== lastAddress) {
    setLastAddress(address);
    setTyped(address);
  }
  const type = (text: string) => {
    setTyped(text);
    setLastAddress(text);
    part('q', text === '' ? null : text);
  };
  const clear = () => {
    setTyped('');
    setLastAddress('');
    change(new URLSearchParams(by === 'place' ? {} : { [BY]: by }));
  };

  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const [dialog, setDialog] = useState<BarButton | 'add' | 'paste' | 'keep' | null>(null);
  const [view, setView] = useState<TableView>({ columns: [], keys: [] });
  const searchField = useRef<HTMLInputElement>(null);
  const { undo } = useSaving();
  const offers = useOffers();

  usePageHeader({ title: LIST.title });

  const columns = useMemo(() => present(COLUMNS, methods.data), [methods.data]);
  const buttons = present(BAR, methods.data);

  const nameOf = useCallback(
    (id: string) => facets?.on.find((carrier) => carrier.device_id === id)?.name,
    [facets],
  );
  // While somebody searches, the best hit is on top and not the first building.
  const grouped = by !== 'none' && !query.trim();
  const shownColumns = useMemo(
    () => (grouped && by === 'place' ? underHeadings(columns) : columns),
    [grouped, by, columns],
  );
  const groups = useMemo(() => {
    if (!grouped) return undefined;
    const found = groupsOf(rows, by, nameOf);
    const groups: TableGroups<CameraRow> = {
      of: (row) => groupOf(row, by, nameOf).key,
      order: [...found.keys()],
      label: (key) => [found.get(key)?.title, found.get(key)?.sub].filter(Boolean).join(', '),
      heading: (key, members) => {
        const group = found.get(key);
        const line = by === 'place' ? carrierLine(members) : '';
        return (
          <span className={styles.heading}>
            <span className={styles.headingTitle}>{group?.title}</span>
            {group?.sub && <span>{group.sub}</span>}
            <span className={styles.muted} dir="auto">
              {countLine(members.length, undefined)}
            </span>
            {line && <span className={styles.headingLine} dir="auto">{line}</span>}
          </span>
        );
      },
    };
    return groups;
  }, [grouped, rows, by, nameOf]);

  // What a filter hides stays selected, and the bar counts it. So the rows are
  // kept as they were read last, until all of them are read again: then those
  // that are gone from the inventory are in no selection any more.
  const known = useRef(new Map<string, CameraRow>());
  const whole = list.data !== undefined && !list.isPlaceholderData && !isFiltered(filter) && !query.trim();
  if (whole) known.current = new Map(rows.map((row) => [row.device_id, row]));
  else for (const row of rows) known.current.set(row.device_id, row);
  const shownIds = useMemo(() => new Set(rows.map(rowKey)), [rows]);
  const selectedRows = [...selected].flatMap((id) => known.current.get(id) ?? []);
  const hidden = selectedRows.filter((row) => !shownIds.has(row.device_id)).length;

  const exportList = useCallback(
    (only: ReadonlySet<string> | null) => {
      if (rows.length === 0) {
        toast.info(EXPORT.none);
        return;
      }
      download(EXPORT.file, sheetOf(rows, columns, view, only), 'text/csv;charset=utf-8');
    },
    [rows, columns, view],
  );

  const rowActions = (row: CameraRow): MenuEntry[] => [
    { label: ROW.open, onSelect: () => void navigate(`/cameras/c/${row.device_id}`) },
    { label: ROW.edit, icon: Pencil, onSelect: () => void navigate(`/cameras/c/${row.device_id}?edit=1`) },
    ...(row.where.offers ?? []).map((offer) => ({ label: offer.label, onSelect: () => void offers.run(offer) })),
    { type: 'separator' },
    {
      label: ROW.copySentence,
      icon: MessageSquareText,
      onSelect: () => void copyAndSay(ROW.copySentence, row.sentence),
    },
    ...(row.address
      ? [
          {
            label: ROW.copyAddress,
            icon: ClipboardCopy,
            onSelect: () => void copyAndSay(COLUMN.address, row.address ?? ''),
          },
        ]
      : []),
    { label: ROW.openDevice, icon: ExternalLink, onSelect: () => void navigate(`/devices/${row.device_id}`) },
  ];

  // ------------------------------------------------------------------- keys
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || !allowsGlobalShortcuts(event.target) || isEditableTarget(event.target)) return;
      if (dialog !== null || document.querySelector('[aria-modal="true"]')) return;
      if (matchesShortcut(event, '/')) searchField.current?.focus();
      else if (matchesShortcut(event, 'mod+a')) setSelected(new Set(shownIds));
      else if (matchesShortcut(event, 'mod+z')) void undo();
      else if (matchesShortcut(event, 'escape') && selected.size > 0) setSelected(new Set());
      else return;
      event.preventDefault();
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  });

  useEffect(() => {
    const undoAll = [
      registerCommand({ id: 'cameras.add', title: LIST.add, group: LIST.title, icon: Plus, run: () => setDialog('add') }),
      registerCommand({
        id: 'cameras.paste',
        title: SELECTION.pasteTitle,
        group: LIST.title,
        icon: ClipboardList,
        run: () => setDialog('paste'),
      }),
    ];
    return () => undoAll.forEach((take) => take());
  }, []);

  // ------------------------------------------------------------------ parts
  const box = search.get('box');
  const closeBox = () => {
    const next = new URLSearchParams(search);
    next.delete('box');
    next.delete('port');
    change(next);
  };

  const dialogs = (
    <>
      {dialog === 'add' && <AddDialog onClose={() => setDialog(null)} />}
      {dialog === 'paste' && (
        <PasteSelection
          onClose={() => setDialog(null)}
          onFound={(found) => {
            for (const row of found) known.current.set(row.device_id, row);
            setSelected(new Set(found.map(rowKey)));
          }}
        />
      )}
      {dialog === 'keep' && (
        <KeepDialog rows={selectedRows} search={search} onClose={() => setDialog(null)} />
      )}
      {dialog !== null && typeof dialog === 'object' && (
        <dialog.Dialog rows={selectedRows} onClose={() => setDialog(null)} />
      )}
      {box && <BoxDialog device={box} port={search.get('port') ?? undefined} onClose={closeBox} />}
    </>
  );

  // The dialogs stand beside the screen and not in it: taking in the first
  // list turns the first steps into the list, and its result must survive that.
  const withDialogs = (screen: ReactNode) => (
    <>
      {screen}
      {dialogs}
    </>
  );

  if (list.isError && !list.data) {
    return withDialogs(
      <Page>
        <ErrorState title={LIST.loadFailed} error={list.error} onRetry={() => void list.refetch()} />
      </Page>,
    );
  }

  if (everything === 0 && !isFiltered(filter) && !list.isPlaceholderData) {
    return withDialogs(
      <Page>
        <FirstSteps onAdd={() => setDialog('add')} />
      </Page>,
    );
  }

  const parts = partsOf(
    filter,
    facets,
    coverage?.groups.find((group) => group.group === filter.group)?.text,
    chosen?.name,
  );
  const pick = ({ place, on }: { place?: string; on?: string }) => {
    const next = new URLSearchParams(search);
    for (const key of ['place', 'on', 'group', 'shown']) next.delete(key);
    if (place !== undefined) next.set('place', place);
    if (on) next.set('on', on);
    change(next);
  };

  const empty = (
    <EmptyState
      size="compact"
      icon={SearchX}
      title={LIST.none}
      description={LIST.noneWhy}
      action={<Button onClick={clear}>{LIST.clear}</Button>}
    />
  );

  return withDialogs(
    <Page className={styles.page}>
      <Toolbar>
        <SearchInput
          ref={searchField}
          size="sm"
          className={styles.search}
          aria-label={LIST.search}
          placeholder={LIST.searchHint}
          value={typed}
          onChange={type}
        />
        {narrow && <PlaceSelect facets={facets} total={everything ?? 0} filter={filter} onPick={pick} />}
        <Select
          size="sm"
          className={styles.by}
          aria-label={GROUP.by}
          value={by}
          options={GROUP_BY.map((one) => ({ value: one.value, label: `${GROUP.by}: ${one.label}` }))}
          onChange={(event) => {
            const value = event.target.value as GroupBy;
            change(withPart(search, BY, value === 'place' ? null : value));
          }}
        />
        <span className={styles.count} dir="auto" role="status">
          {list.data ? countLine(list.data.total, everything) : ''}
        </span>
        <ToolbarSpacer />
        <DropdownMenu
          aria-label={LIST.title}
          placement="bottom-end"
          trigger={<IconButton icon={Ellipsis} aria-label={LIST.title} tooltip={false} />}
          items={[
            { label: SELECTION.paste, icon: ClipboardList, onSelect: () => setDialog('paste') },
            {
              label: SELECTION.keep,
              icon: Star,
              disabled: !isFiltered(filter) || Boolean(filter.shown),
              onSelect: () => setDialog('keep'),
            },
            { label: SELECTION.export, icon: ClipboardCopy, onSelect: () => exportList(null) },
          ]}
        />
        <Button icon={RouterIcon} onClick={() => void navigate('/cameras/first')}>
          {LIST.switches}
        </Button>
        <Button variant="primary" icon={Plus} onClick={() => setDialog('add')}>
          {LIST.add}
        </Button>
      </Toolbar>

      {coverage && list.data && (
        <CountingLine
          coverage={coverage}
          reading={list.data.reading}
          active={filter.group}
          onGroup={(group) => part('group', group)}
        />
      )}
      {!list.data && <Skeleton height={44} shape="block" />}

      {parts.length > 0 && (
        <div className={styles.parts} role="group" aria-label={LIST.filters}>
          {parts.map((one) => (
            <button
              key={one.key}
              type="button"
              className={styles.part}
              aria-label={LIST.clearOne(one.text)}
              onClick={() => part(one.key, null)}
            >
              <span className={styles.cut}>{one.text}</span>
              <X size={12} aria-hidden="true" />
            </button>
          ))}
          <Button size="sm" variant="ghost" onClick={clear}>
            {LIST.clear}
          </Button>
        </div>
      )}

      {selected.size > 0 && (
        <div className={styles.bar} role="toolbar" aria-label={SELECTION.count(selected.size)}>
          <span className={styles.barCount} role="status">
            {SELECTION.count(selected.size)}
            {hidden > 0 && <span className={styles.muted}> · {SELECTION.hidden(hidden)}</span>}
          </span>
          {buttons.map((button) => (
            <Button key={button.id} size="sm" icon={button.icon} onClick={() => setDialog(button)}>
              {button.label}
            </Button>
          ))}
          <Button size="sm" icon={Star} onClick={() => setDialog('keep')}>
            {SELECTION.keep}
          </Button>
          <Button size="sm" icon={ClipboardCopy} onClick={() => exportList(selected)}>
            {SELECTION.export}
          </Button>
          <ToolbarSpacer />
          <Button size="sm" variant="ghost" onClick={() => setSelected(new Set())}>
            {SELECTION.clear}
          </Button>
        </div>
      )}

      <div className={styles.body} data-stale={list.isPlaceholderData || undefined}>
        {!narrow && (
          <PlaceTree
            facets={facets}
            total={everything ?? 0}
            filter={filter}
            onPick={pick}
            onKept={(kept) => change(new URLSearchParams(kept))}
          />
        )}
        {narrow ? (
          <Cards
            rows={rows}
            groups={groups}
            loading={list.isPending}
            selected={selected}
            onSelect={setSelected}
            empty={empty}
          />
        ) : (
          <Table
            id="cameras"
            className={styles.table}
            aria-label={LIST.table}
            density="comfortable"
            columns={shownColumns}
            rows={rows}
            rowKey={rowKey}
            groups={groups}
            steady={JSON.stringify([params, by])}
            onView={setView}
            loading={list.isPending}
            fill
            selection={{ selected, onChange: setSelected }}
            onRowActivate={(row) => void navigate(`/cameras/c/${row.device_id}`)}
            rowActions={rowActions}
            empty={empty}
          />
        )}
      </div>
    </Page>,
  );
}
