/** The history: one line a step, when, who, what. Enter shows it before and after. */

import { useInfiniteQuery, useQueryClient } from '@tanstack/react-query';
import { ChevronRight, ClipboardCopy, Download, Ellipsis, History as HistoryIcon, Undo2, X } from 'lucide-react';
import { useMemo, useState } from 'react';
import { Link, useSearchParams } from 'react-router';
import { rpc } from '@/api/client';
import type { RpcError } from '@/api/errors';
import { invalidateMethods, useEvent, useRpc } from '@/api/hooks';
import type { RefKind } from '@/api/types/places/door';
import type { HistoryPage, HistoryParams, HistoryRow } from '@/api/types/places/history';
import type { ThingRow } from '@/api/types/places/tree';
import { Badge } from '@/design/Badge';
import { Button, IconButton } from '@/design/Button';
import { confirm } from '@/design/Dialog';
import { DropdownMenu } from '@/design/DropdownMenu';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Icon } from '@/design/Icon';
import { Input } from '@/design/Input';
import { Select } from '@/design/Select';
import { Skeleton } from '@/design/Skeleton';
import { toast } from '@/design/Toast';
import { Toolbar, ToolbarSpacer } from '@/design/Toolbar';
import { copyText } from '@/lib/clipboard';
import { saveFile, tellSaved } from '@/lib/download';
import { formatCount, plural } from '@/lib/format';
import { useDoor } from '../door/useDoor';
import { useContacts } from '../people/PersonField';
import { csvFile, pasteText } from '../shared/csv';
import { dayOf, momentOf } from '../shared/days';
import { placePath } from '../shared/doors';
import type { Placed, Places } from '../shared/places';
import { apart, listed } from '../shared/text';
import { useHeld, wroteMyself } from '../shared/useHeld';
import { allRows, useAllRows } from '../shared/usePlaces';
import { useSettings } from '../shared/useSettings';
import { Name } from '../shared/Way';
import styles from './Steps.module.css';
import { asLine, HOW_WORDS, LINE_HEADS } from './lines';
import { toTakeBack, undoFrom } from './undoFrom';
import { differences, type Words } from './values';

const PAGE = 50;

const KINDS: readonly { value: RefKind; label: string }[] = [
  { value: 'place', label: 'Places' },
  { value: 'gear', label: 'Things' },
  { value: 'contact', label: 'People' },
  { value: 'cable', label: 'Cables' },
];

export interface StepsProps {
  places: Places;
  /** Of this place and what is in it; missing: of everything. */
  placed?: Placed;
}

/** The first moment of a day a date field says, here and not in UTC. */
function startOfDay(field: string): number | undefined {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(field);
  if (!match) return undefined;
  const at = new Date(Number(match[1]), Number(match[2]) - 1, Number(match[3])).getTime();
  return Number.isFinite(at) ? at : undefined;
}

