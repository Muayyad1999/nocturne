/**
 * Following a change through a job.
 *
 * `changes.plan` and `changes.apply` answer with a job id and then get on
 * with it, so the screen follows the job rather than waiting on the call (an
 * undo is applied by `changes.apply` too: `changes.rollback` only creates
 * it, and the screen opens it): live progress from `jobs.changed` and
 * `changes.progress`, and the outcome reported once, when it stops — taken
 * from the change record, because that is where the truth about the devices
 * is, and read again for it once the job has ended: the record on the screen
 * can still be the one from before. (`ui/src/pages/devices/useCollect.ts` is
 * the same pattern for collections.)
 */

import { useEffect, useRef, useState } from 'react';
import { useNavigate } from 'react-router';
import { rpc } from '@/api/client';
import { toRpcError } from '@/api/errors';
import { useRpc, useRpcMutation } from '@/api/hooks';
import type { Change, ChangeIdParams, JobStarted } from '@/api/types/changes';
import type { Job, JobCancelled } from '@/api/types/core';
import { toast } from '@/design/Toast';
import { plural } from '@/lib/format';

export interface ChangeJob {
  /** The job that is running, or the one that finished last. */
  job: Job | undefined;
  running: boolean;
  /** True while the request to start it is in flight. */
  starting: boolean;
  start: (params?: Record<string, unknown>) => void;
  cancel: () => void;
  /** Forget the finished job, so its banner goes away. */
  dismiss: () => void;
  /** The last error from starting it, when the screen shows it itself. */
  error: Error | null;
}

export interface ChangeJobOptions {
  /** Called once with the change as the job left it, and what opens its page. */
  onFinished?: (change: Change, open: () => void) => void;
  /** Shown in front of the message when the call itself is refused. */
  errorToast?: string | false;
}

/**
 * Starts one of the change pipeline's jobs and watches it. `method` is the
 * RPC to call; `id` is the change it is about.
 */
export function useChangeJob(method: string, id: string, options: ChangeJobOptions = {}): ChangeJob {
  const [jobId, setJobId] = useState<string | null>(null);
  /** The job whose outcome has already been announced. */
  const reported = useRef<string | null>(null);
  const onFinished = useRef(options.onFinished);
  onFinished.current = options.onFinished;

  const run = useRpcMutation<JobStarted, ChangeIdParams & Record<string, unknown>>(method, {
    errorToast: options.errorToast ?? false,
  });
  const cancelJob = useRpcMutation<JobCancelled, { id: string }>('jobs.cancel');

  const job = useRpc<Job>(
    'jobs.get',
    { id: jobId },
    { enabled: jobId !== null, invalidateOn: ['jobs.changed', 'changes.progress'] },
  );
  const navigate = useNavigate();

  const data = job.data;
  const running = data?.state === 'running';

  // The change record is the outcome; the job only says the work has stopped.
  // It is asked for here and not taken from the cache: the events that refresh
  // the two come side by side, and a plan that was made was announced as one
  // that could not be whenever the job's was answered first.
  useEffect(() => {
    if (!data || data.state === 'running' || reported.current === data.id) return;
    reported.current = data.id;
    rpc<Change>('changes.get', { id }).then(
      (change) => onFinished.current?.(change, () => void navigate(`/changes/${id}`)),
      (error: unknown) =>
        toast.error('How the change ended could not be read', { description: toRpcError(error).message }),
    );
  }, [data, id, navigate]);

  return {
    job: data,
    running,
    starting: run.isPending,
    error: run.error,
    start: (params) => {
      run.mutate({ id, ...params }, { onSuccess: (started) => setJobId(started.job_id) });
    },
    cancel: () => {
      if (jobId) cancelJob.mutate({ id: jobId });
    },
    dismiss: () => setJobId(null),
  };
}

/** What an apply or a rollback did, in one sentence, from the change record. */
export function describeOutcome(change: Change): { title: string; detail?: string; tone: 'ok' | 'warn' | 'crit' } {
  const results = change.targets.map((target) => target.result);
  const count = (...states: string[]) =>
    results.filter((result) => result && states.includes(result.state)).length;
  const applied = count('applied');
  const rolled = count('rolled_back');
  const kept = count('left_as_is');
  const bad = count('failed', 'rollback_failed', 'guard_fired');
  const first = change.targets.find((target) =>
    ['failed', 'rollback_failed', 'guard_fired', 'left_as_is'].includes(target.result?.state ?? ''),
  );

  if (change.state === 'applied') {
    // Applied, with something left for a person to do: it could not be saved.
    const left = results.find((result) => result?.error)?.error;
    const unchecked = results.some((result) =>
      result?.verification.some((check) => check.name === 'configuration' && check.not_run),
    );
    const detail =
      left ??
      (unchecked
        ? 'Every line was accepted. Not every configuration could be checked against a prediction: read what is different.'
        : undefined);
    return {
      title: `${unchecked ? 'Applied' : 'Applied and verified'} on ${plural(applied, 'device')}`,
      ...(detail ? { detail } : {}),
      tone: left ? 'warn' : 'ok',
    };
  }
  if (change.state === 'rolled_back') {
    return {
      title: `Rolled back on ${plural(rolled, 'device')}`,
      detail: first?.result?.error ?? results.find((result) => result?.error)?.error ?? undefined,
      tone: 'warn',
    };
  }
  if (kept > 0) {
    return {
      title: `Did not go through: ${plural(kept, 'device')} ${kept === 1 ? 'keeps' : 'keep'} what was accepted`,
      detail: first?.result?.error ?? undefined,
      tone: 'crit',
    };
  }
  if (change.state === 'partially_applied') {
    return {
      title: `${plural(applied, 'device')} changed, ${bad + rolled} not`,
      detail: first?.result?.error ?? undefined,
      tone: 'warn',
    };
  }
  if (change.state === 'cancelled') return { title: 'Cancelled', tone: 'warn' };
  return {
    title: bad === 0 ? 'The change did not finish' : `Failed on ${plural(bad, 'device')}`,
    detail: first?.result?.error ?? undefined,
    tone: 'crit',
  };
}

/**
 * Reports a finished apply (an undo's included) as a toast. It names the
 * change and leads to it: it is still on the screen, and in the bell, when
 * the person has gone on to something else.
 */
export function reportOutcome(change: Change, open: () => void): void {
  const outcome = describeOutcome(change);
  const say = { ok: toast.success, warn: toast.warning, crit: toast.error }[outcome.tone];
  say(`${outcome.title}: ${change.title}`, {
    description: outcome.detail,
    action: { label: 'Open the change', onSelect: open },
  });
}
