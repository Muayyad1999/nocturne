/**
 * Monitoring → Radio links: every point-to-point link, one row each.
 *
 * Two lines to a row, the master's figure over the slave's, because the two
 * ends of a link are only worth anything side by side. A recommendation in
 * the list says what it is worth in the same cell: a trial, seen from one
 * end, resting on an assumption.
 *
 * Below the links is everything that is not one: masters with several peers,
 * radios that belong to no link, and the devices whose radios could not be
 * read. A list of radios that left those out would look complete.
 */

import { Link2, RadioTower, RefreshCw, SearchX } from 'lucide-react';
import { useMemo, useState } from 'react';
import { Link, useNavigate, useSearchParams } from 'react-router';
import type { RpcError } from '@/api/errors';
import { useHasMethod, useRpcMutation } from '@/api/hooks';
import type { RadioDeviceCoverage } from '@/api/types/monitor';
import type {
  Decision,
  EndBrief,
  Evaluation,
  LinkControl,
  LinkState,
  LinkSummary,
  NotPointToPoint,
  RadioLinksParams,
  RadioSettings,
  UnpairedRadio,
} from '@/api/types/radio';
import { Button } from '@/design/Button';
import { Card } from '@/design/Card';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Panel } from '@/design/Panel';
import { SearchInput } from '@/design/SearchInput';
import { Select } from '@/design/Select';
import { Skeleton } from '@/design/Skeleton';
import { LabPill, StatusPill } from '@/design/StatusPill';
import { Switch } from '@/design/Switch';
import { Table, type TableColumn } from '@/design/Table';
import { TimeAgo } from '@/design/TimeAgo';
import { toast } from '@/design/Toast';
import { Toolbar, ToolbarSpacer } from '@/design/Toolbar';
import { cx } from '@/lib/cx';
import { EMPTY, formatCount, formatPercent, plural } from '@/lib/format';
import { formatDateTime, formatRelative } from '@/lib/time';
import shared from '../Monitoring.module.css';
import { anyToAsk, countStates, coverageSentence, nothingReads, unread, whyNoLinks } from './coverage';
import {
  MOST_LINKS,
  useDeviceNames,
  useLastMove,
  usePlansChanges,
  useRadioLinks,
  useRadioSettings,
  useRadioStatus,
  useReadAgain,
  useTypesReadRadios,
} from './data';
import type { PairFrom } from './linkForm';
import { PairDrawer } from './PairDrawer';
import { Notices, ReadButton, Two, Unverified } from './parts';
import styles from './Radio.module.css';
import {
  airText,
  channelInFull,
  channelText,
  CONTROL,
  dbm,
  decibels,
  gainText,
  isFirstSeen,
  isOld,
  megahertz,
  MOVED_BY,
  MOVED_SHORT,
  movedFrom,
  movedTo,
  NEITHER_READ,
  ONE_SIDED,
  qualifiers,
  reachShort,
  READ_STATE,
  sentence,
  STATE,
  stateDetail,
  THE_NEED,
  UNVERIFIED,
} from './words';

const STATES = Object.keys(STATE) as LinkState[];
/** The states of a link whose channel nobody evaluates or changes. */
const STATES_OF_READING: readonly LinkState[] = ['observing', 'held'];
const CONTROLS = Object.keys(CONTROL) as LinkControl[];

/** The address of a link's page, keeping the filters it was opened from. */
export function linkSearch(search: URLSearchParams, id: string): string {
  const next = new URLSearchParams(search);
  next.set('link', id);
  return `?${next.toString()}`;
}

function oneOf<T extends string>(value: string | null, choices: readonly T[]): T | undefined {
  return choices.find((choice) => choice === value);
}

