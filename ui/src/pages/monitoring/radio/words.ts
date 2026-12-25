/**
 * The words of the radio screens, in one place, so that the list, a link's
 * page and its charts call one thing by one name.
 *
 * `docs/dev/spec-radio.md` ("The interface") lists the states that must read
 * differently in words and not only in colour: a figure nobody read and a
 * figure that does not exist, a device that was not asked and a device with
 * no radio, a trial and a proposal, a revert that passed and one nobody
 * tested. Every one of those sentences is made here and is pure, so that it
 * can be tested without a screen.
 *
 * The labels a radio change's own page uses for the same facts (how a device
 * is reached) are the same words there (`pages/changes/radio`): a person goes
 * from one page to the other to approve what this one asked for.
 */

import type { Radio } from '@/api/types/core';
import type { RadioReadState } from '@/api/types/monitor';
import type {
  Channel,
  EndRole,
  Evaluation,
  EvaluationBrief,
  EvidenceClass,
  LinkControl,
  LinkEnd,
  LinkState,
  Manageable,
  Move,
  Radar,
  ReachValue,
  Scored,
  Survey,
  SurveyMeasures,
  SurveyNetwork,
} from '@/api/types/radio';
import type { StatusTone } from '@/design/tone';
import { formatDuration, formatPercent, formatRate, plural, type Numeric } from '@/lib/format';
import { metricFormat } from '../vocab';

// ----------------------------------------------------------------- figures

export const dbm = metricFormat('radio.signal_dbm');
export const decibels = metricFormat('radio.snr_db');
export const megahertz = metricFormat('radio.freq_mhz');

/** `5795/40`: the centre of the channel and its width. */
export function channelText(channel: Channel): string {
  return `${channel.control_mhz + channel.offset_mhz}/${channel.width_mhz}`;
}

/**
 * With the control frequency where it is not the centre: that is the number
 * the device's own configuration shows, and `5795/40` beside
 * `frequency=5785` reads as a mistake without it.
 */
export function channelInFull(channel: Channel): string {
  return channel.offset_mhz === 0
    ? channelText(channel)
    : `${channelText(channel)} (control ${channel.control_mhz})`;
}

/** The spectrum it takes: `5775 to 5815 MHz`. */
export function channelSpan(channel: Channel): string {
  const centre = channel.control_mhz + channel.offset_mhz;
  return `${centre - channel.width_mhz / 2} to ${megahertz(centre + channel.width_mhz / 2)}`;
}

export function sameChannel(a: Channel | null | undefined, b: Channel | null | undefined): boolean {
  if (!a || !b) return false;
  return a.control_mhz === b.control_mhz && a.width_mhz === b.width_mhz && a.offset_mhz === b.offset_mhz;
}

/**
 * The whole channel a radio is on, or `null` when any part of it was not
 * read: a slave has no width of its own, and a width that was guessed would
 * make a channel nobody is on.
 */
export function channelOf(radio: Radio | null | undefined): Channel | null {
  if (radio?.frequency_mhz == null || radio.width_mhz == null || radio.offset_mhz == null) return null;
  return { control_mhz: radio.frequency_mhz, width_mhz: radio.width_mhz, offset_mhz: radio.offset_mhz };
}

/** One MAC in the way any of the platforms writes it. */
export function plainMac(mac: string | null | undefined): string {
  return (mac ?? '').toLowerCase().replace(/[^0-9a-f]/g, '');
}

/**
 * Text that came over the air or from a device: a network's name can hold
 * characters that turn the direction of the text after it, or that cannot be
 * seen at all.
 */
export function airText(text: string): string {
  return text.replace(/[\u0000-\u001f\u007f-\u009f\u061c\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]/g, '\ufffd');
}

// ------------------------------------------------ a figure that is not there

export type Figure =
  | 'signal'
  | 'remote_signal'
  | 'snr'
  | 'noise'
  | 'quality'
  | 'rates'
  | 'retries'
  | 'uptime'
  | 'distance';

