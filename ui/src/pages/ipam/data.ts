/**
 * Everything this screen reads and writes.
 *
 * One event keeps it current: `ipam.changed {kinds}`, which the feature
 * publishes after every save, delete, import, learn and after the debounced
 * sync that follows `collect.updated`. Nothing here polls — a prefix tree does
 * not change because a second went by — except the reconciliation report,
 * which is a reading of the world at a moment and is re-read only when asked.
 *
 * Three things come from outside this feature, and the screen copes without
 * each of them (`docs/ARCHITECTURE.md`: a feature calls another by name):
 *
 * * `labs.list`, for the names of the labs, on top of those that come with the
 *   rows themselves;
 * * `devices.list`, for the devices a record can name;
 * * `probe.ping` and `probe.device.ping`, for *Ping it*, which is not offered
 *   when neither is there.
 */

import { useEffect, useMemo, useState } from 'react';
import { useConnection } from '@/api/connection';
import { useHasMethod, useRpc, useRpcMutation } from '@/api/hooks';
import type { RpcError } from '@/api/errors';
import type {
  DeviceRow,
  Job,
  JobCancelled,
  JobStarted,
  SettingsSetParams,
} from '@/api/types/core';
import type {
  AddressDetail,
  AddressHistory,
  AddressInput,
  ClockMoved,
  Conflict,
  DeletedAddress,
  DeletedPrefix,
  DeletedVlan,
  DismissConflictParams,
  ExportParams,
  ExportResult,
  ImportParams,
  ImportResult,
  IpamSettings,
  LearnParams,
  LearnPlan,
  NextAddressParams,
  NextAddresses,
  NextPrefix,
  PrefixDetail,
  PrefixInput,
  PrefixRow,
  Reconciliation,
  Reread,
  ReservedAddresses,
  ReserveParams,
  SavedAddress,
  SavedPrefix,
  SearchResult,
  SplitParams,
  SplitResult,
  Summary,
  SyncResult,
  VlanInput,
  VlanRow,
} from '@/api/types/ipam';
import type { LabSummary } from '@/api/types/lab';
import type {
  DeviceProbeParams,
  DeviceProbeResult,
  PingParams,
  PingResult,
  StartedProbe,
} from '@/api/types/toolbox';
import { answerOfDevice, answerOfRun, HERE, PINGS, type PingAnswer } from './ping';
import { outcomeOf } from './reread';
import { labNamesOf, type LabNames } from './tree';

/** The one topic. Every list on the screen is read again when it fires. */
export const CHANGED = ['ipam.changed'];

/** Is the feature in this build at all? `undefined` while it is being asked. */
export function useIpamInstalled(): boolean | undefined {
  return useHasMethod('ipam.prefixes');
}

export interface PrefixesQuery {
  site?: string;
  query?: string;
}

export function usePrefixes(params: PrefixesQuery) {
  return useRpc<PrefixRow[]>('ipam.prefixes', params, { invalidateOn: CHANGED });
}

export function usePrefix(id: string | null) {
  return useRpc<PrefixDetail>('ipam.prefix.get', id ? { id, addresses: true } : undefined, {
    enabled: id !== null,
    invalidateOn: CHANGED,
  });
}

export function useSummary() {
  return useRpc<Summary>('ipam.summary', undefined, { invalidateOn: CHANGED });
}

export function useVlans(site: string) {
  return useRpc<VlanRow[]>('ipam.vlans', site ? { site } : {}, { invalidateOn: CHANGED });
}

export function useConflicts() {
  return useRpc<Conflict[]>('ipam.conflicts', undefined, { invalidateOn: CHANGED });
}

/**
 * The conflicts with those somebody put aside among them. It is a read of its
 * own, made when they are asked for: looking up where each holder is plugged
 * in takes time, and that time belongs to the open ones.
 */
export function useAllConflicts(enabled: boolean) {
  return useRpc<Conflict[]>(
    'ipam.conflicts',
    { include_dismissed: true },
    { enabled, invalidateOn: CHANGED },
  );
}

/** One address in one namespace: 10.10.10.2 of a lab is not that of the network. */
export interface AddressKey {
  ip: string;
  /** `''` for the real network, `lab:<id>` for a lab. */
  scope: string;
}