export function LinksTab() {
  const [search, setSearch] = useSearchParams();
  const [text, setText] = useState('');
  const [pairing, setPairing] = useState<{ from: PairFrom | null } | null>(null);
  const canPair = useHasMethod('radio.link.save') === true;
  const canRead = useHasMethod('radio.links.refresh') === true;
  const plans = usePlansChanges();
  const readAgain = useReadAgain();
  const status = useRadioStatus();
  const settings = useRadioSettings();
  const { devices, names } = useDeviceNames();
  const types = useTypesReadRadios();

  // In the address, so that Back from a link returns to the list it left.
  // One from elsewhere must not hide links by a filter nobody can see here.
  const states = plans ? STATES : STATES_OF_READING;
  const state = oneOf(search.get('state'), states);
  const control = plans ? oneOf(search.get('control'), CONTROLS) : undefined;
  const site = search.get('site') || undefined;
  const problems = search.get('problems') === '1';
  const setFilter = (name: string, value: string) =>
    setSearch(
      (current) => {
        const next = new URLSearchParams(current);
        if (value) next.set(name, value);
        else next.delete(name);
        return next;
      },
      { replace: true },
    );

  const filters: RadioLinksParams = {
    ...(state ? { state } : {}),
    ...(control ? { control } : {}),
    ...(site ? { site } : {}),
    ...(problems ? { problem_only: true } : {}),
  };
  const links = useRadioLinks(filters);
  const filtered = Object.keys(filters).length > 0;
  const wanted = text.trim().toLowerCase();
  const rows = useMemo(() => links.rows.filter((row) => matches(row, wanted)), [links.rows, wanted]);

  const sites = useMemo(
    () => [...new Set((devices ?? []).map((device) => device.site).filter(Boolean))].sort((a, b) => a.localeCompare(b)),
    [devices],
  );

  const clear = () => {
    setText('');
    setSearch({}, { replace: true });
  };

  if (links.error && !links.page) {
    return (
      <ErrorState title="The radio links could not be loaded" error={links.error} onRetry={links.refetch} />
    );
  }

  const coverage = links.page?.coverage.devices ?? [];
  const nothing = links.rows.length === 0 && !links.isPending && !filtered;
  // A reading nobody could answer is refused. What a filter left of the devices does not tell.
  const offersRead = canRead && types.any !== false && (filtered || !links.page || anyToAsk(coverage));
  const unverified = whichUnverified(links.rows);
  const counts = status.data;
  const stateLabel = (value: LinkState) => {
    const count = { proposal: counts?.proposals, held: counts?.held, probation: counts?.in_probation }[value as string];
    return count === undefined ? STATE[value].label : `${STATE[value].label} (${formatCount(count)})`;
  };

  return (
    <>
      <Notices
        status={status}
        nameOf={(id) => {
          const row = links.rows.find((entry) => entry.id === id);
          return (
            <Link className={shared.deviceLink} to={linkSearch(search, id)}>
              {row ? airText(row.name) : 'open the link'}
            </Link>
          );
        }}
      />

      <Toolbar className={shared.filters}>
        {!nothing && (
          <>
            <SearchInput
              className={styles.search}
              size="sm"
              aria-label="Search radio links"
              placeholder="Link, device, interface or MAC"
              value={text}
              onChange={setText}
            />
            <Select
              size="sm"
              className={styles.filter}
              aria-label="State"
              value={state ?? ''}
              onChange={(event) => setFilter('state', event.target.value)}
              options={[
                { value: '', label: 'Any state' },
                ...states.map((value) => ({ value, label: stateLabel(value) })),
              ]}
            />
            {plans && (
              <Select
                size="sm"
                className={styles.filter}
                aria-label="What Nocturne controls"
                value={control ?? ''}
                onChange={(event) => setFilter('control', event.target.value)}
                options={[
                  { value: '', label: 'Controls anything' },
                  ...CONTROLS.map((value) => ({ value, label: CONTROL[value].short })),
                ]}
              />
            )}
            {sites.length > 0 && (
              <Select
                size="sm"
                className={styles.filter}
                aria-label="Site"
                value={site ?? ''}
                onChange={(event) => setFilter('site', event.target.value)}
                options={[
                  { value: '', label: 'Every site' },
                  // A site in the address that no device has any more still says why the list is short.
                  ...[...new Set([...sites, ...(site ? [site] : [])])].map((value) => ({ value, label: value })),
                ]}
              />
            )}
            <Switch checked={problems} onChange={(event) => setFilter('problems', event.target.checked ? '1' : '')}>
              Needs a look
            </Switch>
            <span className={shared.count} aria-live="polite">
              {links.isPending ? '' : countText(rows.length, links.rows.length, counts?.links, filtered)}
            </span>
          </>
        )}
        <ToolbarSpacer />
        {canPair && (
          <Button size="sm" icon={Link2} onClick={() => setPairing({ from: null })}>
            Pair by hand…
          </Button>
        )}
        {offersRead && (
          <ReadButton label="Read the radios…" reading={readAgain} onRead={() => void readAgain.run('every device')} />
        )}
      </Toolbar>

      {links.error && links.page && (
        <p className={styles.quiet} role="status">
          The list could not be read again ({links.error.message}). What is shown is from{' '}
          <TimeAgo at={links.readAt} />.
        </p>
      )}
      {types.any === false && links.rows.length > 0 && (
        <p className={styles.quiet} role="note">
          {nothingReads(links.rows.some((row) => !neitherRead(row)))}
        </p>
      )}
      {unverified !== 'none' && <Unverified what={counts?.unverified} some={CONCERNS[unverified]} />}

      {nothing && !types.known ? (
        <Skeleton shape="block" height={200} />
      ) : nothing ? (
        // No table: ten empty columns are wider than the page, and what is
        // said in the middle of them is not in the middle of anything.
        <Card>
          <NoLinks
            coverage={coverage}
            settings={settings.data}
            typesRead={types.any}
            onRead={offersRead && !readAgain.pending ? () => void readAgain.run('every device') : undefined}
            onPair={canPair ? () => setPairing({ from: null }) : undefined}
          />
        </Card>
      ) : rows.length === 0 && !links.isPending ? (
        <Card>
          <EmptyState
            size="compact"
            icon={SearchX}
            title="No link matches"
            description={
              problems && !wanted && !state && !control && !site
                ? 'No link is held, has lost its peer or could not be read.'
                : 'No radio link passes these filters.'
            }
            action={
              <Button size="sm" onClick={clear}>
                Show every link
              </Button>
            }
          />
        </Card>
      ) : (
        <LinksTable
          rows={rows}
          loading={links.isPending}
          markUnverified={unverified === 'some'}
        />
      )}
      <Missing missing={links.missing} shown={links.rows.length} onRetry={links.refetch} />

      {links.page && (
        <>
          <Sectors rows={links.page.not_point_to_point} names={names} />
          <Unpaired
            rows={links.page.unpaired ?? []}
            names={names}
            // With no link to look at, the reasons are what the page has to say.
            open={nothing}
            onPair={canPair ? (from) => setPairing({ from }) : undefined}
          />
          <Coverage devices={coverage} gaps={links.page.gaps ?? []} names={names} />
        </>
      )}

      {pairing && <PairDrawer from={pairing.from} onClose={() => setPairing(null)} />}
    </>
  );
}