/**
 * What a figure may be called in `not_available`: the profile's word for it
 * (`provides`) and the names of the fields it fills.
 */
const FIGURE_NAMES: Record<Figure, readonly string[]> = {
  signal: ['signal', 'signal_dbm'],
  remote_signal: ['remote_signal', 'remote_signal_dbm'],
  snr: ['snr', 'snr_db'],
  noise: ['noise_floor', 'noise_floor_dbm', 'noise_dbm'],
  quality: ['quality', 'quality_pct', 'tx_quality_pct', 'rx_quality_pct', 'quality_tx_pct', 'quality_rx_pct'],
  rates: ['rates', 'tx_rate_bps', 'rx_rate_bps'],
  retries: ['retries', 'retry_pct', 'tx_retries'],
  uptime: ['uptime', 'uptime_s'],
  distance: ['distance', 'distance_m'],
};

/** Whether the stack or the protocol has no such figure, which is not the same as not having read it. */
export function doesNotExist(figure: Figure, notAvailable: readonly string[]): boolean {
  return notAvailable.some((name) => FIGURE_NAMES[figure].includes(name));
}

/** `wireless under nv2`, `wifi`: what a radio's figures depend on. */
export function stackText(radio: Pick<Radio, 'stack' | 'protocol'>): string {
  return radio.protocol ? `${radio.stack} under ${radio.protocol}` : radio.stack;
}

// ------------------------------------------------------------------ one end

export const ROLE: Record<EndRole, string> = { master: 'Master', slave: 'Slave' };

export const MANAGEABLE: Record<Manageable, string> = {
  yes: 'Can be read and written',
  read_only: 'Read only',
  unreachable: 'Does not answer',
  not_in_inventory: 'Not in the inventory',
};

export const REACH_LABEL: Record<ReachValue, string> = {
  direct: 'Reached directly',
  through_link: 'Reached through its own link',
  behind_link: 'Reached across another link',
  unknown: 'The way is not known',
};

/** Not direct is never good news here; a missing fact is not a fault. */
export const REACH_TONE: Record<ReachValue, StatusTone> = {
  direct: 'ok',
  through_link: 'warn',
  behind_link: 'warn',
  unknown: 'idle',
};

const REACH_SHORT: Record<ReachValue, string> = {
  direct: 'directly',
  through_link: 'through its own link',
  behind_link: 'across another link',
  unknown: 'way not known',
};

/**
 * How an end is reached, after its name in a cell. An end that is not in the
 * inventory or does not answer has no way worth naming: that is what the cell
 * says instead.
 */
export function reachShort({ manageable, reach }: { manageable: Manageable; reach: ReachValue }): string {
  if (manageable === 'not_in_inventory') return 'not in the inventory';
  if (manageable === 'unreachable') return 'does not answer';
  return manageable === 'read_only' ? `${REACH_SHORT[reach]}, read only` : REACH_SHORT[reach];
}

/** What to call an end: its inventory name, else what the other end calls it, else its MAC. */
export function endName(end: LinkEnd, names: ReadonlyMap<string, string>): string {
  const known = end.device_id ? names.get(end.device_id) : undefined;
  if (known) return known;
  if (end.seen_as) return airText(end.seen_as);
  return end.mac ?? end.device_id ?? `the ${end.role}`;
}

// ------------------------------------------------------------------ the link

export const CONTROL: Record<LinkControl, { label: string; short: string; detail: string }> = {
  both: { label: 'Both ends', short: 'Controls both ends', detail: 'Nocturne can read and write both ends.' },
  master_only: {
    label: 'The master only',
    short: 'Controls the master',
    detail:
      'Nocturne cannot write the slave, nor read its list, its country or its power. A move needs your statement that the slave will find the new channel.',
  },
  slave_only: {
    label: 'The slave only',
    short: 'Controls the slave',
    detail:
      'Nocturne cannot write the master, so it does not move this link: a slave pointed where its master is not is an outage. It can recommend a channel and add frequencies to the slave’s list.',
  },
  none: {
    label: 'Neither end',
    short: 'Controls neither end',
    detail: 'Neither end can be written: the link is read, charted and alerted on, and nothing else.',
  },
};

