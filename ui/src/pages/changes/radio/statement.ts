/**
 * What approving and applying a radio change stand for, and what typing the
 * device's name confirms.
 *
 * A move home is sent into a link nobody can test, and may go ahead of a
 * revert still armed at the far end, so the person has to be told exactly
 * what the typed name stands for ("The order, exactly", a move home). For
 * every other radio change the name stands for the hits found in its plan.
 */

import type { Channel, Plan, RiskLevel } from '@/api/types/changes';
import { hitKindLabel } from '../change';
import { ledgerTime, wouldDo, type Ledger } from './ledger';
import { lapseSentence, type Lapse } from './timing';
import { applySentence, approveSentence, channelText, HELD_BACK, type RadioFacts } from './words';

/** A lapsed plan can still be signed on this page: the clock that judges it is the engine's, not this one. */
const lapsedLead = (lapse: Lapse) => `${lapseSentence(lapse)} Plan it again, and approve the new plan.`;

/** Above the approval of a planned radio change. */
export function approveLead(facts: RadioFacts, risk: RiskLevel | undefined, lapse: Lapse | undefined): string {
  if (lapse?.lapsed) return lapsedLead(lapse);
  return [
    ...(facts.heldBack ? [HELD_BACK] : []),
    approveSentence(facts, risk),
    'The approval is bound to the plan above: if it is worked out again, it stops being valid.',
    ...(lapse ? [lapseSentence(lapse)] : []),
  ].join(' ');
}

/** Beside the button that applies an approved one. */
export function applyLead(facts: RadioFacts, lapse: Lapse | undefined): string {
  if (lapse?.lapsed) return lapsedLead(lapse);
  return [
    'Bound to this plan.',
    facts.heldBack ? HELD_BACK : applySentence(facts),
    ...(lapse ? [lapseSentence(lapse)] : []),
  ].join(' ');
}

/** What is known of the reverts still armed at the far end. */
export type ArmedThere =
  | { status: 'loading' }
  /** Not readable, or this engine keeps no list. */
  | { status: 'not known' }
  | { status: 'read'; ledger: Ledger };

export interface Statement {
  lead: string;
  points: string[];
}

/** For a radio plan with protected hits; nothing otherwise, because no name is asked for. */
export function statementOf(facts: RadioFacts, plan: Plan, armed: ArmedThere): Statement | undefined {
  if (plan.protected_hits.length === 0) return undefined;
  const home = Boolean(facts.plan?.home || facts.plan?.link_down);
  // A move home's own hit is what its points say at length.
  const hits = plan.protected_hits.filter((hit) => !home || hit.kind !== 'radio_link_down_return');
  const found = [...new Set(hits.map((hit) => hitKindLabel(hit.kind)))];
  return home
    ? moveHome(facts, armed, found)
    : {
        lead: `Typing the name of ${facts.device} confirms that you have read what was found, and accept it:`,
        points: found,
      };
}

function moveHome(facts: RadioFacts, armed: ArmedThere, found: readonly string[]): Statement {
  const { device, peer, plan, lab } = facts;
  const to = plan?.to ? channelText(plan.to) : 'the home channel';
  return {
    lead: `Typing the name of ${device} confirms that you accept all of this:`,
    points: [
      'The link is down now, or may be by the time this is sent.',
      `Nocturne could not test the path, the signal or the list of ${peer.name} before sending. The list the plan shows is the one last read, with its date.`,
      ...revertsAhead(peer.name, plan?.to, armed, lab),
      `If ${peer.name} does not register on ${to}, ${device} is left exactly as it was found.`,
      ...(found.length > 0
        ? [`What else was found in this plan: ${found.map((label) => `“${label}”`).join(', ')}.`]
        : []),
    ],
  };
}

/** Whether a list of places to look holds a frequency as a plain number, `default,5745` for one. */
function looksOn(value: string, mhz: number): boolean {
  return value.split(/[^0-9]+/).includes(String(mhz));
}

function revertsAhead(peer: string, to: Channel | undefined, armed: ArmedThere, lab: boolean): string[] {
  switch (armed.status) {
    case 'loading':
      return [`Whether a revert is still armed on ${peer} is being read.`];
    case 'not known':
      return [
        `Whether a revert is still armed on ${peer} could not be read here. If the plan goes ahead of one, its notes say which, and it may still run.`,
      ];
    case 'read':
      return armed.ledger.open
        .filter((row) => row.end === 'peer')
        .map(({ entry }) => {
          const which = `The revert on ${peer}, armed at ${ledgerTime(entry.armed_at, lab)} and due at ${ledgerTime(entry.due_at, lab)}, may still run`;
          if (entry.restores.length === 0) return `${which}. It changes nothing on the radio.`;
          const looks = to && entry.restores.some(({ value }) => looksOn(value, to.control_mhz));
          return `${which} and ${wouldDo(entry)}, ${looks ? 'which looks on' : 'which does not look on'} ${to ? channelText(to) : 'the home channel'}.`;
        });
  }
}