export function Steps({ places, placed }: StepsProps) {
  const queryClient = useQueryClient();
  const door = useDoor();
  const [params, setParams] = useSearchParams();
  const by = params.get('by') ?? '';
  const day = params.get('since') ?? '';
  const kind = params.get('what') ?? '';
  const opened = Number(params.get('step') ?? Number.NaN);
  const [working, setWorking] = useState<string | null>(null);
  const say = (name: string, value: string) =>
    setParams(
      (before) => {
        const next = new URLSearchParams(before);
        if (value === '') next.delete(name);
        else next.set(name, value);
        return next;
      },
      { replace: true },
    );

  const since = startOfDay(day);
  const asked: HistoryParams = {
    ...(placed ? { ref: placed.row.ref } : {}),
    ...(by ? { by } : {}),
    ...(since === undefined ? {} : { since }),
    ...(KINDS.some((one) => one.value === kind) ? { kinds: [kind as RefKind] } : {}),
  };
  const queryKey = ['places.history', { pages: asked }];
  const query = useInfiniteQuery<HistoryPage, RpcError, { pages: HistoryPage[] }, typeof queryKey, string | undefined>({
    queryKey,
    queryFn: ({ pageParam }) =>
      rpc<HistoryPage>('places.history', { ...asked, limit: PAGE, ...(pageParam ? { cursor: pageParam } : {}) }),
    initialPageParam: undefined,
    getNextPageParam: (last) => last.next,
  });
  useEvent('places.changed', () => void queryClient.invalidateQueries({ queryKey: ['places.history'] }));

  const loaded = useMemo(() => query.data?.pages.flatMap((page) => page.rows) ?? [], [query.data]);
  const held = useHeld(loaded, (row) => String(row.step), `${JSON.stringify(asked)} ${query.data?.pages.length ?? 0}`);
  const { rows } = held;
  // Whoever did something in what is loaded; who is chosen stays among them.
  const everybody = useRpc<HistoryPage>(
    'places.history',
    { ...(placed ? { ref: placed.row.ref } : {}), limit: 500 },
    { invalidateOn: ['places.changed'] },
  );
  const people = useMemo(
    () => [...new Map((everybody.data?.rows ?? []).map((row) => [row.by.id, row.by.name])).entries()],
    [everybody.data],
  );
  const isFiltered = by !== '' || day !== '' || kind !== '';

  const takeBackFrom = async (from: HistoryRow) => {
    if (working) return;
    setWorking('Looking what there is…');
    let back: HistoryRow[];
    try {
      const all = await allRows<HistoryRow>('places.history', placed ? { ref: placed.row.ref } : {});
      back = toTakeBack(all, from.step);
    } catch (error) {
      setWorking(null);
      toast.error('Nothing was taken back', { description: (error as RpcError).message });
      return;
    }
    setWorking(null);
    if (back.length === 0) {
      toast.info('There is nothing to take back', { description: 'Every step from here on was taken back already.' });
      return;
    }
    const where = placed ? ` in ${apart(placed.row.name)}` : '';
    const yes = await confirm({
      title: `Take back ${plural(back.length, 'step')}?`,
      description: `Everything from ${momentOf(from.at)} on${where}, the last one first: ${listed(back.map((row) => row.title), 4)}.${placed ? ' A step that changed something elsewhere too is taken back there as well.' : ''} Each can be done again from here.`,
      confirmLabel: 'Take back',
    });
    if (!yes) return;
    setWorking(`Taking back 0 of ${back.length}…`);
    const result = await undoFrom(back, (done) => setWorking(`Taking back ${done} of ${back.length}…`));
    setWorking(null);
    await invalidateMethods(queryClient, ['places.', 'devices.']);
    wroteMyself();
    if (!result.stopped) toast.success(`${plural(result.done.length, 'step')} taken back`);
    else {
      toast.warning(`${formatCount(result.done.length)} of ${formatCount(back.length)} taken back`, {
        description: `“${result.stopped.row.title}” stays, and what was before it. ${result.stopped.why}.`,
      });
    }
  };

  /** The whole list as it is filtered, not only what was scrolled to. */
  const take = async (how: 'copy' | 'save') => {
    setWorking('Reading the whole list…');
    try {
      const lines = (await allRows<HistoryRow>('places.history', asked)).map(asLine);
      if (how === 'copy') {
        if (await copyText(pasteText(LINE_HEADS, lines))) toast.success('Copied', { description: plural(lines.length, 'step') });
      } else {
        const name = `History${placed ? ` of ${placed.row.name}` : ''} as of ${momentOf(Date.now()).replace(':', '.')}.csv`;
        tellSaved(saveFile(name, csvFile(LINE_HEADS, lines), 'text/csv;charset=utf-8'));
      }
    } catch (error) {
      toast.error('The list could not be read to its end', { description: (error as RpcError).message });
    }
    setWorking(null);
  };

  let lastDay = '';
  return (
    <div className={styles.history}>
      <Toolbar>
        <Select
          size="sm"
          className={styles.select}
          aria-label="Who"
          value={by}
          options={[{ value: '', label: 'Everybody' }, ...people.map(([id, name]) => ({ value: id, label: name }))]}
          onChange={(event) => say('by', event.target.value)}
        />
        <Select
          size="sm"
          className={styles.select}
          aria-label="What"
          value={kind}
          options={[{ value: '', label: 'Everything' }, ...KINDS]}
          onChange={(event) => say('what', event.target.value)}
        />
        <label className={styles.since}>
          Since
          <Input size="sm" type="date" value={day} onChange={(event) => say('since', event.target.value)} />
        </label>
        {isFiltered && (
          <Button
            size="sm"
            variant="ghost"
            icon={X}
            onClick={() =>
              setParams(
                (before) => {
                  const next = new URLSearchParams(before);
                  for (const name of ['by', 'what', 'since']) next.delete(name);
                  return next;
                },
                { replace: true },
              )
            }
          >
            Clear
          </Button>
        )}
        {working && <span role="status">{working}</span>}
        <ToolbarSpacer />
        {held.waiting > 0 && (
          <Button size="sm" variant="ghost" onClick={held.show}>
            {formatCount(held.waiting)} new
          </Button>
        )}
        {rows.length > 0 && (
          <>
            <Button size="sm" variant="ghost" icon={ClipboardCopy} disabled={working !== null} onClick={() => void take('copy')}>
              Copy
            </Button>
            <Button size="sm" variant="ghost" icon={Download} disabled={working !== null} onClick={() => void take('save')}>
              Save as CSV
            </Button>
          </>
        )}
      </Toolbar>
      {query.isError && rows.length > 0 && (
        <p className={styles.stale} role="status">
          As of {momentOf(query.dataUpdatedAt)}: the history could not be read again ({query.error.message}).
        </p>
      )}
      {query.isError && rows.length === 0 ? (
        <ErrorState title="The history could not be read" error={query.error} onRetry={() => void query.refetch()} />
      ) : query.isPending ? (
        <Skeleton height={240} />
      ) : rows.length === 0 ? (
        <EmptyState
          size="compact"
          icon={HistoryIcon}
          title={isFiltered ? 'Nobody did such a thing' : 'Nothing was written yet'}
          description={isFiltered ? 'Of this person, kind and time there is no step.' : 'Each change will stand here with who, when and what, and can be taken back.'}
        />
      ) : (
        <ol className={styles.steps} {...held.busy}>
          {rows.map((row) => {
            const today = dayOf(row.at);
            const isNewDay = today !== lastDay;
            lastDay = today;
            const isOpen = row.step === opened;
            return (
              <li key={row.step}>
                {isNewDay && <h3 className={styles.day}>{today}</h3>}
                <div className={styles.step} data-undone={row.undone_by !== undefined || undefined}>
                  <button
                    type="button"
                    className={styles.open}
                    aria-expanded={isOpen}
                    onClick={() => say('step', isOpen ? '' : String(row.step))}
                  >
                    <Icon icon={ChevronRight} size={14} className={styles.chevron} />
                    <span className={styles.time}>{momentOf(row.at).split(', ')[1]}</span>
                    <span className={styles.who}>
                      <Name>{row.by.name}</Name>
                    </span>
                    <span className={styles.title}>{row.title}</span>
                  </button>
                  <span className={styles.end}>
                    {HOW_WORDS[row.how] && <span className={styles.quiet}>{HOW_WORDS[row.how]}</span>}
                    {row.undone_by !== undefined && <Badge variant="outline">taken back</Badge>}
                    <span className={styles.quiet}>{plural(row.count, 'record')}</span>
                    {row.can_undo ? (
                      <Button size="sm" variant="ghost" icon={Undo2} onClick={() => void door.undo(row.step, row.title)}>
                        Undo
                      </Button>
                    ) : null}
                    <DropdownMenu
                      aria-label={`What can be done with “${row.title}”`}
                      items={[
                        {
                          label: placed ? 'Undo everything from here on in this place…' : 'Undo everything from here on…',
                          icon: Undo2,
                          disabled: working !== null,
                          onSelect: () => void takeBackFrom(row),
                        },
                      ]}
                      placement="bottom-end"
                      trigger={<IconButton size="sm" icon={Ellipsis} aria-label={`What can be done with “${row.title}”`} />}
                    />
                  </span>
                </div>
                {isOpen && <StepDetail row={row} places={places} />}
              </li>
            );
          })}
        </ol>
      )}
      {query.hasNextPage && (
        <Button className={styles.more} loading={query.isFetchingNextPage} onClick={() => void query.fetchNextPage()}>
          Show older ones
        </Button>
      )}
    </div>
  );
}