type Which = 'none' | 'all' | 'all_but_labs' | 'some';

/** Said once where it can be, so that a mark in a row means that this row is unlike its neighbours. */
function whichUnverified(rows: readonly LinkSummary[]): Which {
  if (!rows.some((row) => row.unverified)) return 'none';
  if (rows.every((row) => row.unverified)) return 'all';
  return rows.every((row) => row.unverified !== row.lab) ? 'all_but_labs' : 'some';
}

const CONCERNS: Partial<Record<Which, string>> = {
  all_but_labs: 'It concerns every link that is not in a lab.',
  some: 'It concerns the links marked unchecked.',
};

/** Everything a person may know a link by. */
function matches(row: LinkSummary, wanted: string): boolean {
  if (!wanted) return true;
  return [row.name, ...[row.master, row.slave].flatMap((end) => [end.device_name, end.interface, end.mac, end.seen_as])]
    .filter((entry) => entry != null)
    .some((entry) => entry.toLowerCase().includes(wanted));
}

function countText(shown: number, loaded: number, all: number | undefined, filtered: boolean): string {
  if (shown < loaded) return `${formatCount(shown)} of ${plural(loaded, 'link')}`;
  if (filtered && all !== undefined) return `${formatCount(loaded)} of ${plural(all, 'link')}`;
  return plural(loaded, 'link');
}

