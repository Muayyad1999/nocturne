/**
 * What the radio screens read, and how they ask for a change.
 *
 * Every read follows the backend's events. The one thing done differently
 * from the other tabs is how often: at noon every link is evaluated in turn
 * and each says so, and a list that started over at each of those events
 * would not finish being read before the last of them.
 */

import {
  keepPreviousData,
  useInfiniteQuery,
  useQuery,
  useQueryClient,
  type InfiniteData,
  type QueryKey,
} from '@tanstack/react-query';
import { useEffect, useEffectEvent, useMemo, useState } from 'react';
import { useNavigate } from 'react-router';
import { rpc, subscribe, type AppEvent } from '@/api/client';
import type { RpcError } from '@/api/errors';
import { invalidateMethods, useHasMethod, useRpc, useRpcMutation } from '@/api/hooks';
import type { DeviceRow, Job, ProfileList } from '@/api/types/core';
import type { JobStarted } from '@/api/types/monitor';
import type {
  LedgerGuard,
  LinkDetail,
  LinkSummary,
  Move,
  RadioChange,
  RadioLinksPage,
  RadioLinksParams,
  RadioPage,
  RadioRefreshParams,
  RadioRefreshProblem,
  RadioRefreshResult,
  RadioSettings,
  RadioStatusSummary,
  Survey,
} from '@/api/types/radio';
import { confirm } from '@/design/Dialog';
import { toast } from '@/design/Toast';
import { plural } from '@/lib/format';
import { useDevices } from '../data';
import { airText } from './words';

/** Every event that changes what the feature says about its links. */
const LINK_EVENTS = [
  'radio.link.changed',
  'radio.state',
  'radio.evaluated',
  'radio.survey.stored',
  'radio.moved',
] as const;

/** At most one read in this long, however many events arrive. */
const EVERY_MS = 2_000;
/** Long enough for the events of one step to arrive together. */
const TOGETHER_MS = 50;

/**
 * Runs `refetch` soon after an event `matches`: once for a burst, never while
 * the read before it is still under way (starting over is how a slow one
 * never ends), and once more after the last event.
 *
 * `refetch` asks even for a query that is switched off, so `matches` is also
 * where a build without the method is spared the call.
 */
function useRefetchOn(
  topics: readonly string[],
  matches: (event: AppEvent) => boolean,
  refetch: () => Promise<unknown>,
): void {
  const run = useEffectEvent(() => refetch());
  const wanted = useEffectEvent((event: AppEvent) => matches(event));
  const key = topics.join('\n');

  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | null = null;
    let reading = false;
    let again = false;
    let gone = false;
    let last = Number.NEGATIVE_INFINITY;
    const plan = () => {
      const wait = Math.max(TOGETHER_MS, last + EVERY_MS - performance.now());
      timer = setTimeout(() => {
        timer = null;
        reading = true;
        last = performance.now();
        void run().finally(() => {
          reading = false;
          if (again && !gone) plan();
          again = false;
        });
      }, wait);
    };
    const onEvent = (event: AppEvent) => {
      if (timer !== null || !wanted(event)) return;
      if (reading) again = true;
      else plan();
    };
    const stops = key.split('\n').map((topic) => subscribe(topic, onEvent));
    return () => {
      gone = true;
      if (timer !== null) clearTimeout(timer);
      for (const stop of stops) stop();
    };
  }, [key]);
}

const anyEvent = () => true;

export function useRadioStatus() {
  // A build without the feature is told so by the tab, not by a failed call.
  const enabled = useHasMethod('radio.status') === true;
  const status = useRpc<RadioStatusSummary>('radio.status', undefined, { enabled });
  // A planned move back stops waiting when its change is applied or thrown away.
  useRefetchOn([...LINK_EVENTS, 'changes.changed'], () => enabled, status.refetch);
  return status;
}

/** One page of links; the list asks for the next until it has them all. */
const PAGE = 500;
/** More links than a table can say anything with; the list says so instead. */
export const MOST_LINKS = 5_000;

export interface AllLinks {
  /** The first page: what is said beside the rows (coverage, sectors) is the same on every one. */
  page: RadioLinksPage | undefined;
  rows: LinkSummary[];
  /** Why the rows are not all of them, when they are not. */
  missing: 'being_read' | 'not_read' | 'too_many' | null;
  isPending: boolean;
  /** Why the latest read failed. With a `page`, what is on screen is older: see `readAt`. */
  error: RpcError | null;
  readAt: number;
  refetch: () => void;
}

