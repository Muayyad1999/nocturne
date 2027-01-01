/**
 * Point-to-point radio links (`nocturne-radio`): the two ends of a link, what
 * is known of each, the recommendation, and the requests that plan a change.
 *
 * Copied from the contract in `docs/dev/spec-radio.md` ("Links", "Surveys",
 * "The recommendation", "Proofs", "RPC, events and settings"): field names
 * are the backend's (`snake_case`), timestamps are milliseconds since the
 * epoch. A field written `?: T | null` is optional there; it is `null` or
 * absent when it is not known, and never a default that reads as an answer.
 * Fields marked *(not in the contract)* are read where the backend sends
 * them, and nothing is shown for them where it does not.
 *
 * Three things run through the whole surface:
 *
 * * **Nothing here changes a radio.** The methods that end in `.request` and
 *   `.propose` create and plan a change; a person approves that plan in
 *   Changes, or nothing happens.
 * * **Unknown, empty and not available are three values.** A read that failed
 *   has a `read_error`; a radio with no peer has a `radio` and no `peer`; a
 *   figure the stack or the protocol does not have is named in
 *   `not_available`.
 * * **A recommendation never travels without what it stands on**: `best` and
 *   `gain` come with `one_sided`, `assumed`, `trial`, `unverified` and `at`.
 */

import type { Radio, RadioPeer } from './core';
import type { RadioDeviceCoverage, Severity } from './monitor';

// ---------------------------------------------------------------- vocabulary

/** The master owns the frequency; the slave looks for it. */
export type EndRole = 'master' | 'slave';

/** Which ends Nocturne can write to. Derived, never set by hand. */
export type LinkControl = 'both' | 'master_only' | 'slave_only' | 'none';

export type LinkState = 'observing' | 'proposal' | 'executing' | 'probation' | 'settled' | 'held';

export type Manageable = 'yes' | 'read_only' | 'unreachable' | 'not_in_inventory';

/** How a device is reached, as the change engine works it out from the stored reads. */
export type ReachValue = 'direct' | 'through_link' | 'behind_link' | 'unknown';

/**
 * A channel, written `5795/40`: its centre (`control_mhz + offset_mhz`) and
 * its width.
 */
export interface Channel {
  /** The 20 MHz primary channel the platform configures. */
  control_mhz: number;
  /** The width of the whole channel. */
  width_mhz: number;
  /** The centre of the channel less the control frequency. */
  offset_mhz: number;
}

// -------------------------------------------------------------------- a link

export interface LinkEnd {
  role: EndRole;
  /** `null`: this end is not in the inventory. */
  device_id?: string | null;
  interface?: string | null;
  mac?: string | null;
  /** The name the other end reports for it. Chosen by whoever set that radio up: text. */
  seen_as?: string | null;
  manageable: Manageable;
  /** The device's `site`; `null` when it is empty. */
  site?: string | null;
  stack?: string | null;
  /** The software version from the device's facts. */
  software?: string | null;
}

export interface Pairing {
  source: 'auto' | 'manual';
  /** `confirmed`: both ends say so. `one_sided`: only one could be read. */
  confidence: 'confirmed' | 'one_sided' | 'manual';
  /** The facts the pairing rests on, in sentences. */
  evidence: string[];
  /** When the master was last seen with more than one peer. */
  seen_many_at?: number | null;
  at: number;
}

/** Tuning that can only narrow what is recommended; nothing in it is a permission. */
export interface LinkPolicy {
  /** What the link must carry from the master to the slave. */
  committed_down_bps?: number | null;
  /** What the link must carry from the slave to the master. */
  committed_up_bps?: number | null;
  /** Spectrum this link is never recommended, both edges included. */
  exclude_mhz: [number, number][];
  /** Whether the link is evaluated at all. */
  evaluate: boolean;
}

export interface RadioLink {
  id: string;
  name: string;
  /** `ends[0]` is the master, `ends[1]` the slave. */
  ends: [LinkEnd, LinkEnd];
  pairing: Pairing;
  control: LinkControl;
  /** A person's statement: these radios transmit in the same synchronised phase. */
  sync_group?: string | null;
  policy: LinkPolicy;
  state: LinkState;
  /** Why nothing is happening, in sentences. */
  held_by: string[];
  created_at: number;
  updated_at: number;
}

