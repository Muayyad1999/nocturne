/**
 * The answers of `radio.ts` in the two ways a backend can have nothing for a
 * field: `null`, as one writes that knows the field, and no field at all, as
 * one that is older than it. The contract allows both and the fixtures mix
 * them, so a page that takes one of the two for a value looks right until it
 * meets the other.
 */

import type { Radio, RadioPeer } from '../../src/api/types/core';
import type {
  EndBrief,
  EndFigures,
  EndStatus,
  Evaluation,
  EvaluationBrief,
  LedgerGuard,
  LinkDetail,
  LinkEnd,
  LinkPolicy,
  LinkSummary,
  Move,
  NotPointToPoint,
  Pairing,
  Proof,
  RadioLink,
  RadioLinksPage,
  RadioPage,
  RadioStatusSummary,
  Reach,
  Rung,
  Scored,
  Survey,
  SurveyNetwork,
  SurveyRow,
  UnpairedRadio,
} from '../../src/api/types/radio';

/** The names of the fields that may be missing or `null`; what is `unknown` may be anything and says nothing. */
type OpenKeys<T> = {
  [K in keyof T]-?: unknown extends T[K] ? never : undefined extends T[K] ? (null extends T[K] ? K : never) : never;
}[keyof T];

/** The compiler asks for every one of them, so a field the contract gains cannot be forgotten here. */
type Open<T> = Record<OpenKeys<T>, null>;

type Need = NonNullable<Evaluation['need']>;
type ProofPeer = NonNullable<Proof['peer']>;

const LINKS: Open<RadioLinksPage> = { next_cursor: null, unpaired: null, gaps: null };
const SUMMARY: Open<LinkSummary> = {
  channel: null,
  last_evaluation: null,
  frequency_mhz: null,
  problems: null,
  last_move: null,
};
const BRIEF: Open<EndBrief> = {
  device_id: null,
  device_name: null,
  interface: null,
  mac: null,
  signal_dbm: null,
  snr_db: null,
  quality_pct: null,
  seen_as: null,
  read_at: null,
};
const EVALUATED: Open<EvaluationBrief> = { best: null, gain: null };
const SECTOR: Open<NotPointToPoint> = { device_name: null };
const UNPAIRED: Open<UnpairedRadio> = { device_name: null };
const STATUS: Open<RadioStatusSummary> = { alerts: null };
const DETAIL: Open<LinkDetail> = { evaluation: null, gaps: null };
const LINK: Open<RadioLink> = { sync_group: null };
const PAIRING: Open<Pairing> = { seen_many_at: null };
const POLICY: Open<LinkPolicy> = { committed_down_bps: null, committed_up_bps: null };
const END: Open<LinkEnd> = {
  device_id: null,
  interface: null,
  mac: null,
  seen_as: null,
  site: null,
  stack: null,
  software: null,
};
const END_STATUS: Open<EndStatus> = { radio: null, peer: null, read_at: null, read_error: null, peers_read_at: null };
const RADIO: Open<Radio> = {
  default_name: null,
  mode: null,
  single_peer: null,
  virtual_of: null,
  enabled: null,
  mac: null,
  bssid: null,
  ssid: null,
  name: null,
  protocol: null,
  band: null,
  state: null,
  radar_wait: null,
  frequency_mhz: null,
  width_mhz: null,
  offset_mhz: null,
  configured_frequency: null,
  configured_width: null,
  scan_list: null,
  scan_numbers: null,
  scan_opaque: null,
  scan_effective: null,
  country: null,
  regulatory_mode: null,
  installation: null,
  tx_power_dbm: null,
  noise_floor_dbm: null,
  peers: null,
  auto_channel: null,
  managed_by: null,
};
const PEER: Open<RadioPeer> = {
  peer_name: null,
  signal_dbm: null,
  signal_chains: null,
  remote_signal_dbm: null,
  noise_floor_dbm: null,
  snr_db: null,
  tx_rate_bps: null,
  rx_rate_bps: null,
  tx_mcs: null,
  rx_mcs: null,
  tx_quality_pct: null,
  rx_quality_pct: null,
  quality_kind: null,
  tx_frames: null,
  tx_retries: null,
  uptime_s: null,
  distance_m: null,
};
const REACH: Open<Reach> = { via: null, last_test: null };
const RUNG: Open<Rung> = { missing: null };
const EVALUATION: Open<Evaluation> = {
  error: null,
  achieved: null,
  best: null,
  base: null,
  gain: null,
  required: null,
};
const NEED: Open<Need> = { down_bps: null, up_bps: null, ref_bps: null };
const SCORED: Open<Scored> = { gain: null, rank: null };
const FIGURES: Open<EndFigures> = { signal_dbm: null };
const PROOF: Open<Proof> = { peer: null, real_line_from: null, invalid_because: null };
const PROOF_PEER: Open<ProofPeer> = { device_id: null, software: null };
const MEASURED: Open<Proof['measured']> = {
  fired_after_s: null,
  blinked: null,
  follow_s: null,
  management_return_s: null,
  outage_s: null,
};
const SURVEY: Open<Survey> = {
  link_id: null,
  outage_s: null,
  rows: null,
  networks: null,
  error: null,
  noise_floor_dbm: null,
  working: null,
};
const ROW: Open<SurveyRow> = {
  width_mhz: null,
  busy_pct: null,
  noise_floor_dbm: null,
  networks: null,
  max_signal_dbm: null,
  avg_dbm: null,
  peak_dbm: null,
};
const NETWORK: Open<SurveyNetwork> = {
  ssid: null,
  name: null,
  width_mhz: null,
  offset_mhz: null,
  signal_dbm: null,
  noise_floor_dbm: null,
};
const MOVE: Open<Move> = {
  from: null,
  change_id: null,
  predicted_gain: null,
  realised_gain: null,
  outcome: null,
  from_mhz: null,
  to_mhz: null,
  note: null,
};
const GUARD: Open<LedgerGuard> = { mac: null };