/**
 * Every link that passes the filters. The backend answers in pages and sorts
 * by nothing a person chooses, so a list that held one page would sort and
 * search only that page and look complete.
 */
export function useRadioLinks(filters: RadioLinksParams): AllLinks {
  const params: RadioLinksParams = { ...filters, limit: PAGE };
  const first = useRpc<RadioLinksPage>('radio.links', params, {
    // The figures move with every read of a radio; no event says so for all.
    refetchInterval: 30_000,
  });
  const cursor = first.data?.next_cursor ?? null;
  const question = JSON.stringify(params);
  const rest = useQuery<{ question: string; rows: LinkSummary[]; cut: boolean }, RpcError>({
    // Read again whenever the first page was: its rows and these are one list.
    queryKey: ['radio.links', 'after', params, cursor, first.dataUpdatedAt],
    enabled: cursor !== null,
    placeholderData: keepPreviousData,
    gcTime: 0,
    queryFn: async () => {
      const rows: LinkSummary[] = [];
      let next = cursor;
      while (next && PAGE + rows.length < MOST_LINKS) {
        const page = await rpc<RadioLinksPage>('radio.links', { ...params, cursor: next });
        rows.push(...page.rows);
        next = page.next_cursor ?? null;
      }
      return { question, rows, cut: Boolean(next) };
    },
  });
  // Which devices there are and what their types read is half of what the list says.
  useRefetchOn([...LINK_EVENTS, 'devices.changed', 'profiles.changed'], anyEvent, first.refetch);
  // Nobody listened while the list was off the screen. Without this, whoever
  // comes back from a link that was deleted finds it in the list once more.
  const again = useEffectEvent(() => {
    if (first.data !== undefined && !first.isFetching) void first.refetch();
  });
  useEffect(() => again(), []);

  const head = first.data?.rows;
  // What was kept may be the answer to another filter, and these rows would not pass this one.
  const after = rest.data?.question === question ? rest.data : undefined;
  const tail = cursor === null ? undefined : after?.rows;
  const rows = useMemo(() => {
    // A link that moved from one page to the next between two reads is one link.
    const seen = new Set<string>();
    return [...(head ?? []), ...(tail ?? [])].filter((row) => !seen.has(row.id) && Boolean(seen.add(row.id)));
  }, [head, tail]);

  let missing: AllLinks['missing'] = null;
  if (cursor !== null) {
    if (rest.isError) missing = 'not_read';
    else if (after === undefined) missing = 'being_read';
    else if (after.cut) missing = 'too_many';
  }

  return {
    page: first.data,
    rows,
    missing,
    isPending: first.isPending,
    error: first.error,
    readAt: first.dataUpdatedAt,
    refetch: () => void first.refetch(),
  };
}

/** Whether an event of this feature is about this link: some name it `id`, the others `link_id`. */
function names(event: AppEvent, linkId: string): boolean {
  const { id, link_id } = (event.payload ?? {}) as { id?: string; link_id?: string };
  return id === linkId || link_id === linkId;
}

/** Whether an event says that a radio of one of these devices was read. */
function readsRadioOf(event: AppEvent, devices: readonly unknown[]): boolean {
  const { device_id, kinds } = (event.payload ?? {}) as { device_id?: string; kinds?: readonly string[] };
  // The monitor's own event names no kinds, because it is about nothing else.
  return devices.includes(device_id) && (kinds === undefined || kinds.some((kind) => kind.startsWith('radio')));
}

/** The monitor's own reads, and those a person or the assistant asked for. */
const READ_EVENTS = ['monitor.radio.updated', 'collect.updated'];

export function useRadioLink(id: string) {
  const link = useRpc<LinkDetail>('radio.link.get', { id }, { refetchInterval: 60_000 });
  const devices = (link.data?.ends ?? []).map(({ end }) => end.device_id).filter((device) => device != null);
  useRefetchOn(LINK_EVENTS, (event) => names(event, id), link.refetch);
  useRefetchOn(READ_EVENTS, (event) => readsRadioOf(event, devices), link.refetch);
  // The proofs, the ladder and the reach test are the change engine's, and it
  // writes them when a change of its own ends.
  useRefetchOn(['changes.changed'], anyEvent, link.refetch);
  return link;
}

/** A link's name for the header, from the same cached answer as its page. */
export function useLinkName(id: string | null): string | undefined {
  const link = useRpc<LinkDetail>('radio.link.get', { id: id ?? '' }, { enabled: id !== null });
  const name = id === null ? undefined : link.data?.link.name;
  // A link Nocturne paired by itself is called by its ends, and one of them may have named itself.
  return name === undefined ? undefined : airText(name);
}

