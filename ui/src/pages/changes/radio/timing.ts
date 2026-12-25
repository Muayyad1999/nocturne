/**
 * How long a radio change may take, and when its plan stops counting.
 *
 * Every figure is the plan's own. Nothing here counts down: the time left on
 * an armed revert is read from the device, never taken from a stopwatch, so a
 * browser has no business showing one.
 */

import { plural } from '@/lib/format';
import { formatDateTime } from '@/lib/time';
import { channelText, inSeconds, startPeer, type RadioFacts } from './words';

export interface KeyFigure {
  id: 'follow' | 'outage' | 'guard' | 'return';
  label: string;
  seconds: number;
  /** What it rests on, or what it is counted from. */
  note: string;
}

/** The figures a person approves by, for the top of the plan. */
export function keyFigures(facts: RadioFacts): KeyFigure[] {
  const { step, device, peer, plan } = facts;
  if (!plan || facts.nothing) return [];
  const guard = plan.guard ?? undefined;
  const figures: KeyFigure[] = [];
  if (step === 'retune') {
    figures.push({
      id: 'follow',
      label: 'Follow deadline',
      seconds: plan.follow_deadline_s,
      note: plan.follow_set_by || (plan.measured ? 'measured on this link' : 'estimated'),
    });
  }
  const down = step === 'retune' || step === 'survey' || plan.link_effect !== 'none';
  if (down && step !== 'guard_remove' && plan.outage_worst_s > 0) {
    figures.push({
      id: 'outage',
      label: 'Worst-case outage',
      seconds: plan.outage_worst_s,
      note:
        step === 'retune'
          ? `to ${plan.to ? channelText(plan.to) : 'the new channel'}, not confirmed, and back${
              plan.from ? ` to ${channelText(plan.from)}` : ''
            }`
          : step === 'survey'
            ? `until ${peer.name} is registered again`
            : 'if the radio restarts and does not come straight back',
    });
  }
  if (guard) {
    figures.push({
      id: 'guard',
      label: step === 'drill' ? 'The revert runs after' : 'Dead-man runs after',
      seconds: guard.delay_s,
      note: step === 'drill' ? 'from the moment it is armed' : `on ${device}, unless it is removed first`,
    });
  }
  if (step === 'survey' && plan.return_deadline_s > 0) {
    figures.push({
      id: 'return',
      label: 'Wait for the link',
      seconds: plan.return_deadline_s,
      note: 'after the survey, before it counts as not back',
    });
  }
  return figures;
}

export interface Moment {
  id: string;
  /** Seconds after the frequency, or the list, is set. */
  at_s: number;
  title: string;
  detail?: string;
}

export interface Timing {
  /** What the seconds are counted from. */
  from: string;
  moments: Moment[];
}

/**
 * The deadlines of a change that takes a link away and has to bring it back,
 * in the order they fall. The other kinds have no more than their key figures.
 */
export function timingOf(facts: RadioFacts): Timing | undefined {
  const { step, device, peer, plan } = facts;
  if (!plan || facts.nothing || (step !== 'retune' && step !== 'prepare')) return undefined;
  const guard = plan.guard ?? undefined;
  if (step === 'prepare' && !guard) return undefined;
  const to = plan.to ? channelText(plan.to) : 'the new channel';
  const from = plan.from ? channelText(plan.from) : 'the old channel';
  const moments: Moment[] = [];

  if (step === 'retune') {
    moments.push(
      {
        id: 'set',
        at_s: 0,
        title: `${to} is set`,
        detail: plan.home ? 'If the link was still up, it is down from here on.' : 'The link is down from here on.',
      },
      {
        id: 'follow',
        at_s: plan.follow_deadline_s,
        title: `${startPeer(peer)} is registered on ${to}, or ${from} is set again`,
        detail: `The follow deadline: ${plan.follow_set_by || (plan.measured ? 'measured on this link' : 'estimated')}.`,
      },
    );
    if (peer.read) {
      moments.push({
        id: 'management',
        at_s: plan.follow_deadline_s + plan.management_return_s,
        title: `${peer.name} answers Nocturne, or ${from} is set again`,
        detail: `Up to ${inSeconds(plan.management_return_s)} after it registered: routing and bridging need their own time.`,
      });
    }
    if (guard) {
      moments.push({
        id: 'guard',
        at_s: guard.delay_s,
        title: `The dead-man sets ${from}, unless it was removed`,
        detail: `Counted by ${device} itself, from the moment it was armed.`,
      });
    }
    // A link that was down when a move home was sent is not waited for on the
    // way back: the master is left where it was found, and that is the end.
    moments.push({
      id: 'worst',
      at_s: plan.outage_worst_s,
      title: plan.home
        ? `The link is back on ${from}, or Nocturne says that it did not come back`
        : 'The link is home again, or Nocturne says that it did not come back',
      detail: `The worst case: ${peer.name} has up to ${inSeconds(plan.return_deadline_s)} to find its way back to ${from}.${
        plan.home ? ` If the link was down before, ${device} is left on ${from} and nothing more is waited for.` : ''
      }`,
    });
  } else {
    moments.push(
      { id: 'set', at_s: 0, title: 'The new list is set', detail: 'The session may be lost from here on.' },
      {
        id: 'follow',
        at_s: plan.follow_deadline_s + plan.management_return_s,
        title: `${device} answers with the list as planned, or the old list is put back`,
      },
    );
    if (guard) {
      moments.push({
        id: 'guard',
        at_s: guard.delay_s,
        title: 'The dead-man puts the old list back, unless it was removed',
        detail: `Counted by ${device} itself, from the moment it was armed.`,
      });
    }
    if (plan.outage_worst_s > 0) {
      moments.push({
        id: 'worst',
        at_s: plan.outage_worst_s,
        title: 'The worst case',
        detail: `By then ${device} has found ${peer.name} again with its old list. If it does not answer within ${inSeconds(plan.management_return_s)} more, the change fails and says what may still be armed there.`,
      });
    }
  }
  moments.sort((a, b) => a.at_s - b.at_s);
  return {
    from: step === 'retune' ? 'Counted from the moment the frequency is set.' : 'Counted from the moment the list is set.',
    moments,
  };
}

// ------------------------------------------------------------------ the lapse

export interface Lapse {
  at: number;
  hours: number;
  /** By this computer's clock. The engine judges by its own, so this only warns. */
  lapsed: boolean;
}

/**
 * When a planned radio change can no longer be approved or applied
 * (`changes.radio.plan_valid_h`). Nothing while that setting is not known:
 * the engine then says it when it is asked, and this screen does not guess.
 */
export function lapseOf(
  plannedAt: number,
  validHours: number | null | undefined,
  now: number,
): Lapse | undefined {
  if (validHours == null || validHours <= 0) return undefined;
  const at = plannedAt + validHours * 3_600_000;
  return { at, hours: validHours, lapsed: now >= at };
}

/** For whoever approves now what somebody applies later, and for whoever comes too late. */
export function lapseSentence({ at, hours, lapsed }: Lapse): string {
  return lapsed
    ? `By this computer’s clock the plan lapsed at ${formatDateTime(at)}, and Nocturne refuses a lapsed plan.`
    : `The plan lapses at ${formatDateTime(at)}, ${plural(hours, 'hour')} after it was worked out.`;
}