// ------------------------------------------------------------------ the list

/** `radio.links` parameters. */
export interface RadioLinksParams {
  site?: string;
  device_id?: string;
  control?: LinkControl;
  state?: LinkState;
  problem_only?: boolean;
  /** Default 100. */
  limit?: number;
  cursor?: string;
}

/** One end of a link, as the list has it. */
export interface EndBrief {
  device_id?: string | null;
  device_name?: string | null;
  interface?: string | null;
  mac?: string | null;
  manageable: Manageable;
  reach: ReachValue;
  /** What this end receives from the other. */
  signal_dbm?: number | null;
  snr_db?: number | null;
  /** The platform's own quality figure, where 100 is good. */
  quality_pct?: number | null;
  /** The name the other end reports for it *(not in the contract)*. */
  seen_as?: string | null;
  /** When these figures were read *(not in the contract)*. */
  read_at?: number | null;
}

/** The latest evaluation, with everything it may not travel without. */
export interface EvaluationBrief {
  at: number;
  ok: boolean;
  decision: Decision;
  best?: Channel | null;
  gain?: number | null;
  one_sided: boolean;
  assumed: boolean;
  trial: boolean;
  unverified: boolean;
}

export interface LinkSummary {
  id: string;
  name: string;
  control: LinkControl;
  state: LinkState;
  held_by: string[];
  master: EndBrief;
  slave: EndBrief;
  channel?: Channel | null;
  /** Seen from one end only. */
  one_sided: boolean;
  in_probation: boolean;
  last_evaluation?: EvaluationBrief | null;
  /** A read this row was made from has not met a real device of its type. */
  unverified: boolean;
  lab: boolean;
  /** The control frequency, also where the rest of the channel was not read *(not in the contract)*. */
  frequency_mhz?: number | null;
  /** What is wrong with the link beside what holds it, in sentences *(not in the contract)*. */
  problems?: string[] | null;
  /** The link's last move *(not in the contract; absent, the list asks `radio.history` for it)*. */
  last_move?: Move | null;
}

/** A master with several peers: a sector, which this feature does not manage. */
export interface NotPointToPoint {
  device_id: string;
  interface: string;
  peers: number;
  /** *(not in the contract)* */
  device_name?: string | null;
}

/** A radio that is no end of a link, and why *(not in the contract)*. */
export interface UnpairedRadio {
  device_id: string;
  device_name?: string | null;
  interface: string;
  role: string;
  why: string;
}

/** `radio.links` {@link RadioLinksParams} */
export interface RadioLinksPage {
  rows: LinkSummary[];
  next_cursor?: string | null;
  not_point_to_point: NotPointToPoint[];
  coverage: { devices: RadioDeviceCoverage[] };
  /** Every other radio that is no end of a link *(not in the contract)*. */
  unpaired?: UnpairedRadio[] | null;
  /** What could not be asked, in sentences *(not in the contract)*. */
  gaps?: string[] | null;
}

// ---------------------------------------------------------------- the status

/** A move back that probation asked for, planned and waiting for a person. */
export interface PlannedMove {
  link_id: string;
  change_id: string;
  what: string;
  why: string;
}

/** A move back the planner refused, and what a person can do instead. */
export interface RefusedMove {
  link_id: string;
  what: string;
  why: string;
  what_to_do: string;
}

/** An alert the feature would have raised, in a build with nothing to raise it. */
export interface RadioAlert {
  link_id: string;
  severity: Severity;
  text: string;
  at: number;
}

/** `radio.status` (no params). The interface offers its tab where this answers. */
export interface RadioStatusSummary {
  links: number;
  proposals: number;
  held: number;
  in_probation: number;
  planned: PlannedMove[];
  refused: RefusedMove[];
  /** Present only where `alerts.raise` is absent. */
  alerts?: RadioAlert[] | null;
  /** The reads and operations that have not met a real device. */
  unverified: string[];
}

