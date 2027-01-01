/**
 * What came of reading the devices again, in words. No React in here.
 *
 * "Re-read the devices" used to work through what had been collected before
 * and report success, so nobody trusted a table on this screen again. What a
 * person wants to know afterwards is who answered. The devices that did not,
 * and those nobody asked because there is nothing to ask, are two lists with a
 * reason each: forty device types without a command must not hide the one
 * router that is down.
 */

import type { Reread, RereadOutcome } from '@/api/types/ipam';
import type { Job } from '@/api/types/core';
import type { StatusTone } from '@/design/tone';
import { formatCount, plural } from '@/lib/format';
import { formatRelative } from '@/lib/time';
import { A_LITTLE_AHEAD } from './useNowFor';

/**
 * What the devices said, once the job is over. A job that no device answered
 * may count as failed: which ones were silent, and why, is in its result all
 * the same.
 */
export function outcomeOf(job: Pick<Job, 'state' | 'result'> | undefined): Reread | null {
  if (job === undefined || job.state === 'running' || job.state === 'cancelled') return null;
  return (job.result ?? null) as Reread | null;
}

/** One device and why it is on a list. */
type Reasoned = Pick<RereadOutcome, 'device_id' | 'device' | 'reason'>;

/** Devices that share a reason. */
export interface ReasonGroup {
  reason: string;
  devices: { id: string; name: string }[];
}

export interface RereadSection {
  id: 'not_answered' | 'partly' | 'not_asked';
  title: string;
  groups: ReasonGroup[];
}

export interface RereadWords {
  tone: StatusTone;
  title: string;
  /** What the new tables changed. */
  changed: string;
  /** Only the sections that have somebody in them. */
  sections: RereadSection[];
}

/**
 * What a connection says of a device begins with its name, in one of two ways:
 * "core-1: timed out", "`core-1` has no credential". Here the name stands in
 * front already, and while it is in the reason, forty devices without a
 * credential are forty lines.
 */
function withoutName({ device, reason }: Reasoned): string {
  for (const named of [`${device}: `, `\`${device}\` `]) {
    if (reason.startsWith(named)) {
      return reason.slice(named.length).replace(/^has no /, 'no ');
    }
  }
  return reason;
}

export function groupByReason(rows: readonly Reasoned[]): ReasonGroup[] {
  const groups = new Map<string, ReasonGroup>();
  for (const row of rows) {
    const reason = withoutName(row);
    const device = { id: row.device_id, name: row.device };
    const group = groups.get(reason);
    if (group) group.devices.push(device);
    else groups.set(reason, { reason, devices: [device] });
  }
  return [...groups.values()];
}

function headline({ asked, answered }: Reread): string {
  if (asked === 1) return answered === 1 ? 'The device answered' : 'The device did not answer';
  if (answered === 0) return `None of the ${formatCount(asked)} devices answered`;
  if (answered === asked) return `All ${formatCount(asked)} devices answered`;
  return `${formatCount(answered)} of ${formatCount(asked)} devices answered`;
}

/** What is different now, or that nothing is. */
export function changedText({ asked, answered, sync }: Reread): string {
  if (answered === 0) return 'What is shown here is as old as it was before.';
  // Silence is not "nothing changed": of those the tables are the old ones.
  const others = answered < asked ? ' What the others had is as old as it was.' : '';
  const parts: string[] = [];
  if (sync.addresses_changed_hands > 0) {
    parts.push(
      `${plural(sync.addresses_changed_hands, 'address has', 'addresses have')} another holder`,
    );
  }
  if (sync.prefixes_added > 0) parts.push(`${plural(sync.prefixes_added, 'block')} discovered`);
  if (sync.addresses_withdrawn > 0) {
    parts.push(
      `${plural(sync.addresses_withdrawn, 'address is', 'addresses are')} no longer configured`,
    );
  }
  if (sync.addresses_aged_out > 0) {
    parts.push(`${plural(sync.addresses_aged_out, 'old sighting')} forgotten`);
  }
  const changed =
    parts.length > 0
      ? `${parts.join(', ')}.`
      : answered === 1
        ? 'Its tables are new, and changed nothing about who has which address.'
        : 'Their tables are new, and none of them changed who has which address.';
  return changed + others;
}

export function rereadWords(result: Reread): RereadWords {
  const sections: RereadSection[] = [
    {
      id: 'not_answered',
      // Not "did not answer": some could not even be asked, for want of a login.
      title: 'Could not be read',
      groups: groupByReason(result.not_answered),
    },
    {
      id: 'partly',
      title: 'Answered, with something missing',
      groups: groupByReason(result.partly),
    },
    { id: 'not_asked', title: 'Not asked', groups: groupByReason(result.not_asked) },
  ];
  return {
    tone: result.answered === 0 ? 'crit' : result.answered < result.asked ? 'warn' : 'ok',
    title: headline(result),
    changed: changedText(result),
    sections: sections.filter((section) => section.groups.length > 0),
  };
}

/** How old the tables on this screen are. */
export function tablesText(
  oldest: number | null,
  newest: number | null,
  now: number = Date.now(),
): string {
  if (newest === null) return 'No table has been read yet';
  // "Read in a year" is no age.
  const last =
    newest - now > A_LITTLE_AHEAD
      ? 'by a clock ahead of this one'
      : formatRelative(newest, now);
  const first = oldest === null ? last : formatRelative(oldest, now);
  return first === last ? `Tables read ${last}` : `Tables read ${last}, oldest ${first}`;
}
