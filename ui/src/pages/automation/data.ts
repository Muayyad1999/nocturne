/**
 * The reads every tab shares.
 *
 * Each query names the events that make it stale, so the screen follows the
 * backend rather than polling it: a run starting or ending publishes
 * `automation.runs.changed`, saving a task, template, playbook, schedule or
 * trigger publishes its own `*.changed`, and a schedule or trigger firing
 * publishes `schedules.fired` / `triggers.fired`.
 */

import { useQuery, type UseQueryResult } from '@tanstack/react-query';
import { rpc } from '@/api/client';
import type { RpcError } from '@/api/errors';
import { useRpc } from '@/api/hooks';
import type {
  AnsibleStatus,
  Playbook,
  Run,
  RunDetail,
  Schedule,
  SelectedDevices,
  Selector,
  Task,
  Template,
  Trigger,
} from '@/api/types/automation';
import type { DeviceRow, Facets } from '@/api/types/core';

/**
 * Which RPC methods this build answers. Nocturne is assembled from feature
 * crates, so automation may simply not be there; asking once lets the screen
 * say so instead of showing controls that fail.
 */

/** Every device, for names, lab pills and the filter's own vocabulary. */
export function useDevices() {
  return useRpc<DeviceRow[]>('devices.list', undefined, {
    invalidateOn: ['devices.changed', 'devices.state'],
  });
}

export function useFacets() {
  return useRpc<Facets>('devices.facets', undefined, { invalidateOn: ['devices.changed'] });
}

/** Lab device ids, so anything from a simulator can carry its pill. */
export function useLabDevices(): Set<string> {
  const devices = useDevices();
  return new Set(
    (devices.data ?? []).filter((device) => device.lab !== undefined && device.lab !== null).map((device) => device.id),
  );
}

export function useRuns(limit = 50) {
  return useRpc<Run[]>('runner.runs', { limit }, { invalidateOn: ['automation.runs.changed'] });
}

/**
 * A read of what a run stored, with its secrets hidden or, `inClear`, as the
 * devices wrote it.
 *
 * Each read in clear is an entry of the audit trail, so it is made once for
 * one look: not again because the window was focused or some other run ended.
 * A run that is over does not change. Nor is it kept: the text leaves memory
 * with the view that showed it.
 */
export function useStored<T>(
  method: string,
  params: Record<string, unknown>,
  { inClear, enabled = true }: { inClear: boolean; enabled?: boolean },
): UseQueryResult<T, RpcError> {
  const hidden = useRpc<T>(method, params, {
    enabled: enabled && !inClear,
    invalidateOn: ['automation.runs.changed'],
  });
  const asked = { ...params, redact: false };
  const clear = useQuery<T, RpcError>({
    // Another key while it is not wanted: a query that is still watched is kept.
    queryKey: inClear ? ['in-clear', method, asked] : ['in-clear'],
    queryFn: () => rpc<T>(method, asked),
    enabled: enabled && inClear,
    staleTime: 'static',
    gcTime: 0,
  });
  // While it is being read, what is on screen stays: whoever opened a device
  // or searched for something keeps their place.
  const waiting = clear.data === undefined && clear.error === null && hidden.data !== undefined;
  return inClear && !waiting ? clear : hidden;
}

export function useRun(runId: string, inClear: boolean) {
  return useStored<RunDetail>('runner.get', { run_id: runId }, { inClear });
}

export function useTasks() {
  return useRpc<Task[]>('tasks.list', undefined, {
    invalidateOn: ['tasks.changed', 'automation.runs.changed'],
  });
}

export function useTemplates() {
  return useRpc<Template[]>('templates.list', undefined, { invalidateOn: ['templates.changed'] });
}

export function usePlaybooks() {
  return useRpc<Playbook[]>('playbooks.list', undefined, { invalidateOn: ['playbooks.changed'] });
}

export function useSchedules() {
  return useRpc<Schedule[]>('schedules.list', undefined, {
    invalidateOn: ['schedules.changed', 'schedules.fired'],
  });
}

export function useTriggers() {
  return useRpc<Trigger[]>('triggers.list', undefined, {
    invalidateOn: ['triggers.changed', 'triggers.fired'],
  });
}

export function useAnsibleStatus() {
  return useRpc<AnsibleStatus>('ansible.status');
}

/**
 * What a selection means right now (`tasks.devices`). The same method answers
 * for a saved task and for one being written, which is exactly what a filter
 * editor needs: the count under the form is the truth, not an estimate.
 */
export function useSelectedDevices(selector: Selector | null) {
  return useRpc<SelectedDevices>(
    'tasks.devices',
    selector === null ? undefined : selector,
    { enabled: selector !== null, invalidateOn: ['devices.changed'] },
  );
}