// ------------------------------------------------------------------ one link

/** One end as last read. */
export interface EndStatus {
  end: LinkEnd;
  radio?: Radio | null;
  /** This end's own row about the other end. */
  peer?: RadioPeer | null;
  read_at?: number | null;
  /** Why the latest attempt to read this end did not work. */
  read_error?: string | null;
  /** Figures its stack or protocol does not have: not the same as not read. */
  not_available: string[];
  unverified: boolean;
  /** When the peers were read: the two reads fail independently *(not in the contract)*. */
  peers_read_at?: number | null;
}

/** The latest test, by a channel change, of the reach that change rested on. */
export interface ReachTest {
  change_id: string;
  at: number;
  passed: boolean;
  seen: string;
}

/** How an end is reached, as `changes.reach` answers it. */
export interface Reach {
  reach: ReachValue;
  /** The link the way crosses. */
  via?: string | null;
  /** The walk, hop by hop. */
  evidence: string[];
  /** What the walk could not see. */
  not_seen: string[];
  last_test?: ReachTest | null;
  as_of: number;
}

/**
 * One rung of the staged trust: 0 observe, 1 survey, 2 test the revert, 3
 * supervised moves. There is no fourth.
 */
export interface Rung {
  rung: number;
  done: boolean;
  /** What it still needs. */
  missing?: string | null;
}

/** `radio.link.get` `{id}` */
export interface LinkDetail {
  link: RadioLink;
  ends: [EndStatus, EndStatus];
  reach: [Reach, Reach];
  evaluation?: Evaluation | null;
  proofs: Proof[];
  ladder: Rung[];
  /** What could not be asked, in sentences *(not in the contract)*. */
  gaps?: string[] | null;
}

/** One end, as a person names it: an inventory device and interface, or a bare MAC and name. */
export interface LinkEndInput {
  device_id?: string;
  interface?: string;
  mac?: string;
  seen_as?: string;
}

/**
 * `radio.link.save` → {@link RadioLink}. Refused when the two ends are in
 * different worlds. `ends[0]` is the master.
 */
export interface LinkSaveParams {
  id?: string;
  /** Not given: it stays as it is. Empty: the link is called by the names of its two ends *(not in the contract)*. */
  name?: string;
  ends?: [LinkEndInput, LinkEndInput];
  sync_group?: string | null;
  policy?: LinkPolicy;
}

// -------------------------------------------------------------------- proofs

/** The change engine's own record that something was seen to work here. */
export interface Proof {
  id: string;
  kind: 'guard' | 'prepare' | 'retune' | 'survey';
  device_id: string;
  interface: string;
  role: EndRole;
  /** Of the written device, at the time. */
  software: string;
  peer?: { device_id?: string | null; mac: string; software?: string | null } | null;
  reach: ReachValue;
  /** The login Nocturne used, never its secret. */
  account: string;
  lines_hash: string;
  /** A drill: which of its two stages passed on this device. */
  stages: { frame: boolean; real_line: boolean };
  /** The proof a drill's second stage was taken from, where it was not run here. */
  real_line_from?: string | null;
  measured: {
    fired_after_s?: number | null;
    blinked?: boolean | null;
    follow_s?: number | null;
    management_return_s?: number | null;
    outage_s?: number | null;
  };
  change_id: string;
  at: number;
  valid: boolean;
  invalid_because?: string | null;
}

// ------------------------------------------------------------------- surveys

/**
 * What a survey measured. `networks`: transmitters the radio could decode,
 * with their strength, blind to everything else and no airtime. `usage`: per
 * channel, the share of time busy and a noise floor. `spectrum`: power per
 * frequency.
 */
export type SurveyMeasures = 'networks' | 'usage' | 'spectrum';

/** What a survey can be shown to have walked. */
export interface SurveyCoverage {
  /** `false`: what it walked cannot be shown, and it rules no channel in. */
  known: boolean;
  control_mhz: number[];
}

