/**
 * What a person can ask of a link, and why not.
 *
 * Every button of a link's page creates a change and opens it in Changes,
 * where the planner reads the radios and refuses what must not be done. The
 * reasons here are the ones the page can already see
 * (`docs/dev/spec-radio.md`, "Control", "Surveys", `plan.rs`): they save a
 * person a plan that would come back refused. They decide nothing. What the
 * page cannot see it leaves to the planner, and a missing fact is never
 * turned into a refusal here: a caution goes into the dialog instead.
 */

import type { Radio } from '@/api/types/core';
import type { Channel, EndStatus, LedgerGuard, LinkDetail, Move, Proof } from '@/api/types/radio';
import { airText, channelOf, channelText, ended, megahertz, plainMac, REACH_LABEL, sameChannel } from './words';

/** 0 is the master, 1 the slave: their places in `ends` and `reach`. */
export type Side = 0 | 1;

/** The reverts Nocturne armed, as far as they could be read. */
type Ledger = readonly LedgerGuard[] | undefined;

/** What the ends are called on this page. */
export type Names = readonly [master: string, slave: string];

/** One change of a link at a time: the devices are held while it runs. */
function whileApplying({ link }: LinkDetail): string | null {
  return link.state === 'executing'
    ? 'A change of this link is being applied. Ask again when it has ended.'
    : null;
}

/** Which ends still have a revert of Nocturne's that nobody has seen gone. */
function armedOn(detail: LinkDetail, ledger: Ledger): Side[] {
  return ([0, 1] as const).filter((side) => leftovers(ledger, detail, side).length > 0);
}

/**
 * A revert that may still be armed on either radio stops every plan of the
 * link: each names the one radio as what it changes and the other as what it
 * watches. Only the removal of that revert goes ahead, and a move home
 * ({@link goesAheadHome}).
 */
function whileArmed(detail: LinkDetail, names: Names, ledger: Ledger): string | null {
  const sides = armedOn(detail, ledger);
  return sides.length === 0
    ? null
    : `A revert that was left armed on ${sides.map((side) => names[side]).join(' and ')} may still run. Nothing else is planned for this link until it is gone.`;
}

/**
 * Whether the link can go back to the channel it left last although a revert
 * may still be armed: on the slave alone, where it can only put back a list
 * that looks on that channel, or nothing at all.
 */
function goesAheadHome(detail: LinkDetail, ledger: Ledger, home: Channel | null): boolean {
  return (
    home !== null &&
    leftovers(ledger, detail, 0).length === 0 &&
    leftovers(ledger, detail, 1).every(({ restores }) =>
      restores.every(({ value }) => value.split(',').some((entry) => entry.trim() === String(home.control_mhz))),
    )
  );
}

/** Why Nocturne cannot write to an end at all. */
function notWritable(detail: LinkDetail, side: Side, names: Names): string | null {
  switch (detail.ends[side].end.manageable) {
    case 'yes':
      return null;
    case 'read_only':
      return `${names[side]} is read only: Nocturne cannot send it anything.`;
    case 'unreachable':
      return `${names[side]} does not answer.`;
    case 'not_in_inventory':
      return `${names[side]} was not found in the inventory.`;
  }
}

/** The way to an end, as the middle of a sentence: "is reached through its own link". */
function wayTo(detail: LinkDetail, side: Side): string {
  const { reach, via } = detail.reach[side];
  if (reach === 'unknown') return 'is reached in a way that is not known';
  const label = REACH_LABEL[reach];
  return `is ${label.charAt(0).toLowerCase()}${label.slice(1)}${reach === 'behind_link' && via ? ` (${airText(via)})` : ''}`;
}

// ------------------------------------------------------------ the slave's list

/** The plain frequencies in a list a device printed; `null` when something in it is not one. */
function plainFrequencies(list: string): number[] | null {
  const entries = list.split(',').map((entry) => entry.trim()).filter(Boolean);
  return entries.every((entry) => /^\d+$/.test(entry)) ? entries.map(Number) : null;
}

/**
 * Whether a slave looks for its master on a control frequency, as the planner
 * tells it: the list the device says it walks decides where it prints one
 * that can be read, else only a plain number in the configured list counts.
 * `null`: not known here.
 */
export function looksOn({ radio, unverified }: EndStatus, frequency: number): boolean | null {
  if (!radio) return null;
  const walked = radio.scan_effective && !unverified ? plainFrequencies(radio.scan_effective) : null;
  if (walked) return walked.includes(frequency);
  if (radio.scan_numbers == null) return null;
  return (plainFrequencies(radio.scan_numbers) ?? []).includes(frequency);
}

