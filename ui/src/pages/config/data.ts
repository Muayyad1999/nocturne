/**
 * Everything this screen asks the backend, in one place.
 *
 * Reads are `useRpc` queries kept fresh by the configuration feature's own
 * events rather than by polling: a backup that lands anywhere in the
 * application refreshes the coverage table, the version list and the diff
 * on screen. Writes are `useRpcMutation`. Nothing here renders.
 */

import {
  queryOptions,
  useInfiniteQuery,
  useQuery,
  useQueryClient,
  type InfiniteData,
  type QueryKey,
} from '@tanstack/react-query';
import { useEffect, useEffectEvent, useRef, useState } from 'react';
import { rpc, subscribe } from '@/api/client';
import type { RpcError } from '@/api/errors';
import { rpcQueryKey, useEvent, useRpc, useRpcMutation } from '@/api/hooks';
import type {
  ComplianceResults,
  ComplianceResultsParams,
  ComplianceRunParams,
  ComplianceRunResult,
  ComplianceTestParams,
  ComplianceTestResult,
  ConfigBackupParams,
  ConfigCompareParams,
  ConfigDeleteParams,
  ConfigKind,
  ConfigText,
  ConfigVersion,
  Coverage,
  DeleteResult,
  DiffResult,
  Drift,
  Handover,
  IntendedView,
  JobStarted,
  MissingResult,
  Policy,
  RemediateResult,
  RunSummary,
  SearchResult,
  UnsavedReport,
} from '@/api/types/config';
import type { Device, Job, JobCancelled } from '@/api/types/core';
import { toast } from '@/design/Toast';
import { formatCount, plural } from '@/lib/format';

/** Events that mean a stored configuration somewhere has changed. */
const STORED = [
  'config.changed',
  'config.first_backup',
  'config.saved',
  'config.deleted',
  'config.pinned',
];

/** Of those, the ones after which a device's texts are others. A pin changes none. */
const READ = STORED.filter((topic) => topic !== 'config.pinned');

/** And those after which its newest is another one: what is deleted are the ones before it. */
const REPLACED = READ.filter((topic) => topic !== 'config.deleted');

// ------------------------------------------------------------------- reading

/**
 * Whether the answer to a query holds secrets in clear. Every one of those is
 * recorded as a person looking at them, so it is asked for when somebody
 * presses the button and not again because something happened elsewhere: a
 * page left open overnight would fill the audit trail, and raise the alert
 * about secrets being read again and again.
 */
function revealed(queryKey: QueryKey): boolean {
  return (queryKey[1] as { redact?: boolean } | undefined)?.redact === false;
}

/** Whether an event is about one of these devices; one that names none may be about any. */
function concerns(payload: unknown, devices: readonly string[]): boolean {
  const { device_id: one, device_ids: many } = (payload ?? {}) as { device_id?: string; device_ids?: string[] };
  const named = many ?? (one === undefined ? [] : [one]);
  return named.length === 0 || named.some((id) => devices.includes(id));
}

/**
 * Refreshes what is on screen when a backup ends, whoever started it.
 *
 * The events above speak of a new version. A backup that found nothing new,
 * or could not read a device, publishes none of them, and still it moves
 * dates: when a version was last seen, when a device was last backed up and
 * why it could not be. Without this the screen goes on saying "1h ago" of
 * what has been looked at a moment before.
 */
export function useRefreshAfterBackups(): void {
  const queryClient = useQueryClient();
  useEvent<Pick<Job, 'kind' | 'state'>>('jobs.changed', (job) => {
    if (job.kind !== 'config.backup' || job.state === 'running') return;
    void queryClient.invalidateQueries({
      predicate: ({ queryKey }) => String(queryKey[0]).startsWith('config.') && !revealed(queryKey),
    });
  });
}

export function useCoverage() {
  return useRpc<Coverage[]>('config.devices', {}, { invalidateOn: [...STORED, 'devices.changed'] });
}

export function useUnsaved() {
  return useRpc<UnsavedReport>('config.unsaved', {}, { invalidateOn: STORED });
}

export function useDevices() {
  return useRpc<Device[]>('devices.list', {}, { invalidateOn: ['devices.changed'] });
}

/** Versions asked for at a time. */
const HISTORY_PAGE = 100;

/** Backups of many devices report in bursts; one refetch answers a burst. */
const BURST_MS = 100;

/**
 * For a query `useRpc` cannot make: refetches it when one of `topics` fires,
 * and with `devices` only when that is about one of them.
 */