/** One row of a `usage` or `spectrum` survey. */
export interface SurveyRow {
  control_mhz: number;
  width_mhz?: number | null;
  busy_pct?: number | null;
  noise_floor_dbm?: number | null;
  networks?: number | null;
  max_signal_dbm?: number | null;
  avg_dbm?: number | null;
  peak_dbm?: number | null;
}

/** A transmitter a survey decoded. Its names were chosen by strangers: show them as text. */
export interface SurveyNetwork {
  address: string;
  ssid?: string | null;
  name?: string | null;
  control_mhz: number;
  width_mhz?: number | null;
  offset_mhz?: number | null;
  signal_dbm?: number | null;
  noise_floor_dbm?: number | null;
  /** One of the operator's own radios. */
  own: boolean;
}

/** One survey of one end. */
export interface Survey {
  id: string;
  link_id?: string | null;
  device_id: string;
  interface: string;
  end: EndRole;
  /** The change that ran it: raw output, approval and transcript are there. */
  change_id: string;
  /** The profile's survey id. */
  survey: string;
  measures: SurveyMeasures;
  started_at: number;
  finished_at: number;
  /** Measured from the other end's peer uptime. `null`: could not be measured. */
  outage_s?: number | null;
  covered: SurveyCoverage;
  /** Only when `radio.surveys` was asked for this one `id`. */
  rows?: SurveyRow[] | null;
  /** Only when `radio.surveys` was asked for this one `id`. */
  networks?: SurveyNetwork[] | null;
  /** Addresses left out because they are this link's own peer. */
  removed: string[];
  ok: boolean;
  error?: string | null;
  unverified: boolean;
  /** The radio's own floor on its working channel, read with the survey. */
  noise_floor_dbm?: number | null;
  working?: Channel | null;
}

/** `radio.surveys` → {@link RadioPage} of {@link Survey} */
export interface SurveysParams {
  link_id?: string;
  device_id?: string;
  id?: string;
  /** Default 50. */
  limit?: number;
  cursor?: string;
}

// ------------------------------------------------------------ the evaluation

export type Decision = 'stay' | 'proposal' | 'held';

export type Radar = 'radar' | 'not_radar' | 'unknown';

/** How far the evidence for a channel goes at one end. */
export type EvidenceClass =
  | 'measured'
  | 'measured_off_peak'
  | 'heard'
  | 'nothing_decoded'
  | 'no_better_than_now';

/** The figures of the direction one end receives. */
export interface EndFigures {
  signal_dbm?: number | null;
  quiet_snr_db: number;
  busy_snr_db: number;
  /** The busy fraction, 0 to 1. */
  busy: number;
  rate_bps: number;
}

/** A scored channel. What an evaluation recorded by an earlier version can lack is optional. */
export interface Scored {
  channel: Channel;
  radar: Radar;
  down_bps: number;
  up_bps: number;
  /** The share of its need the worse direction would get, 0 to 1. */
  q: number;
  /** What a move there would take from the operator's other links. */
  harm: number;
  a: number;
  /** What it would cost as a radar channel, and the detections on it in the last 30 days. */
  k_dfs?: number;
  detections?: number;
  /** `null` for the channel in use, and where that one cannot be scored. */
  gain?: number | null;
  /** What a move there has to gain; for a radar channel, what it would have had to. */
  required?: number;
  evidence: { master: EvidenceClass; slave: EvidenceClass };
  ends?: { master: EndFigures; slave: EndFigures };
  /** Why it is not a possible target. Empty: it is one. The channel in use is the baseline and has none. */
  not_a_target: string[];
  /** Nothing of the slave's list or power can be read. */
  slave_unseen?: boolean;
  /** Nothing of the master's can: at most a recommendation to whoever controls it. */
  master_unseen?: boolean;
  /** What an assumption stood in for in these figures. */
  assumed?: string[];
  /** From 1, among the possible targets and the channel in use. `null`: not ranked. */
  rank?: number | null;
  /** The others it ties with where nothing was decoded: shown instead of a rank. */
  scan_cannot_tell?: Channel[];
}

export interface Finding {
  kind: string;
  text: string;
}