// ------------------------------------------------------------------ the rows

function LinksTable({
  rows,
  loading,
  markUnverified,
}: {
  rows: readonly LinkSummary[];
  loading: boolean;
  markUnverified: boolean;
}) {
  const [search] = useSearchParams();
  const navigate = useNavigate();
  const canEvaluate = useHasMethod('radio.evaluate') === true;
  const evaluate = useRpcMutation<Evaluation, { link_id: string }>('radio.evaluate', {
    invalidates: ['radio.'],
    errorToast: false,
  });
  /** Several can be asked for one after the other, and each is told by its name. */
  const askToEvaluate = async ({ id, name }: LinkSummary) => {
    const { ok, error } = await evaluate
      .mutateAsync({ link_id: id })
      .catch(({ message }: RpcError) => ({ ok: false, error: message }));
    if (ok) toast.success(`${airText(name)} was evaluated`);
    else toast.error(`${airText(name)} could not be evaluated`, { description: error ?? undefined });
  };
  const open = (row: LinkSummary) => void navigate({ search: linkSearch(search, row.id) });

  const columns: TableColumn<LinkSummary>[] = [
    {
      id: 'link',
      header: 'Link',
      width: 208,
      required: true,
      sortValue: (row) => row.name,
      cell: (row) => (
        <Two
          first={
            <>
              <Link className={shared.linkButton} to={{ search: linkSearch(search, row.id) }} title={airText(row.name)}>
                {airText(row.name)}
              </Link>
              {row.lab && <LabPill />}
            </>
          }
          second={<Standing row={row} />}
        />
      ),
    },
    {
      id: 'state',
      header: 'State',
      width: 246,
      sortValue: (row) => STATE_ORDER.indexOf(row.state),
      cell: (row) => <State row={row} />,
    },
    {
      id: 'ends',
      header: 'Master, then slave',
      width: 214,
      sortValue: (row) => endText(row.master),
      cell: (row) => <Two first={<End role="Master" end={row.master} />} second={<End role="Slave" end={row.slave} />} />,
    },
    {
      id: 'channel',
      header: 'Channel',
      width: 100,
      sortValue: (row) =>
        row.channel ? row.channel.control_mhz + row.channel.offset_mhz : (row.frequency_mhz ?? null),
      cell: (row) => <Air row={row} unchecked={markUnverified && row.unverified} />,
    },
    {
      id: 'signal',
      header: 'Signal',
      width: 88,
      align: 'right',
      // The end that hears worse is the one to look at first.
      sortValue: (row) => worse(row.master.signal_dbm, row.slave.signal_dbm),
      cell: (row) => <Pair row={row} of={(end) => end.signal_dbm} format={dbm} />,
    },
    {
      id: 'snr',
      header: 'SNR',
      width: 78,
      align: 'right',
      sortValue: (row) => worse(row.master.snr_db, row.slave.snr_db),
      cell: (row) => <Pair row={row} of={(end) => end.snr_db} format={decibels} />,
    },
    {
      id: 'quality',
      header: 'Quality',
      width: 94,
      align: 'right',
      sortValue: (row) => worse(row.master.quality_pct, row.slave.quality_pct),
      cell: (row) => <Pair row={row} of={(end) => end.quality_pct} format={(value) => formatPercent(value)} />,
    },
    {
      id: 'moved',
      header: 'Last move',
      width: 114,
      ...(rows.every((row) => row.last_move !== undefined)
        ? { sortValue: (row: LinkSummary) => (row.last_move && !isFirstSeen(row.last_move) ? row.last_move.at : null) }
        : {}),
      cell: (row) => <LastMove row={row} />,
    },
  ];

  return (
    <Table
      id="monitoring.radio"
      aria-label="Radio links"
      density="comfortable"
      className={styles.links}
      maxHeight="max(320px, 62vh)"
      columns={columns}
      rows={rows}
      rowKey={rowKey}
      loading={loading}
      empty={null}
      onRowActivate={open}
      rowActions={(row) => [
        { label: 'Open', onSelect: () => open(row) },
        ...(canEvaluate
          ? [
              {
                label: 'Evaluate now',
                onSelect: () => void askToEvaluate(row),
              },
            ]
          : []),
      ]}
    />
  );
}