export const STATE: Record<LinkState, { label: string; tone: StatusTone; detail: string }> = {
  observing: { label: 'Observing', tone: 'idle', detail: 'Read and recorded. Nothing is proposed.' },
  proposal: { label: 'Proposal', tone: 'info', detail: 'A better channel was found. Nothing moves until you approve a plan in Changes.' },
  executing: { label: 'Change running', tone: 'maint', detail: 'A change of this link is being applied.' },
  probation: { label: 'Probation', tone: 'info', detail: 'Moved lately: the new channel is being compared with the record of the old one.' },
  settled: { label: 'Settled', tone: 'ok', detail: 'The last move held up against the record of the old channel.' },
  held: { label: 'Held', tone: 'warn', detail: 'Nothing is done with this link, for the reasons given.' },
};

export const ONE_SIDED =
  'Seen from one end only: nothing read from the other end has said that the two belong together.';

// ------------------------------------------------------- what was read at all

/** What an absent row means, per device. */
export const READ_STATE: Record<RadioReadState, string> = {
  ok: 'Read',
  unsupported: 'Not collected for this device type',
  no_radio: 'Read, and it has no radio',
  failed: 'The read failed',
  held: 'Not read: held by a radio change',
  never: 'Not read yet',
};

export const UNVERIFIED = 'This read has not been checked against a real RouterOS device.';

// ------------------------------------------------------------------- moves

export const MOVED_BY: Record<Move['by'], string> = {
  person: 'a change approved in Nocturne',
  device: 'the radio itself',
  outside: 'somebody outside Nocturne',
  unknown: 'not known',
};

function whereText(channel: Channel | null | undefined, frequency: number | null | undefined): string | undefined {
  if (channel) return channelText(channel);
  return frequency == null ? undefined : megahertz(frequency);
}

/** Where a move began, or nothing for the row that says where the link was first seen. */
export function movedFrom(move: Move): string | undefined {
  return whereText(move.from, move.from_mhz);
}

export function movedTo(move: Move): string {
  return whereText(move.to, move.to_mhz) ?? 'a channel that was not read';
}

/** The same in a cell of the list, under the time of the move. */
export const MOVED_SHORT: Record<Move['by'], string> = {
  person: 'approved here',
  device: 'by itself',
  outside: 'outside Nocturne',
  unknown: 'cause not known',
};

/** A step in the history that moved nothing: the row a link starts with. */
export function isFirstSeen(move: Move): boolean {
  return movedFrom(move) === undefined;
}

/** `+22% of its need`: a gain is a share of what the link needs, so it is never printed bare. */
export function gainText(gain: Numeric): string {
  if (gain == null || !Number.isFinite(gain)) return 'not known';
  const text = formatPercent(gain, { fromRatio: true });
  return `${gain > 0 && text !== '0%' ? '+' : ''}${text} of its need`;
}

// ------------------------------------------------------------------ surveys

export const MEASURES: Record<SurveyMeasures, { label: string; detail: string }> = {
  networks: {
    label: 'Networks',
    detail: 'The transmitters the radio could decode, with their strength. It is blind to everything else and measures no airtime.',
  },
  usage: { label: 'Channel usage', detail: 'For each channel, the share of time it is busy and a noise floor.' },
  spectrum: { label: 'Spectrum', detail: 'Power for each frequency.' },
};

/** How much of the band a survey can be shown to have walked. */
export function coverageText({ covered }: Pick<Survey, 'covered'>): string {
  if (!covered.known) return 'Coverage not known';
  if (covered.control_mhz.length === 0) return 'No channel';
  return plural(covered.control_mhz.length, 'channel');
}