export interface EvaluationBasis {
  ends: {
    master: 'observed' | 'blind' | 'unreachable';
    slave: 'observed' | 'blind' | 'unreachable' | 'not_in_inventory';
  };
  /** True whenever either end is not `observed`. */
  one_sided: boolean;
  surveys: {
    end: EndRole;
    survey_id: string;
    at: number;
    hours: 'busy' | 'quiet' | 'other';
    measures: SurveyMeasures;
    coverage_known: boolean;
    unverified: boolean;
  }[];
  passive: { window_days: number; busy_hour_days: number; samples: number; from: 'monitor' | 'none' };
  /** Every measurement an assumption stood in for, by name. */
  assumed: string[];
  /** Figures the stacks and protocols involved cannot give. */
  not_available: string[];
  /** Every default that went into the numbers. */
  constants: Record<string, unknown>;
  /** Reads and operations in the chain that have not met a real device. */
  unverified: string[];
}

/** One evaluation. One that failed is stored as a failure and is the latest. */
export interface Evaluation {
  id: string;
  link_id: string;
  at: number;
  ok: boolean;
  error?: string | null;
  /** Everything the engine was given; an evaluation can be recomputed from it. */
  input: unknown;
  input_hash: string;
  basis: EvaluationBasis;
  /** `null`: it could not be formed, and `why` says why. */
  need: {
    /** `null`: not known. 0: known, and nothing. */
    down_bps?: number | null;
    up_bps?: number | null;
    source: 'committed' | 'traffic' | 'unknown';
    /** The top rate at the present width: stands in for a direction that is not known. */
    ref_bps?: number | null;
    airtime?: { down: number; up: number; from: 'device' | 'traffic' | 'assumed' };
  } | null;
  /** The share of its need the link gets now. `null` where the stack reports no rates. */
  achieved?: number | null;
  /** `null`: the channel in use cannot be scored, and is in `not_scored`. */
  current: Scored | null;
  /** Every other scored channel, possible targets first, ranked. */
  candidates: Scored[];
  not_scored: { channel: Channel; reason: string }[];
  decision: Decision;
  /** The decision in one sentence, and that the need is not known where it is not. */
  why?: string;
  /**
   * The highest-ranked possible target. Where the master cannot be asked it
   * is a recommendation to whoever controls it, and never the target of a change.
   */
  best?: Channel | null;
  /** What a gain is counted from: the better of what the surveys predict here and what the link does here. */
  base?: number | null;
  gain?: number | null;
  required?: number | null;
  trial: boolean;
  /** Each row of "when to move" that did not hold. */
  held_by: string[];
  findings: Finding[];
}

// ------------------------------------------------------------------- history

/** One step in the history of a link's channel. */
export interface Move {
  at: number;
  from?: Channel | null;
  to: Channel | null;
  by: 'person' | 'device' | 'outside' | 'unknown';
  change_id?: string | null;
  predicted_gain?: number | null;
  realised_gain?: number | null;
  outcome?: string | null;
  /** The control frequencies, where the whole channel was not read *(not in the contract)*. */
  from_mhz?: number | null;
  to_mhz?: number | null;
  /** What `by` was decided from *(not in the contract)*. */
  note?: string | null;
}

/** What the paged methods answer: `radio.evaluations`, `radio.surveys`, `radio.history`. */
export interface RadioPage<T> {
  rows: T[];
  next_cursor?: string | null;
}

// ------------------------------------------------- what a person can ask for

/** `radio.links.refresh` → `{job_id}`: collects the two kinds and pairs again. */
export interface RadioRefreshParams {
  device_ids?: string[];
}

/** One device in the `result` of a reading. */
export interface RadioRefreshProblem {
  device_id: string;
  name: string;
  error: string;
}

/** The `result` of that job *(not in the contract)*. */
export interface RadioRefreshResult {
  /** How many devices it was to read. */
  asked: number;
  /** Devices whose radios could not be read, or were not because the reading was stopped. */
  failed: RadioRefreshProblem[];
  /** Devices that answered with rows nobody could make sense of, which were left out. */
  incomplete: RadioRefreshProblem[];
  /** Devices that were named and not asked, because no radio of theirs can be read. */
  skipped: { device_id: string; name: string; why: string }[];
  /** Links that were found by it. */
  made: { id: string; name: string }[];
  /** How many links there are now. */
  links: number;
}