/** `value` with `null` for every field of `open` it does not have. */
function written<T extends object>(open: Open<T>, value: T): T {
  const given = Object.entries(value).filter(([, field]) => field !== undefined);
  return { ...open, ...Object.fromEntries(given) } as T;
}

const both = <T, U>([first, second]: readonly [T, T], each: (value: T) => U): [U, U] => [each(first), each(second)];

const move = (value: Move): Move => written(MOVE, value);

const linkEnd = (value: LinkEnd): LinkEnd => written(END, value);

const scored = (value: Scored): Scored =>
  written(SCORED, {
    ...value,
    ends: value.ends && { master: written(FIGURES, value.ends.master), slave: written(FIGURES, value.ends.slave) },
  });

const evaluation = (value: Evaluation): Evaluation =>
  written(EVALUATION, {
    ...value,
    need: value.need && written(NEED, value.need),
    current: value.current && scored(value.current),
    candidates: value.candidates.map(scored),
  });

const survey = (value: Survey): Survey =>
  written(SURVEY, {
    ...value,
    rows: value.rows?.map((row) => written(ROW, row)),
    networks: value.networks?.map((network) => written(NETWORK, network)),
  });

const summary = (value: LinkSummary): LinkSummary =>
  written(SUMMARY, {
    ...value,
    master: written(BRIEF, value.master),
    slave: written(BRIEF, value.slave),
    last_evaluation: value.last_evaluation && written(EVALUATED, value.last_evaluation),
    last_move: value.last_move && move(value.last_move),
  });

const detail = (value: LinkDetail): LinkDetail =>
  written(DETAIL, {
    ...value,
    link: written(LINK, {
      ...value.link,
      ends: both(value.link.ends, linkEnd),
      pairing: written(PAIRING, value.link.pairing),
      policy: written(POLICY, value.link.policy),
    }),
    ends: both(value.ends, (status) =>
      written(END_STATUS, {
        ...status,
        end: linkEnd(status.end),
        radio: status.radio && written(RADIO, status.radio),
        peer: status.peer && written(PEER, status.peer),
      }),
    ),
    reach: both(value.reach, (reach) => written(REACH, reach)),
    evaluation: value.evaluation && evaluation(value.evaluation),
    proofs: value.proofs.map((proof) =>
      written(PROOF, {
        ...proof,
        peer: proof.peer && written(PROOF_PEER, proof.peer),
        measured: written(MEASURED, proof.measured),
      }),
    ),
    ladder: value.ladder.map((rung) => written(RUNG, rung)),
  });

const pageOf =
  <T>(each: (row: T) => T) =>
  ({ rows, next_cursor = null }: RadioPage<T>): RadioPage<T> => ({ rows: rows.map(each), next_cursor });

/** By method: the answer with `null` for whatever it has nothing for. */
const WRITTEN: Record<string, (answer: never) => unknown> = {
  'radio.status': (status: RadioStatusSummary) => written(STATUS, status),
  'radio.links': (page: RadioLinksPage) =>
    written(LINKS, {
      ...page,
      rows: page.rows.map(summary),
      not_point_to_point: page.not_point_to_point.map((sector) => written(SECTOR, sector)),
      unpaired: page.unpaired?.map((radio) => written(UNPAIRED, radio)),
    }),
  'radio.link.get': detail,
  'radio.evaluate': evaluation,
  'radio.surveys': pageOf(survey),
  'radio.history': pageOf(move),
  'changes.guards': (guards: LedgerGuard[]) => guards.map((guard) => written(GUARD, guard)),
};

/** The answer as a backend writes it that has every field, and `null` where it has nothing. */
export function withNulls(method: string, answer: unknown): unknown {
  return WRITTEN[method]?.(answer as never) ?? answer;
}

/** The answer as a backend writes it that leaves out what it has nothing for. */
export function withoutNulls(method: string, answer: unknown): unknown {
  return method in WRITTEN ? leftOut(answer) : answer;
}

function leftOut(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(leftOut);
  if (typeof value !== 'object' || value === null) return value;
  return Object.fromEntries(
    Object.entries(value)
      .filter(([, field]) => field !== null)
      .map(([key, field]) => [key, leftOut(field)]),
  );
}
