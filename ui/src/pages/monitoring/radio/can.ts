/**
 * What a person can ask of a link, and why not.
 *
 * Every button of a link's page creates a change and opens it in Changes,
 * where the planner reads the radios and refuses what must not be done. The
 * reasons here are the ones the page can already see
 * (`docs/dev/spec-radio.md`, "Control", "Surveys", `plan.rs`): they save a
 * person a plan that would come back refused. They decide nothing. What the
 * page cannot see it leaves to the planner, and a missing fact is never
 * turned into a refusal here.
 */

import type { EndStatus, LedgerGuard, LinkDetail, Proof } from '@/api/types/radio';
import { channelOf, plainMac, REACH_LABEL, sameChannel, sentence } from './words';

/** 0 is the master, 1 the slave: their places in `ends` and `reach`. */
export type Side = 0 | 1;

/** What the ends are called on this page. */
export type Names = readonly [master: string, slave: string];

function endOf(detail: LinkDetail, side: Side): EndStatus {
  return detail.ends[side];
}

/** One change of a link at a time: the devices are held while it runs. */
function whileApplying({ link }: LinkDetail): string | null {
  return link.state === 'executing'
    ? 'A change of this link is being applied. Ask again when it has ended.'
    : null;
}

/** Why Nocturne cannot write to an end at all. */
function notWritable(detail: LinkDetail, side: Side, names: Names): string | null {
  switch (endOf(detail, side).end.manageable) {
    case 'yes':
      return null;
    case 'read_only':
      return `${names[side]} is read only: Nocturne cannot send it anything.`;
    case 'unreachable':
      return `${names[side]} does not answer.`;
    case 'not_in_inventory':
      return `${names[side]} is not in the inventory.`;
  }
}

/** The way to an end, as the middle of a sentence: "is reached through its own link". */
function wayTo(detail: LinkDetail, side: Side): string {
  const { reach, via } = detail.reach[side];
  if (reach === 'unknown') return 'is reached in a way that is not known';
  const label = REACH_LABEL[reach];
  return `is ${label.charAt(0).toLowerCase()}${label.slice(1)}${reach === 'behind_link' && via ? ` (${via})` : ''}`;
}

/** Why this end cannot be surveyed, in sentences, or `null` when it can be asked for. */
export function whyNoSurvey(detail: LinkDetail, side: Side, names: Names): string | null {
  const blocked = notWritable(detail, side, names) ?? whileApplying(detail);
  if (blocked) return blocked;

  const way = detail.reach[side];
  if (way.reach !== 'direct') {
    return way.reach === 'unknown'
      ? `How ${names[side]} is reached is not known, and only an end reached directly is surveyed.`
      : `${names[side]} ${wayTo(detail, side)}. A survey takes the link down, and if that radio did not return, nothing could bring it back: this is a blind end.`;
  }

  const status = endOf(detail, side);
  if (side === 0) {
    if (way.last_test && !way.last_test.passed) {
      return `The latest channel change of ${names[0]} did not pass its reach test${
        way.last_test.seen ? `: ${sentence(way.last_test.seen)}` : '.'
      } It is not surveyed until a move passes that test.`;
    }
    // Only for the channel it is on now: an evaluation made before a move
    // speaks of the channel the link has left.
    const scored = detail.evaluation?.ok ? detail.evaluation.current : undefined;
    if (scored && scored.radar !== 'not_radar' && sameChannel(scored.channel, channelOf(status.radio))) {
      return scored.radar === 'radar'
        ? `${names[0]} is on a radar channel. After a survey it would have to listen for radar before it transmits again, for a time nobody has measured.`
        : `Whether the channel ${names[0]} is on is a radar channel is not known, and a master is surveyed only where it is known not to be.`;
    }
    if (status.radio?.peers === 0) {
      return `No peer is registered on ${names[0]} now, and a survey is planned only while the link is up.`;
    }
  }
  return null;
}