/**
 * The frequencies a survey covered on which it decoded nothing: those inside
 * no network's channel. A 40 MHz network is there on both of its halves.
 */
export function nothingDecodedOn(survey: Pick<Survey, 'covered'>, networks: readonly SurveyNetwork[]): number[] {
  const taken = networks.map(({ control_mhz, width_mhz, offset_mhz }) => ({
    centre: control_mhz + (offset_mhz ?? 0),
    half: (width_mhz ?? 0) / 2,
    control_mhz,
  }));
  return survey.covered.control_mhz.filter(
    (frequency) =>
      !taken.some(
        ({ centre, half, control_mhz }) => frequency === control_mhz || Math.abs(frequency - centre) < half,
      ),
  );
}

export function outageText({ outage_s }: Pick<Survey, 'outage_s'>): string {
  return outage_s == null ? 'Could not be measured' : formatDuration(outage_s * 1000);
}

export const HOURS = { busy: 'busy hours', quiet: 'quiet hours', other: 'other hours' } as const;

// ------------------------------------------------------- the recommendation

export const RADAR: Record<Radar, string> = {
  radar: 'a radar channel',
  not_radar: 'not a radar channel',
  unknown: 'radar status unknown',
};

/** What the radio's own list says of radar on the channel in use, and on the one recommended. */
export function radarFacts({ current, best, candidates }: Evaluation): string[] {
  const scored = best ? candidates.find((entry) => sameChannel(entry.channel, best)) : undefined;
  return [current, ...(scored && !sameChannel(scored.channel, current.channel) ? [scored] : [])].map(
    ({ channel, radar }) => `${channelText(channel)}: ${RADAR[radar]}.`,
  );
}

/** Weakest first: what a predicted figure is worth is what its weaker end is worth. */
const WEAKEST: readonly EvidenceClass[] = ['nothing_decoded', 'heard', 'measured_off_peak', 'measured'];

/**
 * What a predicted figure says, which it is never printed without. An end
 * that was not seen adds nothing here: that has a sentence of its own.
 */
export function predictionText({ channel, evidence }: Pick<Scored, 'channel' | 'evidence'>): string {
  const name = channelText(channel);
  const weakest = WEAKEST.find((kind) => evidence.master === kind || evidence.slave === kind);
  switch (weakest) {
    case 'nothing_decoded':
      return `That is the most ${name} can be from what is known: a survey decoded nothing on it, and is silent about what it cannot decode.`;
    case 'heard':
      return `That is what ${name} would give if every network a survey decoded were transmitting all the time and nothing else were there.`;
    case 'measured_off_peak':
      return `That is a prediction from surveys taken outside this link’s busy hours.`;
    case 'measured':
      return 'That is a prediction from surveys taken in this link’s busy hours.';
    default:
      return `No survey has seen ${name}.`;
  }
}

/** Which ends an evaluation could see; nothing when it saw both. */
export function oneSidedText({ ends, one_sided }: Evaluation['basis']): string | null {
  if (!one_sided) return null;
  const seen = (['master', 'slave'] as const).filter((end) => ends[end] === 'observed');
  if (seen.length !== 1) return 'Computed without a survey of either end.';
  const [near] = seen;
  const far = near === 'master' ? 'slave' : 'master';
  return `Computed from the ${near} end only; the ${far} end is assumed no better on any channel than it is now.`;
}

export interface Recommendation {
  tone: StatusTone;
  /** The recommendation itself. */
  sentence: string;
  /** What that figure is and what it stands on, a sentence each. */
  grounds: string[];
}

/**
 * The recommendation in a sentence. A failed evaluation is the latest one:
 * the success before it is not shown as if it still held.
 */
