/**
 * Everything this screen reads and writes.
 *
 * Discovery is a feature crate, and the screen reaches four things outside it
 * by name, each of which a build may not have: `credentials.list` (the SNMP
 * credentials to try and the one to attach, by name only), `devices.list`
 * (seeds for a crawl, and where an added find went), `devices.facets` (sites
 * and roles already in use, offered while typing) and `settings.get` for the
 * `discovery` section (the bounds every scan is held to). Each degrades to a
 * sentence when absent, never to a guess.
 *
 * It is live by events. The scans list moves on `discovery.finished` and
 * `discovery.scans_changed`; an open scan is re-read on `discovery.finished`,
 * on `discovery.progress` (the engine's signal that finds have stopped
 * streaming and are to be read instead), and whenever the inventory or the
 * ignore list moves, because where each find stands is re-evaluated on every
 * read. Finds that stream in (`discovery.found`) are merged without a read.
 */

import { useEffect, useMemo, useRef, useState } from 'react';
import { useEvent, useHasMethod, useRpc, useRpcMutation } from '@/api/hooks';
import type { RpcError } from '@/api/errors';
import type { Credential, DeviceRow, Facets, Job, JobCancelled } from '@/api/types/core';
import type {
  AddParams,
  AddPreview,
  AddResult,
  CrawlRequest,
  DiscoveryFoundEvent,
  DiscoveryProgressEvent,
  DiscoverySettings,
  Found,
  IgnoreParams,
  IgnoreResult,
  Ignored,
  Scan,
  ScanDeleteResult,
  ScanGetResult,
  ScanRequest,
  StartedScan,
  Suggestions,
  UnignoreResult,
} from '@/api/types/discovery';
import { PAGE } from './live';
import { findKey } from './reading';

/** Is discovery in this build? `undefined` while `app.methods` is on its way. */
export function useDiscoveryInstalled(): boolean | undefined {
  return useHasMethod('discovery.scan');
}

/** Scans kept, newest first. The engine keeps `keep_scans` of them (20 by default). */
export function useScans() {
  return useRpc<Scan[]>('discovery.scans', { limit: 200 }, {
    invalidateOn: ['discovery.finished', 'discovery.scans_changed'],
  });
}

export interface FindsQuery {
  onlyNew: boolean;
  query: string;
  limit: number;
}

/** What the table needs about one scan: the record, its finds, and how many there are. */
export interface ScanFinds {
  read: ScanGetResult | undefined;
  /** Finds that streamed in for this scan since the page opened it. */
  streamed: readonly Found[];
  /** False once the engine has said it stopped streaming finds for this scan. */
  streaming: boolean;
  isPending: boolean;
  error: RpcError | null;
  refetch: () => void;
}

export function useScanFinds(scanId: string | null, { onlyNew, query, limit }: FindsQuery): ScanFinds {
  const params = useMemo(() => {
    if (scanId === null) return undefined;
    const trimmed = query.trim();
    return {
      scan_id: scanId,
      ...(onlyNew ? { only_new: true } : {}),
      ...(trimmed ? { query: trimmed } : {}),
      limit,
    };
  }, [scanId, onlyNew, query, limit]);

  const read = useRpc<ScanGetResult>('discovery.scan_get', params, {
    enabled: scanId !== null,
    invalidateOn: [
      'discovery.finished',
      'discovery.progress',
      'discovery.added',
      'discovery.ignored_changed',
      'devices.changed',
    ],
  });

  // Streamed finds belong to one scan; opening another starts from nothing.
  const [streamed, setStreamed] = useState<{ scanId: string | null; hosts: Found[]; streaming: boolean }>(
    { scanId, hosts: [], streaming: true },
  );
  const current = streamed.scanId === scanId ? streamed : { scanId, hosts: [], streaming: true };
  useEffect(() => {
    setStreamed((state) => (state.scanId === scanId ? state : { scanId, hosts: [], streaming: true }));
  }, [scanId]);

  useEvent<DiscoveryFoundEvent>('discovery.found', (payload) => {
    if (payload.scan_id !== scanId) return;
    setStreamed((state) => {
      const base = state.scanId === scanId ? state : { scanId, hosts: [], streaming: true };
      const key = findKey(payload.host);
      const hosts = base.hosts.filter((host) => findKey(host) !== key);
      hosts.push(payload.host);
      return { ...base, hosts };
    });
  });
  useEvent<DiscoveryProgressEvent>('discovery.progress', (payload) => {
    if (payload.scan_id !== scanId || payload.streaming) return;
    setStreamed((state) => (state.scanId === scanId ? { ...state, streaming: false } : state));
  });

  // A free-text query is matched by the engine, so streamed finds cannot be
  // filtered here; while one is typed and the scan runs, the read is repeated
  // instead — at most once a second, however fast hosts answer.
  const lastRefetch = useRef(0);
  const refetch = read.refetch;
  useEvent<DiscoveryFoundEvent>('discovery.found', (payload) => {
    if (payload.scan_id !== scanId || query.trim() === '') return;
    const now = Date.now();
    if (now - lastRefetch.current < 1_000) return;
    lastRefetch.current = now;
    void refetch();
  });

  return {
    read: read.data,
    streamed: current.hosts,
    streaming: current.streaming,
    isPending: read.isPending && scanId !== null,
    error: read.error,
    refetch: () => void refetch(),
  };
}