export function useSurveys(linkId: string) {
  // A build that reads radios need not be one that surveys: a survey is a change, and has its own engine.
  const enabled = useHasMethod('radio.surveys') === true;
  const surveys = useRpc<RadioPage<Survey>>('radio.surveys', { link_id: linkId, limit: 50 }, { enabled });
  useRefetchOn(['radio.survey.stored'], (event) => enabled && names(event, linkId), surveys.refetch);
  return surveys;
}

/** One survey with its rows, which the list leaves out. */
export function useSurvey(id: string) {
  return useRpc<RadioPage<Survey>>('radio.surveys', { id });
}

/** The latest move of a link, for a list whose rows do not carry it. */
export function useLastMove(linkId: string, { enabled }: { enabled: boolean }) {
  const history = useRpc<RadioPage<Move>>('radio.history', { link_id: linkId, limit: 1 }, { enabled });
  useRefetchOn(['radio.moved'], (event) => enabled && names(event, linkId), history.refetch);
  return { move: history.data ? (history.data.rows[0] ?? null) : undefined, error: history.error };
}

const MOVES_AT_ONCE = 200;

export interface Moves {
  /** Newest first, as far back as was asked for. */
  rows: Move[] | undefined;
  error: RpcError | null;
  retry: () => void;
  /** Asks for the ones before these, when there are any. */
  older: (() => void) | null;
  isReadingOlder: boolean;
}

/** Every move of one link, page by page. */
export function useMoves(linkId: string): Moves {
  const params = { link_id: linkId, limit: MOVES_AT_ONCE };
  const moves = useInfiniteQuery<
    RadioPage<Move>,
    RpcError,
    InfiniteData<RadioPage<Move>, string | null>,
    QueryKey,
    string | null
  >({
    queryKey: ['radio.history', params, 'pages'],
    queryFn: ({ pageParam }) => rpc('radio.history', pageParam === null ? params : { ...params, cursor: pageParam }),
    initialPageParam: null,
    getNextPageParam: (page) => page.next_cursor ?? null,
  });
  useRefetchOn(['radio.moved', 'radio.state'], (event) => names(event, linkId), moves.refetch);

  const pages = moves.data?.pages;
  const rows = useMemo(() => pages?.flatMap((page) => page.rows), [pages]);
  return {
    rows,
    error: moves.error,
    retry: () => void moves.refetch(),
    older: moves.hasNextPage ? () => void moves.fetchNextPage() : null,
    isReadingOlder: moves.isFetchingNextPage,
  };
}

/** The reverts the change engine armed and has not seen gone. */
export function useLedger() {
  const enabled = useHasMethod('changes.guards') === true;
  // An entry is closed by the next read of its device, and no event says so.
  const ledger = useRpc<LedgerGuard[]>('changes.guards', {}, { enabled, refetchInterval: 60_000 });
  useRefetchOn(['changes.changed'], () => enabled, ledger.refetch);
  return ledger;
}

export function useRadioSettings() {
  return useRpc<RadioSettings>('settings.get', { section: 'radio' }, { invalidateOn: ['settings.changed'] });
}

/**
 * Whether any device type can read a radio at all: not one that comes with
 * Nocturne has to, and a person can write one that does. `undefined`: nobody
 * has said yet.
 */
export function useTypesReadRadios(): { known: boolean; any: boolean | undefined } {
  const enabled = useHasMethod('profiles.list');
  const types = useRpc<ProfileList>('profiles.list', undefined, {
    enabled: enabled === true,
    invalidateOn: ['profiles.changed'],
  });
  const any = types.data?.profiles.some(({ collects }) => (collects as readonly string[]).includes('radio'));
  return { known: enabled === false || !types.isPending, any };
}

/** The five requests: a build without any of them reads links and plans nothing. */
const REQUESTS = [
  'radio.survey.request',
  'radio.retune.propose',
  'radio.prepare.propose',
  'radio.drill.propose',
  'radio.guard.remove.propose',
];

/** Whether a change of a link can be asked for at all, in this build. */
export function usePlansChanges(): boolean {
  const { data: methods } = useRpc<string[]>('app.methods');
  return methods === undefined || REQUESTS.some((method) => methods.includes(method));
}

