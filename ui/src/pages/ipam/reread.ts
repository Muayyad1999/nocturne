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
import type { StatusTone } from '@/design/tone';
import { formatCount, plural } from '@/lib/format';
import { formatRelative } from '@/lib/time';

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

export function groupByReason(rows: readonly Reasoned[]): ReasonGroup[] {
  const groups = new Map<string, ReasonGroup>();
  for (const row of rows) {
    const device = { id: row.device_id, name: row.device };
    const group = groups.get(row.reason);
    if (group) group.devices.push(device);
    else groups.set(row.reason, { reason: row.reason, devices: [device] });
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
export function changedText({ answered, sync }: Reread): string {
  if (answered === 0) return 'What is shown here is as old as it was before.';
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
  return parts.length === 0
    ? 'Every table is new, and none of them changed who has which address.'
    : `${parts.join(', ')}.`;
}

export function rereadWords(result: Reread): RereadWords {
  const sections: RereadSection[] = [
    {
      id: 'not_answered',
      title: 'Did not answer',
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
  const last = formatRelative(newest, now);
  const first = oldest === null ? last : formatRelative(oldest, now);
  return first === last ? `Tables read ${last}` : `Tables read ${last}, the oldest ${first}`;
}