const rowKey = (row: LinkSummary) => row.id;

/** What wants a person first. */
const STATE_ORDER: readonly LinkState[] = ['executing', 'held', 'proposal', 'probation', 'observing', 'settled'];

function worse(a: number | null | undefined, b: number | null | undefined): number | null {
  const known = [a, b].filter((value) => value != null);
  return known.length === 0 ? null : Math.min(...known);
}

function endText(end: EndBrief): string {
  return end.device_name ?? (end.seen_as ? airText(end.seen_as) : (end.mac ?? 'not named'));
}

/**
 * Which radio it is and how it is reached. Of the two, the name gives way: the
 * way decides what can be done. A radio that has not been read for a while has
 * that in its place, because the figures beside it are of then.
 */
function End({ role, end }: { role: string; end: EndBrief }) {
  const text = [endText(end), end.interface].filter(Boolean).join(' ');
  // Where nobody works out a way, that it is not known is no news of this end,
  // nor where nothing can be written that this radio cannot be.
  const reaches = useHasMethod('changes.reach') !== false;
  const plans = usePlansChanges();
  const noNews = (end.manageable === 'yes' && !reaches) || (end.manageable === 'read_only' && !plans);
  const way = noNews ? null : reachShort(end);
  const last = end.manageable !== 'not_in_inventory' && isOld(end.read_at) ? `last read ${formatRelative(end.read_at)}` : null;
  return (
    <span className={styles.radio} title={`${role}: ${[text, way, last].filter(Boolean).join(', ')}`}>
      <span className="visually-hidden">{role}: </span>
      <span className={styles.cut}>{text}</span>
      {(last ?? way) && <span className={cx(styles.way, last && styles.old)}> · {last ?? way}</span>}
    </span>
  );
}

/** Of a pair made by hand it can be that no read has seen either end. */
const neitherRead = (row: LinkSummary) => row.master.read_at == null && row.slave.read_at == null;

/** What Nocturne can do with the link, and what it knows it from. */
function Standing({ row }: { row: LinkSummary }) {
  const plans = usePlansChanges();
  const { short, detail } = CONTROL[row.control];
  const [seen, why] = neitherRead(row)
    ? ['neither end read', NEITHER_READ]
    : row.one_sided
      ? ['one end seen', ONE_SIDED]
      : [null, ''];
  // Nobody controls a link here whose changes cannot be planned.
  if (!plans) {
    return (
      <span className={styles.cut} title={why || undefined}>
        {seen ? seen.charAt(0).toUpperCase() + seen.slice(1) : 'Both ends seen'}
      </span>
    );
  }
  return (
    <span className={styles.cut} title={`${detail} ${why}`.trim()}>
      {seen ? `${short} · ${seen}` : short}
    </span>
  );
}

/** The channel, with what is to be known of it and of the figures beside it. */
function Air({ row: { channel, frequency_mhz }, unchecked }: { row: LinkSummary; unchecked: boolean }) {
  if (!channel && frequency_mhz == null) return <NotRead />;
  const marks = [unchecked ? 'unchecked' : null, channel ? null : 'width not read'].filter(Boolean).join(', ');
  const full = [
    channel ? `${channelInFull(channel)}: the centre and the width, in MHz.` : 'Only the frequency was read.',
    unchecked ? UNVERIFIED : null,
  ]
    .filter(Boolean)
    .join(' ');
  const read = <span title={full}>{channel ? channelText(channel) : megahertz(frequency_mhz)}</span>;
  if (!marks) return read;
  return (
    <Two
      first={read}
      second={
        <span className={styles.cut} title={full}>
          {marks}
        </span>
      }
    />
  );
}