/** Everything about one address, whether or not anything is known about it. */
export function useAddress(key: AddressKey | null) {
  return useRpc<AddressDetail>(
    'ipam.address.get',
    key ? { ip: key.ip, scope: key.scope } : undefined,
    { enabled: key !== null, invalidateOn: CHANGED },
  );
}

/** The most the engine lists; a longer answer says how many there are. */
const MOST_HOLDERS = 500;

/** Who has it and who had it, newest first. */
export function useAddressHistory(key: AddressKey | null) {
  return useRpc<AddressHistory>(
    'ipam.address.history',
    key ? { address: key.ip, scope: key.scope, limit: MOST_HOLDERS } : undefined,
    { enabled: key !== null, invalidateOn: CHANGED },
  );
}

/** How long it is kept who had an address, among the other settings. */
export function useIpamSettings(enabled: boolean) {
  return useRpc<IpamSettings>(
    'settings.get',
    { section: 'ipam' },
    { enabled, invalidateOn: ['settings.changed'] },
  );
}

/** Saves some of them: `settings.set` merges key by key. */
export function useSaveIpamSettings() {
  return useRpcMutation<IpamSettings, SettingsSetParams>('settings.set', {
    invalidates: ['settings.', 'ipam.'],
    errorToast: false,
  });
}

/** Who had it at one moment. Asked beside the list, so that the list stays. */
export function useAddressAt(key: AddressKey, at: number | null) {
  return useRpc<AddressHistory>(
    'ipam.address.history',
    at === null ? undefined : { address: key.ip, scope: key.scope, at, limit: 1 },
    { enabled: at !== null, invalidateOn: CHANGED },
  );
}

/**
 * The reconciliation report. It is a comparison of the plan with the last
 * collection, so it is read when the tab is opened and when the data under it
 * changes — never on a timer, which would suggest it is live.
 */
export function useReconcile(site: string) {
  return useRpc<Reconciliation>('ipam.reconcile', site ? { site } : {}, {
    invalidateOn: CHANGED,
  });
}

export function useSearch(query: string) {
  const trimmed = query.trim();
  return useRpc<SearchResult>('ipam.search', trimmed ? { query: trimmed } : undefined, {
    enabled: trimmed.length > 0,
    invalidateOn: CHANGED,
  });
}

/** The free block of a given size inside a parent; nothing is created. */
export function useNextPrefix(ask: { parent_id: string; len: number } | null) {
  return useRpc<NextPrefix>('ipam.next_prefix', ask ?? undefined, { enabled: ask !== null });
}

/** Free addresses, with the basis of the answer. Nothing is created. */
export function useNextAddress(ask: NextAddressParams | null) {
  return useRpc<NextAddresses>('ipam.next_address', ask ?? undefined, {
    enabled: ask !== null,
    invalidateOn: CHANGED,
  });
}

export function useExport(params: ExportParams | null) {
  return useRpc<ExportResult>('ipam.export', params ?? undefined, { enabled: params !== null });
}

/**
 * What each lab is called: the rows bring the names of the labs they belong
 * to, also of those that are gone, and `labs.list` those of the living ones.
 */
export function useLabNames(rows: readonly PrefixRow[]): LabNames {
  const labs = useRpc<LabSummary[]>('labs.list', undefined, { invalidateOn: ['labs.changed'] });
  return useMemo(() => labNamesOf(labs.data ?? [], rows), [labs.data, rows]);
}

/** The inventory: for the names of devices, and to choose one from. */
export function useDevices(): readonly DeviceRow[] {
  const devices = useRpc<DeviceRow[]>('devices.list', undefined, {
    invalidateOn: ['devices.changed'],
  });
  return devices.data ?? NO_DEVICES;
}

const NO_DEVICES: readonly DeviceRow[] = [];

// ----------------------------------------------------------- the re-reading

export interface Rereading {
  /** True from the press until the devices have been asked. */
  running: boolean;
  /** The job, once there is one: its `done`, `total` and `message`. */
  job: Job | undefined;
  /** Who answered, once it is over; null while it runs, or when it was stopped. */
  outcome: Reread | null;
  /** Why it could not start, or did not finish. */
  failure: { message: string; details?: unknown } | null;
  stopped: boolean;
  /** Read these devices again, or every one that can be read. */
  start: (deviceIds?: readonly string[]) => void;
  stop: () => void;
  /** Put the answer away. */
  dismiss: () => void;
}

