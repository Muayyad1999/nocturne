/**
 * Reading and writing cameras. Every screen of them goes through here, so
 * that one saved name is right on every open list within the second
 * (`cameras.changed`), and every edit can be taken back from every screen.
 */

import { keepPreviousData, useQuery, useQueryClient, type UseQueryResult } from '@tanstack/react-query';
import { useState } from 'react';
import { useNavigate } from 'react-router';
import { create } from 'zustand';
import { rpc, subscribe } from '@/api/client';
import { failedTitle, toRpcError, type RpcError } from '@/api/errors';
import { invalidateMethods, rpcQueryKey, useEvent, useRpc } from '@/api/hooks';
import type { CameraList, CameraListParams } from '@/api/types/cameras/list';
import type { CameraOne } from '@/api/types/cameras/one';
import type { SwitchRow } from '@/api/types/cameras/place';
import type { CameraEdit, CameraSaved, CameraSaveParams } from '@/api/types/cameras/save';
import type { Job, JobStarted } from '@/api/types/core';
import { toast } from '@/design/Toast';
import { NAMES, SAVED } from '../words/list';

/** The most `cameras.list` answers at once. */
const PAGE = 1_000;

async function everyPage(params: CameraListParams): Promise<CameraList> {
  const first = await rpc<CameraList>('cameras.list', { ...params, limit: PAGE });
  const rows = [...first.rows];
  const known = new Set(rows.map((row) => row.device_id));
  let next = first.next;
  while (next) {
    const more = await rpc<CameraList>('cameras.list', { ...params, limit: PAGE, cursor: next });
    // One that moved to another page between the two answers comes twice.
    for (const row of more.rows) if (!known.has(row.device_id)) rows.push(row);
    for (const row of more.rows) known.add(row.device_id);
    next = more.rows.length > 0 ? more.next : undefined;
  }
  return { ...first, rows, next: undefined };
}

/** Every camera that fits, in walking order. While a new filter is asked the old rows stay. */
export function useCameras(params: CameraListParams, enabled = true): UseQueryResult<CameraList, RpcError> {
  const queryClient = useQueryClient();
  useEvent('cameras.changed', () => void invalidateMethods(queryClient, ['cameras.']));
  return useQuery<CameraList, RpcError>({
    queryKey: rpcQueryKey('cameras.list', { ...params, limit: PAGE }),
    queryFn: () => everyPage(params),
    placeholderData: keepPreviousData,
    enabled,
  });
}

export function useCamera(id: string): UseQueryResult<CameraOne, RpcError> {
  return useRpc<CameraOne>('cameras.get', { device_id: id }, { invalidateOn: ['cameras.changed'] });
}

/** The switches and boxes, with the building of each. */
export function useSwitches(enabled = true): UseQueryResult<SwitchRow[], RpcError> {
  return useRpc<SwitchRow[]>('cameras.switches', undefined, {
    enabled,
    invalidateOn: ['cameras.changed', 'devices.changed', 'collect.updated'],
  });
}

// ------------------------------------------------------------------- undo

/** Edits of this window that can be taken back, the last one at the end. */
const useSteps = create<{ steps: string[] }>(() => ({ steps: [] }));
const STEPS = 50;

function remember(step: string): void {
  useSteps.setState(({ steps }) => ({ steps: [...steps, step].slice(-STEPS) }));
}

function forget(step: string): void {
  useSteps.setState(({ steps }) => ({ steps: steps.filter((one) => one !== step) }));
}

export interface Saving {
  saving: boolean;
  /**
   * Saves and says so, with *Undo*. Undefined when it was refused: where
   * `onRefused` is given it is told why and shows it, else a toast does.
   */
  save: (
    rows: CameraEdit[],
    options?: {
      title?: string;
      quiet?: boolean;
      names?: ReadonlyMap<string, string>;
      onRefused?: (error: RpcError) => void;
    },
  ) => Promise<CameraSaved | undefined>;
  /** Takes back `step`, or the last edit of this window. */
  undo: (step?: string) => Promise<void>;
  /** Offers *Undo* for a step something else has made, such as taking in a list. */
  offerUndo: (title: string, step: string | undefined, description?: string) => void;
}