/** Each record of the step, what it said before beside what it says after. */
function StepDetail({ row, places }: { row: HistoryRow; places: Places }) {
  const detail = useRpc<HistoryPage>('places.history', { step: row.step });
  const contacts = useContacts();
  const settings = useSettings();
  const names = useMemo(() => {
    const known = new Map<string, string>(contacts.rows.map((one) => [one.ref, one.name]));
    for (const placed of places.all) known.set(placed.row.ref, placed.row.name);
    for (const one of row.refs) if (!known.has(one.ref)) known.set(one.ref, one.name);
    return known;
  }, [contacts.rows, places, row.refs]);
  // A cable names what it hangs on by its `Ref`; that thing is none of the
  // records of the step. Its name is looked up only where one is missing.
  const wantsThings = useMemo(
    () => [...JSON.stringify(detail.data?.changes ?? []).matchAll(/"(?:gear|port):([^|"]+)/g)].some((found) => !names.has(`gear:${found[1]}`)),
    [detail.data, names],
  );
  const things = useAllRows<ThingRow>('places.contents', [{}], { enabled: wantsThings });
  const thingNames = useMemo(() => new Map(things.data?.map((thing) => [thing.ref, thing.name])), [things.data]);
  const words: Words = {
    nameOf: (ref) => {
      const name = names.get(ref) ?? thingNames.get(ref);
      if (name !== undefined) return name;
      // Not read is not gone.
      const list = ref.startsWith('gear:') ? things : ref.startsWith('contact:') ? contacts : null;
      if (list?.error) return 'something whose name could not be read';
      return list && (list === contacts ? !contacts.isReady : things.data === undefined) ? '…' : undefined;
    },
    own: settings?.fields ?? [],
    uses: settings?.uses ?? [],
  };

  if (detail.isError) {
    return (
      <div className={styles.detail}>
        <ErrorState size="compact" title="Not read" error={detail.error} onRetry={() => void detail.refetch()} />
      </div>
    );
  }
  if (!detail.data) return <Skeleton height={60} />;
  const { changes } = detail.data;
  return (
    <div className={styles.detail}>
      {row.why_not && <p className={styles.quiet}>It cannot be taken back: {row.why_not}.</p>}
      {row.written_at !== undefined && <p className={styles.quiet}>Written down later, {momentOf(row.written_at)}.</p>}
      {changes === undefined ? (
        <p>What it changed is not kept any more: {listed(row.refs.map((one) => one.name), 10)}.</p>
      ) : (
        changes.map((change) => {
          const lines = differences(change, words);
          const at = places.byRef.get(change.ref);
          return (
            <section key={change.ref} className={styles.record} aria-label={change.name}>
              <h4>
                {at ? (
                  <Link to={placePath(at.row.id)}>
                    <Name>{change.name}</Name>
                  </Link>
                ) : (
                  <Name>{change.name}</Name>
                )}{' '}
                <span className={styles.quiet}>{!change.before ? 'new' : !change.after ? 'removed' : ''}</span>
              </h4>
              {lines.length > 0 && (
                <table>
                  <thead>
                    <tr>
                      <th scope="col">Field</th>
                      <th scope="col">Before</th>
                      <th scope="col">After</th>
                    </tr>
                  </thead>
                  <tbody>
                    {lines.map((line) => (
                      <tr key={line.field}>
                        <th scope="row">{line.field}</th>
                        <td>{line.before ? <bdi>{line.before}</bdi> : <span className={styles.quiet}>nothing</span>}</td>
                        <td>{line.after ? <bdi>{line.after}</bdi> : <span className={styles.quiet}>nothing</span>}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}
            </section>
          );
        })
      )}
      {changes !== undefined && row.count > changes.length && (
        <p className={styles.quiet}>
          These are {formatCount(changes.length)} of {formatCount(row.count)}.
        </p>
      )}
    </div>
  );
}