/**
 * The channels that only the slave's list keeps from being offered, best
 * first: one it does not look on is no possible target, however good it is,
 * so it never comes as the recommendation. Refused for another reason as
 * well, preparing the slave for it would cure nothing.
 */
export function waitForTheSlave({ evaluation, ends: [, slave] }: LinkDetail): Channel[] {
  if (!evaluation?.ok) return [];
  const named = evaluation.findings.filter((finding) => finding.kind === 'slave_cannot_follow');
  const isNamed = (channel: Channel) => named.some((finding) => finding.text.includes(channelText(channel)));
  return evaluation.candidates
    .filter(({ channel, not_a_target: reasons }) => looksOn(slave, channel.control_mhz) === false && (reasons.length <= 1 || isNamed(channel)))
    .map((entry) => entry.channel)
    .sort((a, b) => Number(isNamed(b)) - Number(isNamed(a)));
}

/**
 * The channel whose frequency has to go on the slave's list before the latest
 * evaluation leads anywhere: the one it found held up by that list alone, or
 * the recommended one where somebody took it off the list since.
 */
export function toPrepare(detail: LinkDetail): Channel | null {
  const { evaluation, ends } = detail;
  if (!evaluation?.ok) return null;
  const { best, decision, findings } = evaluation;
  if (decision === 'proposal' && best && looksOn(ends[1], best.control_mhz) === false) return best;
  return findings.some((finding) => finding.kind === 'slave_cannot_follow') ? (waitForTheSlave(detail)[0] ?? null) : null;
}

/** The frequencies a slave is known to look on, and the entries that name none. */
export function listOf(radio: Radio | null | undefined): { numbers: number[]; opaque: string[] } | null {
  if (!radio || (radio.scan_numbers == null && radio.scan_opaque == null && radio.scan_list == null)) return null;
  const words = (text: string | null | undefined) =>
    (text ?? '').split(',').map((entry) => entry.trim()).filter(Boolean);
  if (radio.scan_numbers == null && radio.scan_opaque == null) {
    const written = words(radio.scan_list);
    return {
      numbers: written.filter((entry) => /^\d+$/.test(entry)).map(Number),
      opaque: written.filter((entry) => !/^\d+$/.test(entry)),
    };
  }
  return { numbers: words(radio.scan_numbers).map(Number).filter(Number.isFinite), opaque: words(radio.scan_opaque) };
}

// ------------------------------------------------------------------- surveys

/** Why this end cannot be surveyed, in sentences, or `null` when it can be asked for. */
export function whyNoSurvey(detail: LinkDetail, side: Side, names: Names, ledger?: Ledger): string | null {
  const blocked = notWritable(detail, side, names) ?? whileApplying(detail) ?? whileArmed(detail, names, ledger);
  if (blocked) return blocked;

  const way = detail.reach[side];
  if (way.reach !== 'direct') {
    return way.reach === 'unknown'
      ? `How ${names[side]} is reached is not known, and only an end reached directly is surveyed.`
      : `${names[side]} ${wayTo(detail, side)}. A survey takes the link down, and if that radio did not return, nothing could bring it back: this is a blind end.`;
  }

  const { radio } = detail.ends[side];
  if (radio?.peers === 0) {
    return `No peer is registered on ${names[side]} now, and a survey is planned only while the link is up.`;
  }

  if (side === 0) {
    if (way.last_test && !way.last_test.passed) {
      return `The latest channel change of ${names[0]} did not pass its reach test${
        way.last_test.seen ? `: ${ended(way.last_test.seen)}` : '.'
      } It is not surveyed until a move passes that test.`;
    }
    // Only for the channel it is on now: an evaluation made before a move
    // speaks of the channel the link has left.
    const scored = detail.evaluation?.ok ? detail.evaluation.current : undefined;
    if (scored && scored.radar !== 'not_radar' && sameChannel(scored.channel, channelOf(radio))) {
      return scored.radar === 'radar'
        ? `${names[0]} is on a radar channel. After a survey it would have to listen for radar before it transmits again, for a time nobody has measured.`
        : `Whether the channel ${names[0]} is on is a radar channel is not known, and a master is surveyed only where it is known not to be.`;
    }
    return null;
  }

  // A scan walks the list and nothing else.
  const list = listOf(radio);
  if (list && list.opaque.length === 0 && !radio?.scan_effective && list.numbers.every((mhz) => mhz === radio?.frequency_mhz)) {
    return `${names[1]} looks only on the channel in use, so a survey would show no other. Add frequencies to its list first.`;
  }
  return null;
}