function NotRead() {
  return (
    <span className={styles.absent} title="Not read, or this radio has no such figure: the link’s page says which.">
      {EMPTY}
    </span>
  );
}

function Pair({
  row,
  of,
  format,
}: {
  row: LinkSummary;
  of: (end: EndBrief) => number | null | undefined;
  format: (value: number) => string;
}) {
  const one = (end: EndBrief, role: string) => {
    const value = of(end);
    if (value == null) return <NotRead />;
    const old = isOld(end.read_at);
    return (
      <span className={old ? styles.old : undefined} title={`At the ${role}${old ? `, read ${formatRelative(end.read_at)}` : ''}`}>
        {format(value)}
      </span>
    );
  };
  return <Two align="right" first={one(row.master, 'master')} second={one(row.slave, 'slave')} />;
}

function State({ row }: { row: LinkSummary }) {
  const { label, tone } = STATE[row.state];
  const canEvaluate = useHasMethod('radio.evaluate') !== false;
  const evaluation = row.last_evaluation;
  const pill = (
    <StatusPill tone={tone} title={stateDetail(row, neitherRead(row))}>
      {label}
    </StatusPill>
  );

  // The channel and everything it may not be shown without, in one cell.
  if (row.state === 'proposal' && evaluation?.best) {
    const { short, full } = qualifiers(evaluation);
    const said = [
      `${evaluation.trial ? 'A trial of' : 'A move to'} ${channelText(evaluation.best)}, with an expected gain of ${gainText(evaluation.gain, THE_NEED)}.`,
      ...(row.control === 'slave_only' ? ['It is for whoever controls the master: Nocturne cannot write that radio.'] : []),
      ...full,
      `Evaluated ${formatRelative(evaluation.at)}.`,
    ].join(' ');
    return (
      <Two
        first={
          <>
            {pill}
            <span className={styles.cut} title={said}>
              {channelText(evaluation.best)}
              {evaluation.trial && ', a trial'}
            </span>
          </>
        }
        second={
          <span className={styles.cut} title={said}>
            {[...short, formatRelative(evaluation.at)].join(', ')}
          </span>
        }
      />
    );
  }

  const why = [...row.held_by, ...(row.problems ?? [])].map(sentence);
  const second =
    why.length > 0
      ? why.join(' ')
      : row.state === 'probation'
        ? 'Compared with the old channel'
        : evaluation
          ? `Evaluated ${formatRelative(evaluation.at)}: ${evaluation.ok ? DECIDED[evaluation.decision] : 'it failed'}`
          : canEvaluate
            ? 'Not evaluated'
            : null;
  // Two lines only where there is something to say on the second.
  if (second === null) return pill;
  return (
    <Two
      first={pill}
      second={
        <span className={styles.cut} title={second}>
          {second}
        </span>
      }
    />
  );
}

/** What the latest evaluation came to, for a link whose state is not that itself. */
const DECIDED: Record<Decision, string> = {
  proposal: 'a move is proposed',
  stay: 'stay on this channel',
  held: 'held',
};