/** `radio.survey.request` → {@link RadioChange} */
export interface SurveyRequestParams {
  link_id: string;
  end: EndRole;
  survey?: string;
}

/** `radio.retune.propose` → {@link RadioChange}. Without `to`: the latest evaluation's best. */
export interface RetuneProposeParams {
  link_id: string;
  to?: Channel;
}

/** `radio.prepare.propose` → {@link RadioChange}: adds to the slave's list, for good. */
export interface PrepareProposeParams {
  link_id: string;
  add: number[];
}

/** `radio.drill.propose` → {@link RadioChange} */
export interface DrillProposeParams {
  link_id: string;
  end: EndRole;
}

/** `radio.guard.remove.propose` → {@link RadioChange} */
export interface GuardRemoveProposeParams {
  device_id: string;
  name: string;
}

/** A change that was created and is being planned. Nothing runs until a person approves it. */
export interface RadioChange {
  change_id: string;
  job_id: string;
}

/** One entry of `changes.guards`, the ledger of reverts Nocturne armed. */
export interface LedgerGuard {
  device_id: string;
  mac?: string | null;
  name: string;
  change_id: string;
  /** Empty for a drill's first stage, which restores nothing. */
  restores: { property: string; value: string }[];
  armed_at: number;
  due_at: number;
  open: boolean;
}

// ------------------------------------------------------------------ settings

/**
 * The `radio` settings section (`settings.get` / `settings.set`). Read key
 * by key: a build declares the keys it reads, so any of them may be absent.
 */
export interface RadioSettings {
  enabled?: boolean;
  /** When every link is evaluated: the machine's local time, as schedules are. */
  evaluate_at?: string;
  evidence_days?: number;
  /** Used only where a link has no traffic history. */
  busy_hours?: [number, number];
  headroom?: number;
  mac_efficiency?: number;
  fade_margin_db?: number;
  own_coupled_dbm?: number;
  assumed_busy?: number;
  quiet_bin_dbm?: number;
  assumed_level_db?: number;
  min_gain?: number;
  min_ratio?: number;
  sufficient?: number;
  explained_within?: number;
  persistence?: { days: number; window_days: number };
  survey_max_age_h?: number;
  /** Days the channel in use was watched in busy hours. */
  coverage_days?: number;
  probation_h?: number;
  probation_worse_by?: number;
  probation_fade_db?: number;
  quarantine_days?: number;
  probation_loss_margin?: number;
  /** How many reads running a master must have had the same one peer before the two are paired. */
  pair_after_reads?: number;
}

// -------------------------------------------------------------------- events

/** Topic `radio.link.changed`. */
export interface RadioLinkChangedEvent {
  id: string;
}

/** Topic `radio.state`. */
export interface RadioStateEvent {
  link_id: string;
  state: LinkState;
  held_by: string[];
}

/** Topic `radio.evaluated`. */
export interface RadioEvaluatedEvent extends EvaluationBrief {
  link_id: string;
}

/** Topic `radio.survey.stored`. */
export interface RadioSurveyStoredEvent {
  link_id: string;
  survey_id: string;
  ok: boolean;
}

/** Topic `radio.moved`. */
export interface RadioMovedEvent {
  link_id: string;
  from?: Channel | null;
  to: Channel | null;
  by: Move['by'];
}

/** Every topic the feature publishes, with its payload. */
export type RadioEvent =
  | { topic: 'radio.link.changed'; payload: RadioLinkChangedEvent }
  | { topic: 'radio.state'; payload: RadioStateEvent }
  | { topic: 'radio.evaluated'; payload: RadioEvaluatedEvent }
  | { topic: 'radio.survey.stored'; payload: RadioSurveyStoredEvent }
  | { topic: 'radio.moved'; payload: RadioMovedEvent };