// ------------------------------------------------------------ the revert test

/** Both stages passed here, or the second was taken from another radio's test. */
export function isComplete({ stages, real_line_from }: Proof): boolean {
  return stages.frame && (stages.real_line || Boolean(real_line_from));
}

/** The passed tests of an end's revert, however it was reached when they were made. */
function passedTests(detail: LinkDetail, side: Side): Proof[] {
  const { device_id, interface: radio } = detail.ends[side].end;
  return detail.proofs.filter(
    (proof) =>
      proof.kind === 'guard' &&
      proof.valid &&
      isComplete(proof) &&
      proof.device_id === device_id &&
      (!radio || proof.interface === radio),
  );
}

/** Why an end's revert does not count as tested, or `null` when it does. */
function revertUntested(detail: LinkDetail, side: Side, names: Names): string | null {
  const now = detail.reach[side].reach;
  const good = passedTests(detail, side);
  if (good.length === 0) {
    return `The revert has not been shown to work on ${names[side]}. Test it first: nothing is changed on a radio whose way back is unproven.`;
  }
  // A test made over one path says nothing about another.
  if (now !== 'unknown' && !good.some((proof) => proof.reach === now)) {
    return `The revert was tested on ${names[side]} while it was reached another way, and that does not count now that it ${wayTo(detail, side)}. Test it again.`;
  }
  return null;
}

export function whyNoDrill(detail: LinkDetail, side: Side, names: Names, ledger?: Ledger): string | null {
  return notWritable(detail, side, names) ?? whileApplying(detail) ?? whileArmed(detail, names, ledger);
}

/** What a person should know before they test a revert, a sentence each. */
export function drillCautions(detail: LinkDetail, side: Side, names: Names): string[] {
  const cautions: string[] = [];
  if (detail.reach[side].reach === 'through_link') {
    cautions.push(
      `${names[side]} is reached through its own link: while the link is down, Nocturne cannot see it, and only the revert can bring it back.`,
    );
  }
  if (side === 0 && detail.reach[0].reach !== 'direct') {
    cautions.push(
      `Nocturne moves only a master that is reached directly, and ${names[0]} ${wayTo(detail, 0)}: no move could use this test today.`,
    );
  }
  return cautions;
}

// ------------------------------------------------------------ the two changes

/** Why nothing can be added to the slave's list. */
export function whyNoPrepare(detail: LinkDetail, names: Names, ledger?: Ledger): string | null {
  return (
    notWritable(detail, 1, names) ??
    whileApplying(detail) ??
    whileArmed(detail, names, ledger) ??
    revertUntested(detail, 1, names)
  );
}

/** Why the master cannot be moved, wherever to. `home`: {@link homeOf}, the one channel that can be left open. */
export function whyNoMove(detail: LinkDetail, names: Names, ledger?: Ledger, home: Channel | null = null): string | null {
  const { control } = detail.link;
  if (control === 'none') return 'Nocturne can write neither end of this link.';
  const blocked =
    notWritable(detail, 0, names) ??
    whileApplying(detail) ??
    (goesAheadHome(detail, ledger, home) ? null : whileArmed(detail, names, ledger));
  if (blocked) return blocked;
  if (detail.reach[0].reach !== 'direct') {
    return `${names[0]} ${wayTo(detail, 0)}, and Nocturne moves only a master that is reached directly: if the new channel turned bad, nothing would bring that one home.`;
  }

  const { radio } = detail.ends[0];
  if (radio?.auto_channel) return `${names[0]} chooses its own channel, so Nocturne watches this link and does not move it.`;
  if (radio?.managed_by && radio.managed_by !== 'none') {
    return `${airText(radio.managed_by)} owns the settings of this radio on ${names[0]}, so Nocturne does not move it.`;
  }
  const configured = Number(radio?.configured_frequency ?? Number.NaN);
  if (radio?.frequency_mhz != null && Number.isFinite(configured) && configured !== radio.frequency_mhz) {
    return `${names[0]} is on ${megahertz(radio.frequency_mhz)} and its configuration says ${configured}: the radio moved by itself, and Nocturne does not push it back.`;
  }
  if (radio && !channelOf(radio)) {
    return `The present channel of ${names[0]} was not read in full, and a move keeps its width.`;
  }

  const rung = detail.ladder.find((entry) => entry.rung === 2);
  // The rung says that a test passed, and not how the radio was reached then.
  if (rung?.done) return passedTests(detail, 0).length > 0 ? revertUntested(detail, 0, names) : null;
  if (rung?.missing) return `A move waits for a passed test of the revert: ${ended(rung.missing)}`;
  return revertUntested(detail, 0, names);
}