function useRefreshOn(topics: readonly string[], queryKey: QueryKey, devices?: readonly string[]) {
  const queryClient = useQueryClient();
  const refresh = useEffectEvent(() => {
    void queryClient.invalidateQueries({ queryKey, exact: true });
  });
  const matters = useEffectEvent((payload: unknown) => devices === undefined || concerns(payload, devices));
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const unsubscribes = topics.map((topic) =>
      subscribe(topic, (event) => {
        if (!matters(event.payload)) return;
        timer ??= setTimeout(() => {
          timer = undefined;
          refresh();
        }, BURST_MS);
      }),
    );
    return () => {
      clearTimeout(timer);
      for (const unsubscribe of unsubscribes) unsubscribe();
    };
  }, [topics]);
}

/**
 * A version carries the name and the state of its change, and the lines it
 * changed, which are counted after the list of a long history has been given.
 */
const HISTORY_TOPICS = [...STORED, 'changes.changed', 'config.counted'];

/**
 * A device's history, newest first, a page at a time. All loaded pages are
 * one query, so a backup that lands anywhere refreshes everything on screen.
 */
export function useHistory(deviceId: string | null, kind: ConfigKind) {
  const params = { device_id: deviceId, kind, limit: HISTORY_PAGE };
  // Not the key of the plain call: what is cached here has another shape.
  const queryKey: QueryKey = ['config.versions', { ...params, pages: true }];
  useRefreshOn(HISTORY_TOPICS, queryKey);

  return useInfiniteQuery<
    ConfigVersion[],
    RpcError,
    InfiniteData<ConfigVersion[], number | undefined>,
    QueryKey,
    number | undefined
  >({
    queryKey,
    enabled: deviceId !== null,
    initialPageParam: undefined,
    queryFn: ({ pageParam }) =>
      rpc<ConfigVersion[]>('config.versions', { ...params, before_id: pageParam }),
    getNextPageParam: (page) => (page.length < HISTORY_PAGE ? undefined : page.at(-1)?.id),
  });
}

/** One version by its id, for a link that leads beyond the loaded part of a history. */
export function useVersion(versionId: number | null) {
  return useRpc<ConfigVersion[]>(
    'config.versions',
    { version_ids: [versionId] },
    { enabled: versionId !== null, invalidateOn: HISTORY_TOPICS },
  );
}

/**
 * A configuration, or the comparison of two. With its secrets in clear it is
 * not read again by coming back to the window either: see {@link revealed}.
 */
function textQuery<T>(method: string, params: { redact?: boolean; [name: string]: unknown }) {
  const queryKey = rpcQueryKey(method, params);
  return queryOptions<T, RpcError>({
    queryKey,
    queryFn: () => rpc<T>(method, params),
    refetchOnWindowFocus: !revealed(queryKey),
    refetchOnReconnect: !revealed(queryKey),
  });
}

/** One stored version's text. `redact: false` is audited by the backend. */
export function useConfigText(versionId: number | null, redact: boolean) {
  return useQuery({
    ...textQuery<ConfigText>('config.get', { version_id: versionId, redact }),
    enabled: versionId !== null,
  });
}

/** Unchanged lines the engine keeps around a change. */
const CONTEXT = 3;

/** The diff between two versions, as the engine computes it. */
export function useDiff(a: number | null, b: number | null, redact: boolean) {
  return useQuery({
    ...textQuery<DiffResult>('config.diff', { a, b, context: CONTEXT, redact }),
    enabled: a !== null && b !== null && a !== b,
  });
}

/** What a device runs against what it has saved, as its last backup read the two. */
export function useUnsavedLines(deviceId: string, redact: boolean) {
  const query = textQuery<DiffResult>('config.diff', {
    device_id: deviceId,
    unsaved: true,
    context: CONTEXT,
    redact,
  });
  useRefreshOn(redact ? READ : REPLACED, query.queryKey, [deviceId]);
  return useQuery(query);
}

/**
 * Whether the last answer may stand in for the next one: it is about the same
 * two texts, and does not show secrets that were to be hidden just now.
 */
function standsIn(last: QueryKey | undefined, next: QueryKey): boolean {
  if (last === undefined || (revealed(last) && !revealed(next))) return false;
  const sides = ([, params]: QueryKey) => {
    const { a, b, kind } = params as Partial<ConfigCompareParams>;
    return JSON.stringify([a, b, kind]);
  };
  return sides(last) === sides(next);
}

/**
 * Two devices, compared; `devices` are the two. The last answer stays on
 * screen while the next one is on its way: switching off the devices' own
 * names must not blank the page. Of another device it does not: its lines
 * would stand under the name of the one that has just been chosen.
 */
