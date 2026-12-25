/**
 * How far a change is while it is being applied.
 *
 * The engine writes what it did on a device into the change when it is done
 * with that device. Until then the record says `pending` and has no step
 * (`crates/nocturne-changes/src/apply.rs`). What has happened so far is in the
 * log of the job that applies the change, one line for each step, from the
 * first one on. So a page that is opened in the middle tells the same as one
 * that was open all the time, which `changes.progress` alone could not give:
 * here that event only says that there is something new to read.
 */

import type { ChangeView, Step } from '@/api/types/changes';
import type { Job, JobLine } from '@/api/types/core';

/** `SW1: drift check — the running configuration is still the one the plan was computed against` */
const STEP = /: ([a-z][a-z_ ]*) — (.*)$/s;

function stepOf({ message, level, ts }: JobLine, device: string): Step | undefined {
  // The line begins with the device's name, which may hold a colon or a dash of its own.
  const said = message.startsWith(`${device}: `) ? message.slice(device.length) : message;
  const [, name, detail = ''] = STEP.exec(said) ?? [];
  return name === undefined ? undefined : { name, ok: level !== 'error', detail, at: ts };
}

/**
 * `change` with the steps reported so far on every device that is being
 * worked on. What the engine has written down itself is left as it is, and a
 * device nothing was reported of still waits.
 */
export function withSteps(
  change: ChangeView,
  job: Job | undefined,
  names: ReadonlyMap<string, string>,
): ChangeView {
  if (change.state !== 'applying' || job === undefined || job.id !== change.job_id) return change;
  let found = false;
  const targets = change.targets.map((target) => {
    if (target.result != null && target.result.state !== 'pending') return target;
    const steps = job.log
      .filter((line) => line.device_id === target.device_id)
      .map((line) => stepOf(line, names.get(target.device_id) ?? target.device_id))
      .filter((step) => step !== undefined);
    const [first] = steps;
    if (!first) return target;
    found = true;
    return {
      ...target,
      result: {
        sent: [],
        verification: [],
        transcript: '',
        ...target.result,
        state: 'applying' as const,
        started_at: first.at,
        steps,
      },
    };
  });
  return found ? { ...change, targets } : change;
}

/** How far a change has come, as far as it is known. */
export type Underway =
  /** The change holds every step that has been reported. */
  | { status: 'known' }
  | { status: 'reading' }
  | { status: 'unreadable'; why: string }
  /** Nobody drives it any more: Nocturne was closed in the middle, or the job broke off. */
  | { status: 'interrupted'; why: string };

/** `read`: the answer of `jobs.get` for the job the change names. */
export function underway(
  change: ChangeView,
  read: { data: Job | undefined; error: Error | null },
): Underway {
  if (change.state !== 'applying') return { status: 'known' };
  if (change.job_id == null) return { status: 'unreadable', why: 'this change names no job' };
  const job = read.data?.id === change.job_id ? read.data : undefined;
  // A change is marked before its job ends, and a job that has marked one never fails.
  if (job?.state === 'failed') {
    return { status: 'interrupted', why: job.error ?? 'the job that was applying it has failed' };
  }
  if (job || change.targets.some((target) => target.result?.state === 'applying')) {
    return { status: 'known' };
  }
  return read.error ? { status: 'unreadable', why: read.error.message } : { status: 'reading' };
}