/** Whether the engine holds a proof, still good, that this end's revert works. */
function revertTested(detail: LinkDetail, side: Side): boolean {
  const { device_id, interface: radio } = endOf(detail, side).end;
  return detail.proofs.some(
    (proof) =>
      proof.kind === 'guard' &&
      proof.valid &&
      proof.device_id === device_id &&
      (!radio || proof.interface === radio) &&
      isComplete(proof),
  );
}

/** Both stages passed here, or the second was taken from another radio's test. */
export function isComplete({ stages, real_line_from }: Proof): boolean {
  return stages.frame && (stages.real_line || Boolean(real_line_from));
}

export function whyNoDrill(detail: LinkDetail, side: Side, names: Names): string | null {
  const blocked = notWritable(detail, side, names) ?? whileApplying(detail);
  if (blocked) return blocked;
  // A proof only counts for the way the device was reached when it was made,
  // and Nocturne moves no master but one reached directly: testing this one
  // would risk the link and prove nothing it could use.
  if (side === 0 && detail.reach[0].reach !== 'direct') {
    return `${names[0]} ${wayTo(detail, 0)}, and Nocturne moves only a master that is reached directly: there is no move this test would be for.`;
  }
  return null;
}

/** Why nothing can be added to the slave's list. */
export function whyNoPrepare(detail: LinkDetail, names: Names): string | null {
  const blocked = notWritable(detail, 1, names) ?? whileApplying(detail);
  if (blocked) return blocked;
  if (!revertTested(detail, 1)) {
    return `The revert has not been shown to work on ${names[1]}. Test it first: nothing is changed on a radio whose way back is unproven.`;
  }
  return null;
}

/** Why the master cannot be moved. */
export function whyNoMove(detail: LinkDetail, names: Names): string | null {
  const { control } = detail.link;
  if (control === 'none') return 'Nocturne can write neither end of this link.';
  if (control === 'slave_only') {
    return `Nocturne cannot write ${names[0]}, and a slave pointed where its master is not is an outage. Whoever runs ${names[0]} can move it.`;
  }
  const blocked = notWritable(detail, 0, names) ?? whileApplying(detail);
  if (blocked) return blocked;
  if (detail.reach[0].reach !== 'direct') {
    return `${names[0]} ${wayTo(detail, 0)}, and Nocturne moves only a master that is reached directly: if the new channel turned bad, nothing would bring that one home.`;
  }

  const { radio } = detail.ends[0];
  if (radio?.auto_channel) return `${names[0]} chooses its own channel, so Nocturne watches this link and does not move it.`;
  if (radio?.managed_by && radio.managed_by !== 'none') {
    return `${radio.managed_by} owns the settings of this radio on ${names[0]}, so Nocturne does not move it.`;
  }

  const rung = detail.ladder.find((entry) => entry.rung === 2);
  if (!rung?.done && !revertTested(detail, 0)) {
    return `First test the revert. ${
      rung?.missing ? sentence(rung.missing) : `It has not been shown to work on ${names[0]}, and nothing is moved without it.`
    }`;
  }
  return null;
}

/** Why a channel of a person's own choosing cannot be asked for, beside {@link whyNoMove}. */
export function whyNoOtherChannel(detail: LinkDetail, names: Names): string | null {
  return (
    whyNoMove(detail, names) ??
    (channelOf(detail.ends[0].radio)
      ? null
      : `The present channel of ${names[0]} was not read in full, and a move keeps its width.`)
  );
}

/**
 * Reverts of Nocturne's that were left armed on an end: by its id, or by its
 * radio's MAC, because a device that was deleted and added again is still the
 * radio the entry names. None while a change of the link runs: the one it
 * armed is doing its work.
 */
export function leftovers(ledger: readonly LedgerGuard[] | undefined, detail: LinkDetail, side: Side): LedgerGuard[] {
  if (!ledger || detail.link.state === 'executing') return [];
  const { end, radio } = endOf(detail, side);
  const macs = new Set([end.mac, radio?.mac].map(plainMac).filter(Boolean));
  return ledger.filter(
    (entry) => entry.open && (entry.device_id === end.device_id || macs.has(plainMac(entry.mac))),
  );
}