export function useCompare(
  params: Pick<ConfigCompareParams, 'a' | 'b' | 'kind' | 'hide_own' | 'redact'> | null,
  devices: readonly string[],
) {
  const query = textQuery<DiffResult>('config.compare', { ...params, context: CONTEXT });
  useRefreshOn(params?.redact === false ? REPLACED : READ, query.queryKey, devices);
  return useQuery({
    ...query,
    enabled: params !== null,
    placeholderData: (last, asked) => (standsIn(asked?.queryKey, query.queryKey) ? last : undefined),
  });
}

/** What a deletion would take and what would stay, without anything happening. */
export function useDeletionPlan(params: ConfigDeleteParams | null) {
  return useRpc<DeleteResult>(
    'config.delete',
    { ...params, dry_run: true },
    { enabled: params !== null, invalidateOn: STORED },
  );
}

export function useSearch(
  params: { query: string; regex: boolean; case: boolean; context: number; kind: ConfigKind },
  enabled: boolean,
) {
  return useRpc<SearchResult>(
    'config.search',
    { ...params, limit: 500 },
    { enabled, invalidateOn: STORED },
  );
}

export function useMissing(
  params: { query: string; regex: boolean; case: boolean; kind: ConfigKind },
  enabled: boolean,
) {
  return useRpc<MissingResult>('config.missing', params, { enabled, invalidateOn: STORED });
}

export function usePolicies() {
  return useRpc<Policy[]>(
    'compliance.policies.list',
    {},
    { invalidateOn: ['compliance.policies_changed'] },
  );
}

export function useResults(params: ComplianceResultsParams, enabled = true) {
  return useRpc<ComplianceResults>('compliance.results', params, {
    enabled,
    invalidateOn: ['compliance.finished'],
  });
}

export function useRuns() {
  return useRpc<RunSummary[]>('compliance.runs', { limit: 30 }, { invalidateOn: ['compliance.finished'] });
}

export function useIntended(deviceId: string | null) {
  return useRpc<IntendedView | null>(
    'config.intended.get',
    { device_id: deviceId },
    { enabled: deviceId !== null, invalidateOn: ['config.intended_changed'] },
  );
}

export function useDrift(deviceId: string | null, enabled: boolean) {
  return useRpc<Drift>(
    'config.drift',
    { device_id: deviceId },
    { enabled: deviceId !== null && enabled, invalidateOn: ['config.intended_changed', ...STORED] },
  );
}

// ------------------------------------------------------------------ writing

/** What a pin changes: the versions, and what a deletion would take. No text. */
const PINNED = ['config.versions', 'config.delete'];

export function usePin() {
  return useRpcMutation<ConfigVersion, { version_id: number; reason: string }>('config.pin', {
    invalidates: PINNED,
  });
}

/** Takes the pin with this reason off; the pins of others stay. */
export function useUnpin() {
  return useRpcMutation<ConfigVersion, { version_id: number; reason: string }>('config.unpin', {
    invalidates: PINNED,
  });
}

/**
 * What a deletion changes: every list of versions, and what is read from the
 * newest ones. Not a text on screen: that is as it was, and with its secrets in
 * clear it would be read, and recorded, once more (see {@link revealed}).
 */
const DELETED = [
  'config.versions',
  'config.delete',
  'config.devices',
  'config.unsaved',
  'config.search',
  'config.missing',
  'config.drift',
];

export function useDeleteVersions() {
  return useRpcMutation<DeleteResult, ConfigDeleteParams>('config.delete', {
    invalidates: DELETED,
    errorToast: 'Nothing was deleted',
  });
}

/**
 * What another intended configuration changes: itself, and how far the device is
 * from it. No stored text, which in clear would be read and recorded once more.
 */
const INTENDED = ['config.intended.get', 'config.drift'];

export function useSetIntended() {
  return useRpcMutation<IntendedView, { device_id: string; text: string; exact: boolean }>(
    'config.intended.set',
    { invalidates: INTENDED, successToast: 'Intended configuration saved' },
  );
}

export function useClearIntended() {
  return useRpcMutation<{ cleared: boolean }, { device_id: string }>('config.intended.clear', {
    invalidates: INTENDED,
  });
}

/** Hands the drift to the change pipeline. Nothing is sent to a device here. */
export function useFixDrift() {
  return useRpcMutation<Handover, { device_id: string }>('config.drift.fix');
}

export function useRestore() {
  return useRpcMutation<Handover, { version_id: number }>('config.restore');
}

export function useRemediate() {
  return useRpcMutation<
    RemediateResult,
    { run_id?: string; findings: { device_id: string; rule_id: string; policy_id?: string }[] }
  >('compliance.remediate');
}

export function useSavePolicy() {
  return useRpcMutation<Policy, { policy: Policy }>('compliance.policies.save', {
    invalidates: ['compliance.'],
  });
}