/** Inventory names by device id. */
export function useDeviceNames(): { devices: DeviceRow[] | undefined; names: ReadonlyMap<string, string> } {
  const { data } = useDevices();
  const byId = useMemo(() => new Map((data ?? []).map((device) => [device.id, device.name])), [data]);
  return { devices: data, names: byId };
}

/**
 * Asks for a change and opens it in Changes, where it is planned, read and
 * approved. Nothing is sent to a device until then.
 */
export function useAsk<P>(method: string) {
  const navigate = useNavigate();
  const ask = useRpcMutation<RadioChange, P>(method, { errorToast: false });
  return {
    pending: ask.isPending,
    error: ask.error,
    run: (params: P) =>
      ask.mutate(params, { onSuccess: ({ change_id }) => void navigate(`/changes/${encodeURIComponent(change_id)}`) }),
  };
}

/** What a message has room for. Each device says the rest on the page and in the job. */
function theFirst(problems: readonly RadioRefreshProblem[]): string {
  const [first] = problems;
  if (!first) return '';
  // Most of the core's reasons name the device themselves.
  const reason = first.error.includes(first.name) ? first.error : `${first.name}: ${first.error}`;
  return `${problems.length > 1 ? 'The first: ' : ''}${airText(reason)}`;
}

/** How a reading ended. Nothing else on screen tells of a job. */
function tell(job: Job): void {
  if (job.state === 'cancelled') {
    toast.info('Reading the radios was cancelled');
    return;
  }
  const { failed, incomplete, skipped, made } = (job.result ?? {}) as Partial<RadioRefreshResult>;
  if (job.state === 'failed') {
    // Of several devices the job says only how many failed, and not why.
    const why = failed?.length ? theFirst(failed) : job.error ? airText(job.error) : undefined;
    toast.error('The radios could not be read again', { description: why });
    return;
  }
  if (failed?.length) {
    toast.warning(`${plural(failed.length, 'device')} could not be read`, { description: theFirst(failed) });
    return;
  }
  if (incomplete?.length) {
    toast.warning(`${plural(incomplete.length, 'device')} could be read only in part`, { description: theFirst(incomplete) });
    return;
  }
  const found = made?.length ? `${plural(made.length, 'new link')}: ${airText(made.map(({ name }) => name).join(', '))}` : null;
  const left = skipped?.length
    ? `${plural(skipped.length, 'device was', 'devices were')} not asked. ${theFirst(skipped.map(({ why, ...device }) => ({ ...device, error: why })))}`
    : null;
  toast.success('The radios were read again', { description: [found, left].filter(Boolean).join('. ') || undefined });
}

/**
 * Reads the radios again. It opens a session to each device, so it says
 * which before it does. The reading is a job that can take minutes: until it
 * has ended its button is busy, and then what is on screen is asked for
 * again, because a read that failed is announced by nothing.
 */
export function useReadAgain() {
  const queryClient = useQueryClient();
  const [jobId, setJobId] = useState<string | null>(null);
  const refresh = useRpcMutation<JobStarted, RadioRefreshParams>('radio.links.refresh', {
    errorToast: 'The radios could not be read again',
  });
  const job = useRpc<Job>('jobs.get', { id: jobId }, { enabled: jobId !== null, invalidateOn: ['jobs.changed'] });
  const ended = job.data !== undefined && job.data.state !== 'running' ? job.data : null;
  // Jobs are kept until the backend is started again, and a list of them can be cleared.
  const lost = job.isError && (job.data === undefined || job.error.code === 'not_found');

  const onEnd = useEffectEvent(() => {
    setJobId(null);
    void invalidateMethods(queryClient, ['radio.links', 'radio.link.get']);
    if (ended) tell(ended);
  });
  useEffect(() => {
    if (ended || lost) onEnd();
  }, [ended, lost]);

  return {
    pending: refresh.isPending || jobId !== null,
    /** The reading that is under way, as far as it is known. */
    job: job.data?.state === 'running' ? job.data : null,
    /** `what` names the devices for the question. Without ids: every device whose radios are collected. */
    run: async (what: string, deviceIds?: readonly string[]) => {
      const ok = await confirm({
        title: `Read the radios of ${what} now?`,
        description: `Nocturne opens a session to ${
          deviceIds?.length === 1 ? 'the device' : deviceIds ? plural(deviceIds.length, 'device') : 'each of them'
        } and reads its radios and their peers. Nothing is changed on them.`,
        confirmLabel: 'Read now',
      });
      if (ok) refresh.mutate(deviceIds ? { device_ids: [...deviceIds] } : {}, { onSuccess: ({ job_id }) => setJobId(job_id) });
    },
  };
}
