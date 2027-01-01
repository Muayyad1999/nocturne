/**
 * What `labs.twin` does, in words: the seven steps its job counts, and how
 * true a copy came out. Plain functions, so that the sentences are tested
 * and not only looked at.
 */

import type { Job } from '@/api/types/core';
import type { CompareCounts, CopyOf, TwinNode, TwinTable } from '@/api/types/lab';
import { plural } from '@/lib/format';

/** The steps of the job, in order; its `done` counts them (`nocturne-lab/src/twin.rs`). */
export const TWIN_STEPS = [
  'Reading the devices',
  'Backing up the devices',
  'Building the lab',
  'Starting the lab',
  'Logging in to the copies and reading them',
  'Backing up the copies',
  'Comparing each copy with its device',
] as const;

/** From this many finished steps on, the lab is in the list, whatever happens to the rest. */
const LAB_EXISTS = 3;

export type StepState = 'done' | 'now' | 'waiting' | 'stopped';

export interface Step {
  label: string;
  state: StepState;
  /** How far the step is: "2 of 5". */
  detail: string;
}

/** The job as lines that fill in. */
export function twinSteps(job: Pick<Job, 'state' | 'done' | 'message'>): Step[] {
  return TWIN_STEPS.map((label, index) => {
    if (job.state === 'succeeded' || index < job.done) return { label, state: 'done', detail: '' };
    if (index > job.done) return { label, state: 'waiting', detail: '' };
    // The message is the step's own label, with the count behind it.
    const detail = job.message.startsWith(`${label}: `) ? job.message.slice(label.length + 2) : '';
    return { label, state: job.state === 'running' ? 'now' : 'stopped', detail };
  });
}

/** What is left behind by a job somebody stopped. */
export function stoppedWords(job: Pick<Job, 'done'>): string {
  return job.done >= LAB_EXISTS
    ? 'The lab had been built by then, and it stays in the list. Its devices are read and backed up when it is started next.'
    : 'No lab was made. Nothing was changed on any device.';
}

/** "207 of 207 lines of its configuration", never without what is missing beside it. */
export function linesWords(of: Pick<CopyOf, 'accepted' | 'config_lines'>): string {
  return `${of.accepted} of ${plural(of.config_lines, 'line')}`;
}

/** Whether nothing of the device is missing from the copy, as far as anybody can tell. */
export function isWhole(of: Pick<CopyOf, 'accepted' | 'config_lines' | 'missing'>): boolean {
  return of.accepted === of.config_lines && of.missing.length === 0;
}

/** One table in a few words. */
export function tableWords(table: CompareCounts & { known?: boolean }): string {
  if (table.known === false) return 'not read from both';
  const { same, explained, different } = table;
  const all = same + explained + different;
  if (all === 0) return 'empty on both';
  if (different > 0) return `${different} of ${plural(all, 'row')} differ${different === 1 ? 's' : ''}`;
  if (explained > 0) return `the same, but for ${plural(explained, 'row')} the lab explains`;
  return all === 1 ? 'the same' : `the same, all ${all} rows`;
}

/** Whether a table says that something is wrong with the copy, or that nobody knows. */
export function tableTone(table: TwinTable): 'ok' | 'warn' | 'idle' {
  if (!table.known) return 'idle';
  return table.different > 0 ? 'warn' : 'ok';
}

/**
 * A copy that took every line, has nothing missing, can be worked with and
 * shows what its device shows. A table nobody could compare is not one that
 * is the same.
 */
export function isTrueCopy(node: TwinNode): boolean {
  const { copy } = node;
  return (
    isWhole(node) &&
    copy != null &&
    !copy.opened &&
    !copy.error &&
    copy.problems.length === 0 &&
    !copy.not_backed_up &&
    copy.tables.every((table) => table.known && table.different === 0)
  );
}