export function useTestRule() {
  return useRpcMutation<ComplianceTestResult, ComplianceTestParams>('compliance.test', {
    errorToast: false,
  });
}

/**
 * A compliance run. It reads stored configurations only — no device is
 * touched — so the backend answers with the finished summary rather than a
 * job id, and this is over in a moment even for a large network.
 */
export function useComplianceRun() {
  const run = useRpcMutation<ComplianceRunResult, ComplianceRunParams>('compliance.run', {
    invalidates: ['compliance.'],
    errorToast: 'The check could not be run',
  });
  return {
    pending: run.isPending,
    runId: run.data?.run_id,
    start: (params: ComplianceRunParams, what: string) =>
      run.mutate(params, {
        onSuccess: (result) => {
          const { fail, devices, not_evaluated } = result.summary;
          const detail =
            not_evaluated > 0
              ? `${plural(not_evaluated, 'rule')} could not be judged: a device had no stored configuration.`
              : undefined;
          if (fail === 0) {
            toast.success(`${what}: nothing failed on ${plural(devices, 'device')}`, { description: detail });
          } else {
            toast.warning(`${what}: ${plural(fail, 'finding')} on ${plural(devices, 'device')}`, {
              description: detail,
            });
          }
        },
      }),
  };
}

// --------------------------------------------------------------- backup job

export interface BackupRun {
  /** The job that is running, or the one that finished last. */
  job: Job | undefined;
  running: boolean;
  starting: boolean;
  /** Back up these devices. Empty does nothing. */
  start: (deviceIds: readonly string[], kinds?: readonly ConfigKind[]) => void;
  cancel: () => void;
  /** Forget the finished job, so its report goes away. */
  dismiss: () => void;
}

/**
 * `config.backup` answers with a job id and gets on with it, so the screen
 * follows the job: live progress from `jobs.changed`, and the outcome read
 * from the job's own result and per-device log when it stops.
 */
export function useBackup(): BackupRun {
  const [jobId, setJobId] = useState<string | null>(null);
  /** The job whose outcome has already been announced. */
  const reported = useRef<string | null>(null);

  const run = useRpcMutation<JobStarted, ConfigBackupParams>('config.backup', {
    errorToast: 'The backup could not be started',
  });
  const cancelJob = useRpcMutation<JobCancelled, { id: string }>('jobs.cancel');
  const job = useRpc<Job>(
    'jobs.get',
    { id: jobId },
    { enabled: jobId !== null, invalidateOn: ['jobs.changed'] },
  );

  const data = job.data;

  useEffect(() => {
    if (!data || data.state === 'running' || reported.current === data.id) return;
    reported.current = data.id;
    const result = (data.result ?? {}) as {
      backed_up?: number;
      changed?: number;
      first?: number;
      skipped?: unknown[];
      failed?: unknown[];
    };
    const failed = result.failed?.length ?? 0;
    const skipped = result.skipped?.length ?? 0;
    const stored = result.backed_up ?? 0;
    const notes: string[] = [];
    if (failed > 0) notes.push(`${formatCount(failed)} failed`);
    if (skipped > 0) notes.push(`${formatCount(skipped)} skipped`);
    const detail = notes.length > 0 ? notes.join(', ') : undefined;

    if (data.state === 'cancelled') toast.info('Backup cancelled', { description: detail });
    else if (data.state === 'failed') {
      // One that worked for no device did finish, and saved nothing. One the
      // vault was locked under saved some, and did not finish.
      const nothing = result.backed_up === 0;
      const title = nothing ? 'Nothing was backed up' : 'The backup did not finish';
      toast.error(title, { description: data.error ?? detail });
    } else if (failed > 0) {
      toast.warning(`Backed up ${plural(stored, 'device')}`, { description: detail });
    } else {
      const fresh = (result.changed ?? 0) + (result.first ?? 0);
      toast.success(`Backed up ${plural(stored, 'device')}`, {
        description:
          fresh === 0
            ? 'Nothing had changed since the last capture.'
            : `${plural(fresh, 'new version')} stored.${skipped > 0 ? ` ${formatCount(skipped)} skipped.` : ''}`,
      });
    }
  }, [data]);

  return {
    job: data,
    running: data?.state === 'running',
    starting: run.isPending,
    start: (deviceIds, kinds) => {
      if (deviceIds.length === 0) return;
      reported.current = null;
      run.mutate(
        { device_ids: [...deviceIds], ...(kinds?.length ? { kinds: [...kinds] } : {}) },
        { onSuccess: (started) => setJobId(started.job_id) },
      );
    },
    cancel: () => {
      if (jobId) cancelJob.mutate({ id: jobId });
    },
    dismiss: () => {
      setJobId(null);
      reported.current = null;
    },
  };
}