/**
 * Reading the devices again, which is a job: a network has more devices than
 * anybody waits for. It belongs to the engine and not to this screen, so
 * coming back to the screen finds it, whoever started it.
 */
export function useReread(): Rereading {
  const [jobId, setJobId] = useState<string | null>(null);
  const begin = useRpcMutation<JobStarted, { device_ids?: string[] }>('ipam.reread', {
    errorToast: false,
  });
  const cancel = useRpcMutation<JobCancelled, { id: string }>('jobs.cancel', {
    errorToast: 'It could not be stopped',
  });

  const [first, setFirst] = useState(true);
  const going = useRpc<Job[]>(
    'jobs.list',
    { kind: 'ipam.reread', state: 'running', limit: 1 },
    { enabled: first && jobId === null },
  );
  useEffect(() => {
    if (!first || going.data === undefined) return;
    // Asked once, on arriving: a job that starts later was started here.
    setFirst(false);
    const running = going.data[0];
    if (running) setJobId((current) => current ?? running.id);
  }, [first, going.data]);

  const followed = useRpc<Job>(
    'jobs.get',
    { id: jobId },
    { enabled: jobId !== null, invalidateOn: ['jobs.changed'] },
  );
  const job = jobId === null ? undefined : followed.data;
  const over = job !== undefined && job.state !== 'running';

  const outcome = outcomeOf(job);

  const failure = begin.error
    ? { message: begin.error.message, details: begin.error.details }
    : job?.state === 'failed' && outcome === null
      ? { message: job.error ?? 'It ended without saying why.' }
      : followed.error
        ? { message: followed.error.message }
        : null;

  return {
    job,
    running: begin.isPending || (jobId !== null && !over && failure === null),
    outcome,
    failure,
    stopped: job?.state === 'cancelled',
    start: (deviceIds = []) => {
      setFirst(false);
      setJobId(null);
      begin.mutate(deviceIds.length > 0 ? { device_ids: [...deviceIds] } : {}, {
        onSuccess: (started) => setJobId(started.job_id),
      });
    },
    stop: () => {
      if (jobId !== null) cancel.mutate({ id: jobId });
    },
    dismiss: () => {
      setJobId(null);
      begin.reset();
    },
  };
}

// ----------------------------------------------------------------- Ping it

/** What the machine the engine runs on is called, to the person at this one. */
export function useHere(): string {
  const transport = useConnection((connection) => connection.transport);
  return transport === 'http' ? 'the Nocturne server' : 'this computer';
}

/** Which of the two ways to ping this build has. */
export function useCanPing(): { here: boolean; devices: boolean } {
  return {
    here: useHasMethod('probe.ping') === true,
    devices: useHasMethod('probe.device.ping') === true,
  };
}

export interface Pinging {
  ask: (source: string) => void;
  busy: boolean;
  answer: PingAnswer | null;
  /** Why no ping was sent, or none could be. */
  failure: string | null;
}

/** Three pings at one address, from a device or from where the engine runs. */
export function usePing(target: string): Pinging {
  const [jobId, setJobId] = useState<string | null>(null);
  const device = useRpcMutation<DeviceProbeResult, DeviceProbeParams>('probe.device.ping', {
    errorToast: false,
  });
  const here = useRpcMutation<StartedProbe, PingParams>('probe.ping', { errorToast: false });
  const job = useRpc<Job>(
    'jobs.get',
    { id: jobId },
    { enabled: jobId !== null, invalidateOn: ['jobs.changed'] },
  );
  const run = jobId === null ? undefined : job.data;
  const over = run !== undefined && run.state !== 'running';

  const error = device.error ?? here.error ?? (jobId === null ? null : job.error);
  return {
    ask: (source) => {
      setJobId(null);
      device.reset();
      here.reset();
      if (source === HERE) {
        here.mutate(
          { host: target, count: PINGS },
          { onSuccess: (started) => setJobId(started.job_id) },
        );
      } else {
        device.mutate({ device_id: source, target, count: PINGS });
      }
    },
    busy: device.isPending || here.isPending || (jobId !== null && !over && error === null),
    answer: device.data
      ? answerOfDevice(device.data)
      : run?.state === 'succeeded' && run.result
        ? answerOfRun(run.result as PingResult)
        : null,
    failure:
      error?.message ??
      (over && run.state !== 'succeeded' ? (run.error ?? 'The ping was stopped.') : null),
  };
}

