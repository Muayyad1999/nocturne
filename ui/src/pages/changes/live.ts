/**
 * How far a change is while it is being applied.
 *
 * The engine writes what it did on a device into the change twice: just before
 * the device may be changed (`applying`, with the steps up to there, which is
 * what is left to go by if Nocturne does not live to write more), and when it is
 * done with it. Before the first the record says `pending` and has no step
 * (`crates/nocturne-changes/src/apply.rs`). Everything in between is only in the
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

/** What `all` has beyond `known`. Each of `known` stands for one of `all`: a step can be taken twice, and say the same. */
function beyond(all: readonly Step[], known: readonly Step[]): Step[] {
  const left = [...known];
  return all.filter((step) => {
    const at = left.findIndex((was) => was.name === step.name && was.detail === step.detail);
    if (at >= 0) left.splice(at, 1);
    return at < 0;
  });
}

/**
 * `change` with the steps reported so far on every device that is being
 * worked on: those the engine has written down, and after them those only the
 * log of the job has. A device that is done with is left as the engine wrote
 * it, and one nothing was reported of still waits.
 */
export function withSteps(
  change: ChangeView,
  job: Job | undefined,
  names: ReadonlyMap<string, string>,
): ChangeView {
  if (change.state !== 'applying' || job === undefined || job.id !== change.job_id) return change;
  let found = false;
  const targets = change.targets.map((target) => {
    const state = target.result?.state ?? 'pending';
    if (state !== 'pending' && state !== 'applying') return target;
    const written = target.result?.steps ?? [];
    const logged = job.log
      .filter((line) => line.device_id === target.device_id)
      .map((line) => stepOf(line, names.get(target.device_id) ?? target.device_id))
      .filter((step) => step !== undefined);
    const more = beyond(logged, written);
    const [first] = more;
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
        started_at: written.length > 0 ? (target.result?.started_at ?? first.at) : first.at,
        steps: [...written, ...more],
      },
    };
  });
  return found ? { ...change, targets } : change;
}

/** How far a change has come, as far as it is known. */
export type Underway =
  /** Every step that has been reported is there. */
  | { status: 'known' }
  | { status: 'reading' }
  | { status: 'unreadable'; why: string }
  /** Nobody drives it any more: Nocturne was closed in the middle, or the job broke off. */
  | { status: 'interrupted'; why: string };

/**
 * `read`: the answer of `jobs.get` for the job the change names. `readAfter`:
 * the job after whose end the change was read once more. A change is marked
 * just before its job ends, so one that is still `applying` then was left so:
 * closing Nocturne cancels every job, and a radio change waits for the next
 * start ("Shutdown" in `docs/dev/spec-radio.md`).
 */
export function underway(
  change: ChangeView,
  read: { data: Job | undefined; error: Error | null },
  readAfter?: string,
): Underway {
  if (change.state !== 'applying') return { status: 'known' };
  if (change.job_id == null) return { status: 'unreadable', why: 'this change names no job' };
  const job = read.data?.id === change.job_id ? read.data : undefined;
  // A job that has marked its change never fails, so this needs no second look.
  if (job?.state === 'failed') {
    return { status: 'interrupted', why: job.error ?? 'the job that was applying it has failed' };
  }
  if (job && job.state !== 'running') {
    return readAfter === job.id
      ? { status: 'interrupted', why: job.error ?? 'the job that was applying it ended before it was done' }
      : { status: 'reading' };
  }
  if (job) return { status: 'known' };
  return read.error ? { status: 'unreadable', why: read.error.message } : { status: 'reading' };
}
