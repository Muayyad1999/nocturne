/**
 * What a button of an answer does: lead somewhere, or call a method. The
 * engine writes the offer beside what it repairs; here it is carried out.
 */

import { useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { useLocation, useNavigate } from 'react-router';
import { rpc } from '@/api/client';
import { toRpcError } from '@/api/errors';
import { invalidateMethods } from '@/api/hooks';
import type { CameraSaveParams } from '@/api/types/cameras/save';
import type { Offer } from '@/api/types/cameras/place';
import type { JobStarted } from '@/api/types/core';
import { toast } from '@/design/Toast';
import { describeOutcome } from '@/pages/devices/useCollect';
import { finished, useSaving } from './frame/data';
import { JOB } from './words/list';

/** Tables of a switch that say where something hangs. */
export const TABLES = ['mac_table', 'arp', 'neighbors', 'interfaces'] as const;

function isStarted(answer: unknown): answer is JobStarted {
  return typeof answer === 'object' && answer !== null && 'job_id' in answer;
}

/**
 * Where an offer leads. A form that opens over the list (`/cameras?box=…`)
 * leaves the list below it as somebody has filtered it.
 */
export function stays(here: { pathname: string; search: string }, go: string): string {
  const [path, asked = ''] = go.split('?');
  const wanted = new URLSearchParams(asked);
  if (path !== here.pathname || !wanted.has('box')) return go;
  const search = new URLSearchParams(here.search);
  search.delete('port');
  for (const [key, value] of wanted) search.set(key, value);
  return `${path}?${search}`;
}

export interface Offers {
  busy: boolean;
  run: (offer: Offer) => Promise<void>;
  /** Reads the tables of these switches now. */
  readSwitches: (ids: readonly string[], label: string) => Promise<void>;
}

export function useOffers(): Offers {
  const navigate = useNavigate();
  const here = useLocation();
  const queryClient = useQueryClient();
  const { save, saving } = useSaving();
  const [running, setRunning] = useState(0);

  const call = async (label: string, method: string, params: unknown) => {
    setRunning((count) => count + 1);
    try {
      const answer = await rpc<unknown>(method, params);
      if (isStarted(answer)) {
        toast.info(JOB.started(label));
        const job = await finished(answer);
        await invalidateMethods(queryClient, ['cameras.']);
        if (method === 'collect.run') {
          // A reading that half of the switches refused is no success.
          const { title, detail, failed } = describeOutcome(job);
          (failed ? toast.warning : toast.success)(title, { description: detail });
        } else if (job.state !== 'succeeded') {
          toast.error(label, { description: job.error ?? undefined });
        }
      } else {
        await invalidateMethods(queryClient, ['cameras.']);
      }
    } catch (error) {
      toast.error(label, { description: toRpcError(error).message });
    } finally {
      setRunning((count) => count - 1);
    }
  };

  return {
    busy: running > 0 || saving,
    readSwitches: (ids, label) => call(label, 'collect.run', { device_ids: ids, kinds: TABLES }),
    run: async ({ label, does }) => {
      if ('go' in does) {
        await navigate(stays(here, does.go));
      } else if (does.method === 'cameras.save') {
        // Through the one door of edits, which can take it back.
        const { rows, title } = does.params as CameraSaveParams;
        await save(rows, { title: title ?? label });
      } else {
        await call(label, does.method, does.params);
      }
    },
  };
}