/** Why no channel can be named by hand: only its frequency is typed, and the rest is the present channel's. */
export function whyNoChoice(detail: LinkDetail, names: Names): string | null {
  return channelOf(detail.ends[0].radio)
    ? null
    : `The present channel of ${names[0]} was not read, and a move keeps its width. Read the radios again first.`;
}

/**
 * The channel a move back would return to: the one the latest move forward
 * that was approved here left. Such a move asks nothing of the slave, whose
 * list was made ready before the link left that channel. A link that went
 * home is on that channel and has none to go back to, and neither has one
 * that anybody else moved since.
 */
export function homeOf(moves: readonly Move[] | undefined): Channel | null {
  const all = moves ?? [];
  const others = all.findIndex(({ by }) => by !== 'person');
  return all
    .slice(0, others === -1 ? undefined : others)
    .reduceRight<Channel | null>((home, { from, to }) => (sameChannel(to, home) ? null : (from ?? null)), null);
}

/** Why the link cannot be moved to this channel, beside what {@link whyNoMove} says of any. */
export function whyNotThere(
  detail: LinkDetail,
  names: Names,
  to: Channel,
  home: Channel | null,
  ledger?: Ledger,
): string | null {
  if (sameChannel(to, channelOf(detail.ends[0].radio))) return `The link is on ${channelText(to)} already.`;
  if (sameChannel(to, home)) return null;
  const armed = whileArmed(detail, names, ledger);
  if (armed) return `${armed} Only a move back to ${home ? channelText(home) : 'the channel it left last'} can go ahead of it.`;
  if (detail.link.control !== 'both') return null;
  return looksOn(detail.ends[1], to.control_mhz) === false
    ? `${names[1]} does not look on ${megahertz(to.control_mhz)}. Add it to its list first: moved now, the link would stay down until the revert brings it back.`
    : null;
}

/** What a person states, or should know, before they ask for a move. */
export function moveCautions(
  detail: LinkDetail,
  names: Names,
  to: Channel | null,
  home: Channel | null,
  ledger?: Ledger,
): string[] {
  const cautions: string[] = [];
  const back = to !== null && sameChannel(to, home);
  if (back && armedOn(detail, ledger).length > 0) {
    cautions.push(
      `A revert that was left armed on ${names[1]} may still run. This move goes ahead of it, and the plan says what it would put back and when.`,
    );
  }
  if (detail.link.control === 'master_only') {
    cautions.push(
      `Nocturne cannot read the list of ${names[1]}, nor its country or power. By approving the plan you state that it will find the new channel. If it does not, the link is down until the revert brings it back.`,
    );
  }
  if (detail.ends[0].radio?.peers === 0 && !back) {
    cautions.push(
      'No peer is registered on the master now. A move to a new channel is planned only while the link is up; a move back to the channel it left last can be planned either way.',
    );
  }
  const test = detail.reach[0].last_test;
  if (test && !test.passed) {
    cautions.push(
      `The latest channel change did not show ${names[0]} answering while its link was down${test.seen ? `: ${ended(test.seen)}` : '.'} If it is reached through this link after all, this move will be put back the same way.`,
    );
  }
  return cautions;
}

// ------------------------------------------------------------------ the ledger

/**
 * Reverts of Nocturne's that were left armed on an end: by its id, or by its
 * radio's MAC, because a device that was deleted and added again is still the
 * radio the entry names. None while a change of the link runs: the one it
 * armed is doing its work.
 */
export function leftovers(ledger: Ledger, detail: LinkDetail, side: Side): LedgerGuard[] {
  if (!ledger || detail.link.state === 'executing') return [];
  const { end, radio } = detail.ends[side];
  const macs = new Set([end.mac, radio?.mac].map(plainMac).filter(Boolean));
  return ledger.filter(
    (entry) => entry.open && ((entry.device_id === end.device_id && Boolean(end.device_id)) || macs.has(plainMac(entry.mac))),
  );
}