export function useSaving(): Saving {
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const [running, setRunning] = useState(0);

  const tellConflicts = (saved: CameraSaved, names?: ReadonlyMap<string, string>) => {
    if (saved.conflicts.length > 0) {
      toast.warning(SAVED.conflicts(saved.conflicts.length), {
        duration: null,
        description: saved.conflicts
          .slice(0, 3)
          .map((one) => SAVED.conflict(names?.get(one.device_id) ?? '', one.field, one.by))
          .join(' '),
      });
    }
    if (saved.login_left_out?.length) {
      toast.warning(SAVED.login, {
        duration: null,
        description: SAVED.loginWhy,
        action: { label: SAVED.loginOpen, onSelect: () => void navigate('/settings/credentials') },
      });
    }
    if (saved.kept?.length) toast.warning(SAVED.kept(saved.kept.length));
    if (saved.logins_kept?.length) {
      toast.warning(SAVED.loginsKept(saved.logins_kept), {
        duration: null,
        action: { label: SAVED.loginOpen, onSelect: () => void navigate('/settings/credentials') },
      });
    }
  };

  const undo = async (step = useSteps.getState().steps.at(-1)) => {
    if (!step) {
      toast.info(SAVED.nothingToUndo);
      return;
    }
    setRunning((count) => count + 1);
    try {
      const saved = await rpc<CameraSaved>('cameras.undo', { step });
      await invalidateMethods(queryClient, ['cameras.']);
      toast.success(SAVED.undone);
      tellConflicts(saved);
    } catch (error) {
      const { code, message } = toRpcError(error);
      // Nothing of it was taken back. Gone, or taken back already, stays so;
      // anything else can be put right, and the step is still there.
      const again = code !== 'not_found' && code !== 'conflict';
      toast.error(failedTitle(SAVED.undoFailed, error), {
        description: message,
        duration: null,
        action: again ? { label: SAVED.again, onSelect: () => void undo(step) } : undefined,
      });
    } finally {
      // Refused or done: a second press must reach the one before it.
      forget(step);
      setRunning((count) => count - 1);
    }
  };

  const offerUndo = (title: string, step: string | undefined, description?: string) => {
    if (step) remember(step);
    toast.success(title, {
      description,
      action: step ? { label: SAVED.undo, onSelect: () => void undo(step) } : undefined,
    });
  };

  return {
    saving: running > 0,
    undo,
    offerUndo,
    save: async (rows, { title, quiet, names, onRefused } = {}) => {
      if (rows.length === 0) {
        toast.info(NAMES.nothing);
        return { rows: [], conflicts: [] };
      }
      setRunning((count) => count + 1);
      try {
        const params: CameraSaveParams = { rows, ...(title ? { title } : {}) };
        const saved = await rpc<CameraSaved>('cameras.save', params);
        await invalidateMethods(queryClient, ['cameras.']);
        if (!quiet && saved.step) offerUndo(title ?? SAVED.saved, saved.step);
        else if (saved.step) remember(saved.step);
        tellConflicts(saved, names);
        return saved;
      } catch (error) {
        const refused = toRpcError(error);
        if (onRefused) onRefused(refused);
        else toast.error(failedTitle(SAVED.failed, error), { description: refused.message });
        return undefined;
      } finally {
        setRunning((count) => count - 1);
      }
    },
  };
}

// -------------------------------------------------------------------- jobs

/** Waits for a job that was just started and answers with how it ended. */
export async function finished(started: JobStarted, onProgress?: (job: Job) => void): Promise<Job> {
  return new Promise((resolve, reject) => {
    let settled = false;
    const settle = (act: () => void) => {
      if (settled) return;
      settled = true;
      unsubscribe();
      clearInterval(timer);
      act();
    };
    const look = async () => {
      try {
        const job = await rpc<Job>('jobs.get', { id: started.job_id });
        if (job.state === 'running') onProgress?.(job);
        else settle(() => resolve(job));
      } catch (error) {
        settle(() => reject(toRpcError(error)));
      }
    };
    const unsubscribe = subscribe<Job>('jobs.changed', ({ payload }) => {
      if (payload.id !== started.job_id) return;
      if (payload.state === 'running') onProgress?.(payload);
      // The event carries no result; the job itself does.
      else void look();
    });
    // An event can be lost with the connection, and nobody would wait for
    // ever for a list that has long been taken in.
    const timer = setInterval(() => void look(), 2_000);
    void look();
  });
}