// -------------------------------------------------------------------- writes

export function useSavePrefix() {
  return useRpcMutation<SavedPrefix, PrefixInput>('ipam.prefix.save', {
    invalidates: ['ipam.'],
    errorToast: false,
  });
}

export function useDeletePrefix() {
  return useRpcMutation<DeletedPrefix, { id: string }>('ipam.prefix.delete', {
    invalidates: ['ipam.'],
    errorToast: 'That block could not be deleted',
  });
}

export function useSplitPrefix() {
  return useRpcMutation<SplitResult, SplitParams>('ipam.prefix.split', {
    invalidates: ['ipam.'],
    errorToast: false,
  });
}

export function useSaveAddress() {
  return useRpcMutation<SavedAddress, AddressInput>('ipam.address.save', {
    invalidates: ['ipam.'],
    errorToast: false,
  });
}

export function useDeleteAddress() {
  return useRpcMutation<DeletedAddress, { ip: string; scope: string }>('ipam.address.delete', {
    invalidates: ['ipam.'],
    errorToast: 'That record could not be deleted',
  });
}

export function useReserveAddress() {
  return useRpcMutation<ReservedAddresses, ReserveParams>('ipam.address.reserve', {
    invalidates: ['ipam.'],
    errorToast: false,
  });
}

/** Until when nobody wants to hear of a conflict. It does not make it go away. */
export function useDismissConflict() {
  return useRpcMutation<Conflict, DismissConflictParams>('ipam.conflict.dismiss', {
    invalidates: ['ipam.'],
    errorToast: false,
  });
}

export function useReopenConflict() {
  return useRpcMutation<{ reopened: boolean }, { id: string }>('ipam.conflict.reopen', {
    invalidates: ['ipam.'],
    errorToast: 'It could not be taken up again',
  });
}

/** "The clock is right now: the later times were wrong." */
export function useConfirmClock() {
  return useRpcMutation<ClockMoved, void>('ipam.clock.confirm', {
    invalidates: ['ipam.'],
    errorToast: 'The times were not moved',
  });
}

export function useUndoClock() {
  return useRpcMutation<ClockMoved, void>('ipam.clock.undo', {
    invalidates: ['ipam.'],
    errorToast: 'It could not be taken back',
  });
}

export function useSaveVlan() {
  return useRpcMutation<VlanRow, VlanInput>('ipam.vlan.save', {
    invalidates: ['ipam.'],
    errorToast: false,
  });
}

export function useDeleteVlan() {
  return useRpcMutation<DeletedVlan, { id: string }>('ipam.vlan.delete', {
    invalidates: ['ipam.'],
    errorToast: 'That VLAN record could not be deleted',
  });
}

/**
 * Works through the tables that were collected before; no device is asked, and
 * {@link useReread} is what asks them. It writes **evidence only**: the single
 * record it can create is a `discovered` prefix, which says in itself that
 * nobody has confirmed it.
 */
export function useSync() {
  return useRpcMutation<SyncResult, { device_ids?: string[] }>('ipam.sync', {
    invalidates: ['ipam.'],
    errorToast: 'The stored tables could not be worked through',
  });
}

/**
 * The only call that turns evidence into records, and it previews unless it is
 * told otherwise: `dry_run` defaults to `true` in the backend and this screen
 * always sends it explicitly.
 */
export function useLearn() {
  return useRpcMutation<LearnPlan, LearnParams>('ipam.learn', {
    invalidates: ['ipam.'],
    errorToast: false,
  });
}

export function useImport() {
  return useRpcMutation<ImportResult, ImportParams>('ipam.import', {
    invalidates: ['ipam.'],
    errorToast: false,
  });
}

export type { RpcError };