/** From the row where the backend sends it there, else asked for: only the rows in view are. */
function LastMove({ row }: { row: LinkSummary }) {
  const asked = useLastMove(row.id, { enabled: row.last_move === undefined });
  const move = row.last_move === undefined ? asked.move : row.last_move;

  if (move === undefined) {
    return asked.error ? (
      <span className={styles.absent} title={asked.error.message}>
        Not read
      </span>
    ) : (
      <Skeleton width={80} />
    );
  }
  if (move === null) return <Two first={<span className={styles.absent}>None</span>} second="recorded" />;
  if (isFirstSeen(move)) {
    const since = `Found on ${movedTo(move)}, ${formatDateTime(move.at)}. It has not been seen to move since.`;
    return (
      <Two
        first={<span title={since}>None seen</span>}
        second={
          <span className={styles.cut} title={since}>
            since {formatRelative(move.at)}
          </span>
        }
      />
    );
  }
  return (
    <Two
      first={<TimeAgo at={move.at} />}
      second={
        <span className={styles.cut} title={`From ${movedFrom(move)} to ${movedTo(move)}, by ${MOVED_BY[move.by]}`}>
          {MOVED_SHORT[move.by]}
        </span>
      }
    />
  );
}

// ------------------------------------------------------- what the list lacks

function Missing({
  missing,
  shown,
  onRetry,
}: {
  missing: 'being_read' | 'not_read' | 'too_many' | null;
  shown: number;
  onRetry: () => void;
}) {
  if (missing === null) return null;
  return (
    <div className={shared.more} role="status">
      <span className={shared.count}>
        {missing === 'being_read'
          ? `Showing the first ${formatCount(shown)}; reading the rest.`
          : missing === 'too_many'
            ? `Showing ${formatCount(shown)} links, the most this list holds (${formatCount(MOST_LINKS)}). Choose a site to see the others.`
            : `Showing the first ${formatCount(shown)}: the rest could not be read.`}
      </span>
      {missing === 'not_read' && (
        <Button size="sm" onClick={onRetry}>
          Try again
        </Button>
      )}
    </div>
  );
}

function NoLinks({
  coverage,
  settings,
  typesRead,
  onRead,
  onPair,
}: {
  coverage: readonly RadioDeviceCoverage[];
  settings: RadioSettings | undefined;
  typesRead: boolean | undefined;
  onRead?: () => void;
  onPair?: () => void;
}) {
  const byItself = useHasMethod('monitor.radio') === true;
  const { title, description, next } = whyNoLinks(coverage, settings, { typesRead, byItself });
  return (
    <EmptyState
      size="compact"
      icon={RadioTower}
      title={title}
      description={description}
      action={
        next === 'add_devices' ? (
          <Link className={shared.deviceLink} to="/devices">
            Go to Devices
          </Link>
        ) : next === 'device_types' ? (
          <Link className={shared.deviceLink} to="/settings/device-types">
            Open the device types
          </Link>
        ) : next === 'read' && onRead ? (
          <Button size="sm" variant="primary" icon={RefreshCw} onClick={onRead}>
            Read the radios…
          </Button>
        ) : next === 'pair' && onPair ? (
          <Button size="sm" variant="primary" icon={Link2} onClick={onPair}>
            Pair two radios by hand…
          </Button>
        ) : undefined
      }
    />
  );
}

function DeviceName({ id, name, names }: { id: string; name?: string | null; names: ReadonlyMap<string, string> }) {
  return (
    <Link className={shared.cellText} to={`/devices/${encodeURIComponent(id)}`}>
      {name ?? names.get(id) ?? id}
    </Link>
  );
}

function Sectors({ rows, names }: { rows: readonly NotPointToPoint[]; names: ReadonlyMap<string, string> }) {
  if (rows.length === 0) return null;
  return (
    <Panel title="Not point-to-point" padding="none" actions={<span className={shared.count}>{formatCount(rows.length)}</span>}>
      <p className={cx(styles.quiet, styles.above)}>
        A master with several peers is a sector and not a link. Nocturne reads it and does not manage it.
      </p>
      <Table
        className={styles.inset}
        aria-label="Masters with several peers"
        columns={[
          {
            id: 'device',
            header: 'Device',
            sortValue: (row) => row.device_name ?? names.get(row.device_id) ?? row.device_id,
            cell: (row) => <DeviceName id={row.device_id} name={row.device_name} names={names} />,
          },
          { id: 'interface', header: 'Radio', mono: true, sortValue: (row) => row.interface, cell: (row) => row.interface },
          { id: 'peers', header: 'Peers', width: 120, align: 'right', sortValue: (row) => row.peers, cell: (row) => formatCount(row.peers) },
        ]}
        rows={rows}
        rowKey={(row) => `${row.device_id}:${row.interface}`}
        defaultSort={{ columnId: 'peers', direction: 'desc' }}
        maxHeight={260}
        empty={null}
      />
    </Panel>
  );
}

