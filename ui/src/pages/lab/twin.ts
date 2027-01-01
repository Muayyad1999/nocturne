/**
 * What `labs.twin` does, in words: the seven steps its job counts, and how
 * true a copy came out. Plain functions, so that the sentences are tested
 * and not only looked at.
 */

import type { Job } from '@/api/types/core';
import type { CompareCounts, CopyOf, TwinForecast, TwinNode, TwinTable } from '@/api/types/lab';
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

/** What the copy of one chosen device will be. */
export function prospectWords(of: TwinForecast): string {
  const speaks = of.os ?? 'its language';
  switch (of.copy) {
    case 'working':
      return 'a working copy';
    case 'partly':
      return `a copy of what the simulator understands of ${speaks}, which is not all of it`;
    case 'empty':
      return `an empty device of that name: the simulator does not speak ${speaks}`;
    case 'unknown':
      return 'what its copy will be is not known yet: its type is not set';
    case 'nothing':
      return `no copy: ${of.reason ?? 'it cannot be read'}`;
  }
}

/** Whom the press signs in to. Said before it, for these are real devices. */
export function signInWords(chosen: readonly TwinForecast[]): string {
  const signsIn = chosen.filter((device) => device.signs_in).length;
  const known = chosen.filter((device) => !device.signs_in && device.copy !== 'nothing').length;
  if (signsIn === 0) {
    return known === 0 ? '' : 'This signs in to no real device: all of it was read and backed up before.';
  }
  const rest = known === 0 ? '' : ` ${known} more ${known === 1 ? 'was' : 'were'} read and backed up before.`;
  return `This signs in to ${plural(signsIn, 'real device')}, to read and back up what is not known yet.${rest}`;
}

/** Whether most of these copies are empty, which is no twin of any network. */
function mostly(empty: number, copies: number): boolean {
  return empty * 2 > copies;
}

/** What is said before a lab of mostly empty devices is built; '' for any other. */
export function emptyBefore(chosen: readonly TwinForecast[]): string {
  const copies = chosen.filter((device) => device.copy !== 'nothing');
  const empty = copies.filter((device) => device.copy === 'empty');
  if (!mostly(empty.length, copies.length)) return '';
  return `This will not be a twin of that network: ${empty.length} of ${plural(copies.length, 'copy', 'copies')} will have nothing of ${empty.length === 1 ? 'its' : 'their'} device’s configuration but the name.`;
}

/** The same, once it is built. */
export function emptyAfter(nodes: readonly Pick<TwinNode, 'accepted'>[]): string {
  const empty = nodes.filter((node) => node.accepted === 0).length;
  if (!mostly(empty, nodes.length)) return '';
  return `This is not a twin of that network: ${empty} of ${plural(nodes.length, 'copy', 'copies')} ${empty === 1 ? 'has' : 'have'} nothing of ${empty === 1 ? 'its' : 'their'} device’s configuration.`;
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
