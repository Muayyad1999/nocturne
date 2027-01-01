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

import { useQueryClient } from '@tanstack/react-query';
import { useEffect, useRef, useState } from 'react';
import { useNavigate } from 'react-router';
import { rpcQueryKey, useRpc, useRpcMutation } from '@/api/hooks';
import type { Change, ChangeIdParams, JobStarted } from '@/api/types/changes';
import type { Job, JobCancelled } from '@/api/types/core';
import { toast } from '@/design/Toast';
import { plural } from '@/lib/format';
import { asSentence } from './radio/words';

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
  /**
   * Called once with the change as the job left it, that job, and what opens
   * the change's page.
   */
  onFinished?: (change: Change, job: Job, open: () => void) => void;
  /** Shown in front of the message when the call itself is refused. */
  errorToast?: string | false;
}

/** How long to wait before a change that could not be read is asked for again. */
const READ_AGAIN_MS = 2_000;
/** The same, where the read was broken off by another one. A wait all the same: a read can also end at once with no answer. */
const TAKEN_OVER_MS = 50;

/**
 * The job after whose end the change `id` has been read once more; nothing
 * until then. A change is marked just before its job ends, and the two are
 * read side by side: where the job's answer comes first, the change on the
 * page is the one from before, and nobody may be told how it ended from that.
 */
export function useReadAfter(
  endedJob: string | undefined,
  id: string,
  /** Told the first time it could not be read. It is asked for again all the same. */
  onUnread?: (error: Error) => void,
): string | undefined {
  const queryClient = useQueryClient();
  const [read, setRead] = useState<string>();
  const unread = useRef(onUnread);
  unread.current = onUnread;

  useEffect(() => {
    if (endedJob === undefined) return;
    const queryKey = rpcQueryKey('changes.get', { id });
    const state = () => queryClient.getQueryState(queryKey);
    const before = state()?.dataUpdateCount ?? 0;
    let over = false;
    let told = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    // The first time a read that is under way is broken off: it may have begun
    // before the job ended. One that breaks off this one in turn began later
    // and is as good, so it is waited for.
    const ask = async (cancelRefetch: boolean) => {
      await queryClient.refetchQueries({ queryKey, exact: true }, { cancelRefetch });
      if (over) return;
      if ((state()?.dataUpdateCount ?? 0) > before) {
        setRead(endedJob);
        return;
      }
      const failed = state()?.status === 'error' ? state()?.error : null;
      if (failed && !told) {
        told = true;
        unread.current?.(failed);
      }
      timer = setTimeout(() => void ask(false), failed ? READ_AGAIN_MS : TAKEN_OVER_MS);
    };
    void ask(true);
    return () => {
      over = true;
      clearTimeout(timer);
    };
  }, [endedJob, id, queryClient]);

  return read;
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

  // The change record is the outcome; the job only says the work has stopped.
  const change = useRpc<Change>('changes.get', { id }, { invalidateOn: ['changes.changed'] });

  const data = job.data;
  const running = data?.state === 'running';

  const readAfter = useReadAfter(data && !running ? data.id : undefined, id, (error) =>
    toast.error('How the change ended could not be read', { description: error.message }),
  );

  useEffect(() => {
    if (readAfter === undefined || readAfter !== data?.id || reported.current === readAfter) return;
    if (!change.data) return;
    reported.current = readAfter;
    onFinished.current?.(change.data, data, () => void navigate(`/changes/${id}`));
  }, [data, readAfter, change.data, id, navigate]);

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

export interface Outcome {
  title: string;
  detail?: string;
  tone: 'ok' | 'warn' | 'crit';
}

/** What an apply or a rollback did, in one sentence, from the change record. */
export function describeOutcome(change: Change): Outcome {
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
 * How a planning ended, in one sentence. The engine writes down what became of
 * every device, also when it is stopped: one it had not finished with has no
 * plan afterwards, not the one from before. Only a job that broke off before
 * it wrote anything leaves the old plans standing. `read`: what there is to read now.
 */
export function describePlanning(
  change: Pick<Change, 'targets'>,
  job: Pick<Job, 'state' | 'error'>,
  read: string,
): Outcome {
  const missing = change.targets.filter((target) => target.plan == null).length;
  const before = 'Nothing new was written down: what is shown is from before.';
  if (job.state === 'cancelled') {
    return {
      title: 'Planning was stopped',
      detail: missing === 0 ? before : `${plural(missing, 'device')} ${missing === 1 ? 'has' : 'have'} no plan now.`,
      tone: 'warn',
    };
  }
  if (missing > 0) return { title: `${plural(missing, 'device')} could not be planned`, tone: 'warn' };
  if (job.state === 'failed') {
    return {
      title: 'The change could not be planned again',
      detail: job.error ? `${asSentence(job.error)} ${before}` : before,
      tone: 'crit',
    };
  }
  return { title: 'Planned', detail: `Read the ${read} below before approving.`, tone: 'ok' };
}

/**
 * Reports how a job of this page ended (an undo's apply included) as a toast.
 * With `about` it names the change and leads to it: it is still on the screen,
 * and in the bell, when the person has gone on to something else.
 */
export function reportOutcome(outcome: Outcome, about?: { change: Change; open: () => void }): void {
  const say = { ok: toast.success, warn: toast.warning, crit: toast.error }[outcome.tone];
  say(about ? `${outcome.title}: ${about.change.title}` : outcome.title, {
    description: outcome.detail,
    ...(about ? { action: { label: 'Open the change', onSelect: about.open } } : {}),
  });
}