export function recommendation(evaluation: Evaluation): Recommendation {
  if (!evaluation.ok) {
    return {
      tone: 'crit',
      sentence: 'The last evaluation failed, so there is no recommendation.',
      grounds: [evaluation.error ? sentence(evaluation.error) : 'It gave no reason.'],
    };
  }
  const { best, basis, decision, current } = evaluation;
  const here = channelText(current.channel);
  const scored = best ? evaluation.candidates.find((entry) => sameChannel(entry.channel, best)) : undefined;
  const oneSided = oneSidedText(basis);
  const grounds: string[] = [];

  if (best && evaluation.gain != null) {
    const required = evaluation.required == null ? '' : `; a move is proposed from ${gainText(evaluation.required)}`;
    grounds.push(
      decision === 'proposal'
        ? `Expected gain: ${gainText(evaluation.gain)}, in the direction that does worse and less what the move would take from your other links${required}.`
        : `The best other channel, ${channelText(best)}, is at ${gainText(evaluation.gain)}${required}.`,
    );
    if (scored) grounds.push(predictionText(scored));
  }
  if (evaluation.achieved != null) {
    grounds.push(`On ${here} the link gets ${formatPercent(evaluation.achieved, { fromRatio: true })} of what it needs now.`);
  }
  if (oneSided) grounds.push(oneSided);

  if (decision === 'proposal' && best) {
    return {
      tone: 'info',
      sentence: evaluation.trial
        ? `Try ${channelText(best)}: a trial, because the evidence for it has gaps.`
        : `Move from ${here} to ${channelText(best)}.`,
      grounds,
    };
  }
  if (decision === 'held') {
    return { tone: 'warn', sentence: `Nothing is recommended while this link is held on ${here}.`, grounds };
  }
  return { tone: 'ok', sentence: `Stay on ${here}.`, grounds };
}

/**
 * What a recommendation may not travel without, short enough to stand whole
 * under it in a list, and in sentences. That it is a trial is said beside the
 * channel itself.
 */
export function qualifiers(brief: EvaluationBrief): { short: string[]; full: string[] } {
  const all = [
    brief.one_sided && { short: 'one end', full: 'Computed from one end only.' },
    brief.assumed && { short: 'assumptions', full: 'It rests on assumptions.' },
    brief.unverified && { short: 'unchecked', full: 'It was computed from reads that have not been checked against a real device.' },
  ].filter((entry) => entry !== false);
  return { short: all.map((entry) => entry.short), full: all.map((entry) => entry.full) };
}

/** What the link must carry, and who says so. */
export function needText({ need }: Pick<Evaluation, 'need'>): string {
  if (need.source === 'unknown' || (need.down_bps == null && need.up_bps == null)) {
    return 'Not known: no rate was committed, and its traffic has not been recorded.';
  }
  const from = need.source === 'committed' ? 'as committed in its settings' : 'taken from its own traffic';
  return `${formatRate(need.down_bps)} from the master and ${formatRate(need.up_bps)} from the slave, ${from}.`;
}

/** First words that are no name: a device called `tower-a`, or `one-2`, keeps its small letter. */
const ORDINARY = /^(?:an?|cannot|how|its?|neither|no|nothing|one|only|paired|seen|the|there|this|two|what|which|why)(?=[\s,:;])/;

/** The backend's words with a full stop, for after a colon: `no station is registered on TOWER-B wlan1.` */
export function ended(text: string): string {
  const said = airText(text.trim());
  return /[.!?…]$/.test(said) ? said : `${said}.`;
}

/** The same as a sentence of its own, in a list or in a paragraph. */
export function sentence(text: string): string {
  const said = ended(text);
  return ORDINARY.test(said) ? said.charAt(0).toUpperCase() + said.slice(1) : said;
}

/** What a person is told to do instead: it starts with a verb, and that can be any. */
export function instruction(text: string): string {
  const said = ended(text);
  return /^[a-z]+\s/.test(said) ? said.charAt(0).toUpperCase() + said.slice(1) : said;
}

/** Old enough that a figure must not be taken for the present one. */
export function isOld(at: number | null | undefined): at is number {
  return at != null && Date.now() - at > 3_600_000;
}