function Unpaired({
  rows,
  names,
  open,
  onPair,
}: {
  rows: readonly UnpairedRadio[];
  names: ReadonlyMap<string, string>;
  open: boolean;
  onPair?: (from: PairFrom) => void;
}) {
  if (rows.length === 0) return null;
  return (
    <Panel
      title="Radios that are no end of a link"
      padding="none"
      collapsible
      defaultCollapsed={!open}
      storageId="monitoring.radio.unpaired"
      actions={<span className={shared.count}>{formatCount(rows.length)}</span>}
    >
      <Table
        className={styles.inset}
        aria-label="Radios that are no end of a link"
        columns={[
          {
            id: 'device',
            header: 'Device',
            width: 200,
            sortValue: (row) => row.device_name ?? names.get(row.device_id) ?? row.device_id,
            cell: (row) => <DeviceName id={row.device_id} name={row.device_name} names={names} />,
          },
          { id: 'interface', header: 'Radio', width: 140, mono: true, sortValue: (row) => row.interface, cell: (row) => row.interface },
          { id: 'role', header: 'Role', width: 90, sortValue: (row) => row.role, cell: (row) => row.role },
          { id: 'why', header: 'Why', cell: (row) => <span title={sentence(row.why)}>{sentence(row.why)}</span> },
        ]}
        rowActions={
          onPair &&
          ((row) =>
            row.role === 'master' || row.role === 'slave'
              ? [{ label: 'Pair by hand…', onSelect: () => onPair(row) }]
              : [])
        }
        rows={rows}
        rowKey={(row) => `${row.device_id}:${row.interface}`}
        maxHeight={260}
        empty={null}
      />
    </Panel>
  );
}

function Coverage({
  devices,
  gaps,
  names,
}: {
  devices: readonly RadioDeviceCoverage[];
  gaps: readonly string[];
  names: ReadonlyMap<string, string>;
}) {
  if (devices.length === 0 && gaps.length === 0) return null;
  const rows = unread(devices);
  return (
    <Panel title="What was read" padding={rows.length > 0 ? 'none' : 'md'}>
      <div className={rows.length > 0 ? styles.above : undefined}>
        {devices.length > 0 && <p className={styles.quiet}>{coverageSentence(countStates(devices))}</p>}
        {gaps.length > 0 && (
          <ul className={cx(styles.list, styles.quiet)}>
            {gaps.map((gap) => (
              <li key={gap}>{sentence(gap)}</li>
            ))}
          </ul>
        )}
      </div>
      {rows.length > 0 && (
        <Table
          className={styles.inset}
          aria-label="Devices whose radios were not read"
          columns={[
            {
              id: 'device',
              header: 'Device',
              width: 200,
              sortValue: (row) => names.get(row.device_id) ?? row.device_id,
              cell: (row) => <DeviceName id={row.device_id} names={names} />,
            },
            { id: 'state', header: 'State', width: 270, sortValue: (row) => READ_STATE[row.state], cell: (row) => READ_STATE[row.state] },
            {
              id: 'error',
              header: 'Reason',
              cell: (row) => {
                const reason = row.error ? sentence(row.error) : row.state === 'failed' ? 'The device gave none.' : EMPTY;
                return <span title={reason}>{reason}</span>;
              },
            },
            { id: 'at', header: 'When', width: 100, align: 'right', sortValue: (row) => row.at ?? null, cell: (row) => <TimeAgo at={row.at} /> },
          ]}
          rows={rows}
          rowKey={(row) => row.device_id}
          maxHeight={260}
          empty={null}
        />
      )}
    </Panel>
  );
}