/** The job behind a scan: progress while it runs, and its log. */
export function useScanJob(jobId: string, enabled: boolean) {
  return useRpc<Job>('jobs.get', jobId ? { id: jobId } : undefined, {
    enabled: enabled && jobId !== '',
    invalidateOn: ['jobs.changed', 'jobs.log'],
  });
}

export function useSuggestions(enabled: boolean) {
  return useRpc<Suggestions>('discovery.suggest', undefined, { enabled });
}

export function useDiscoverySettings() {
  return useRpc<DiscoverySettings>('settings.get', { section: 'discovery' }, {
    invalidateOn: ['settings.changed'],
  });
}

export function useCredentials() {
  return useRpc<Credential[]>('credentials.list', undefined, {
    invalidateOn: ['credentials.changed'],
  });
}

export function useDevices() {
  return useRpc<DeviceRow[]>('devices.list', undefined, {
    invalidateOn: ['devices.changed'],
  });
}

export function useFacets() {
  return useRpc<Facets>('devices.facets', undefined, { invalidateOn: ['devices.changed'] });
}

export function useIgnored(enabled = true) {
  return useRpc<Ignored[]>('discovery.ignored', undefined, {
    enabled,
    invalidateOn: ['discovery.ignored_changed'],
  });
}

/**
 * What `discovery.add` would create. Same params as the add itself, so the
 * preview cannot disagree with the import; re-read when the inventory or the
 * ignore list moves, because both decide what is skipped.
 */
export function usePreview(params: AddParams | null) {
  return useRpc<AddPreview>('discovery.preview', params ?? undefined, {
    enabled: params !== null,
    invalidateOn: ['devices.changed', 'discovery.ignored_changed'],
  });
}

// -------------------------------------------------------------------- writes

export function useStartScan() {
  return useRpcMutation<StartedScan, ScanRequest>('discovery.scan', {
    invalidates: ['discovery.scans'],
    errorToast: false,
  });
}

export function useStartCrawl() {
  return useRpcMutation<StartedScan, CrawlRequest>('discovery.crawl', {
    invalidates: ['discovery.scans'],
    errorToast: false,
  });
}

/** Stops the job behind a running scan; what it found so far is kept. */
export function useStopScan() {
  return useRpcMutation<JobCancelled, { id: string }>('jobs.cancel', {
    errorToast: 'The scan could not be stopped',
  });
}

export function useAdd() {
  return useRpcMutation<AddResult, AddParams>('discovery.add', {
    invalidates: ['discovery.', 'devices.'],
    errorToast: false,
  });
}

export function useIgnore() {
  return useRpcMutation<IgnoreResult, IgnoreParams>('discovery.ignore', {
    invalidates: ['discovery.'],
    errorToast: false,
  });
}

export function useUnignore() {
  return useRpcMutation<UnignoreResult, { addresses: string[] }>('discovery.unignore', {
    invalidates: ['discovery.'],
    errorToast: 'The addresses are still ignored',
  });
}

export function useDeleteScans() {
  return useRpcMutation<ScanDeleteResult, { scan_ids: string[] }>('discovery.scan_delete', {
    invalidates: ['discovery.scans'],
    errorToast: 'The scan was not deleted',
  });
}

export { PAGE };
export type { RpcError };
