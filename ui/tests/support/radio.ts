/**
 * A backend for the radio screens, made of the contract alone.
 *
 * `nocturne-radio` is built at the same time as its screens, so these tests
 * answer the interface's calls themselves, in the shapes of
 * `docs/dev/spec-radio.md` ("RPC, events and settings"). Every object is typed
 * against `src/api/types`, so a field the contract does not have does not
 * compile. What this cannot show is that the engine answers the same: the
 * end-to-end test against a real one comes with K1b.
 *
 * None of the figures were read from a radio. They are chosen so that every
 * state the screens must tell apart is on screen at once.
 */

import type { Page, WebSocketRoute } from '@playwright/test';
import type { DeviceRow, Job, Radio, RadioPeer } from '../../src/api/types/core';
import type {
  AlertSummary,
  MetricName,
  MetricSeries,
  MonitorStatus,
  RadioDeviceCoverage,
  RadioStatus,
  RadioStatusPage,
  SeriesSummary,
} from '../../src/api/types/monitor';
import type {
  Channel,
  EndBrief,
  EndStatus,
  Evaluation,
  LedgerGuard,
  LinkDetail,
  LinkEnd,
  LinkSaveParams,
  LinkSummary,
  Move,
  NotPointToPoint,
  Proof,
  RadioLink,
  RadioLinksPage,
  RadioLinksParams,
  RadioPage,
  RadioRefreshParams,
  RadioSettings,
  RadioStatusSummary,
  Reach,
  Rung,
  Scored,
  Survey,
  UnpairedRadio,
} from '../../src/api/types/radio';
import type { Backend } from './backend';

/** A Friday evening, in the busy hours: every time below is counted from it. */
export const NOW = new Date(2026, 11, 18, 20, 17, 0).getTime();

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

/** An answer that is an error: `{ok: false, error: {code, message}}` on the wire. */
export class Refusal extends Error {
  constructor(
    readonly code: string,
    message: string,
  ) {
    super(message);
  }
}

export interface Call {
  method: string;
  params: Record<string, unknown>;
}

export function channel(control_mhz: number, width_mhz = 40, offset_mhz = 10): Channel {
  return { control_mhz, width_mhz, offset_mhz };
}

// ----------------------------------------------------------------- inventory

export function device(id: string, name: string, over: Partial<DeviceRow> = {}): DeviceRow {
  return {
    id,
    name,
    address: `10.20.0.${(id.length * 7) % 250}`,
    profile: 'mikrotik_routeros',
    transport: 'ssh',
    port: null,
    credential_id: null,
    jump_device_id: null,
    site: 'north ridge',
    role: 'edge',
    tags: [],
    notes: '',
    monitor: { enabled: true, interval_s: 60, icmp: true, snmp: false },
    lab: null,
    protected: false,
    created_at: NOW - 90 * DAY,
    updated_at: NOW - 9 * DAY,
    state: { device_id: id, reachable: true, rtt_ms: 3, last_seen: NOW - 20_000, last_checked: NOW - 20_000 },
    ...over,
  } as DeviceRow;
}

// --------------------------------------------------------------------- links

export interface EndSeed {
  name: string;
  /** Absent: this end is not in the inventory. */
  device_id?: string;
  interface?: string;
  mac: string;
  manageable?: LinkEnd['manageable'];
  site?: string;
  software?: string;
  stack?: string;
  radio?: Partial<Radio> | null;
  peer?: Partial<RadioPeer> | null;
  reach?: Partial<Reach>;
  read_at?: number | null;
  read_error?: string | null;
  not_available?: string[];
  unverified?: boolean;
}

export interface LinkSeed {
  id: string;
  master: EndSeed;
  slave: EndSeed;
  name?: string;
  state?: RadioLink['state'];
  held_by?: string[];
  control?: RadioLink['control'];
  confidence?: RadioLink['pairing']['confidence'];
  evaluation?: Evaluation;
  proofs?: Proof[];
  ladder?: Rung[];
  moves?: Move[];
  surveys?: Survey[];
  lab?: boolean;
  problems?: string[];
  policy?: Partial<RadioLink['policy']>;
  gaps?: string[];
}

/** The contract's four rungs: `null` for one that is done, else what it lacks. */
export function ladder(...missing: [string | null, string | null, string | null, string | null]): Rung[] {
  return missing.map((lacks, rung) => ({ rung, done: lacks === null, missing: lacks }));
}

function endStatus(role: 'master' | 'slave', seed: EndSeed, other: EndSeed): EndStatus {
  const known = seed.device_id !== undefined;
  const name = seed.interface ?? 'wlan1';
  return {
    end: {
      role,
      device_id: seed.device_id ?? null,
      interface: known ? name : null,
      mac: seed.mac,
      seen_as: seed.name,
      manageable: seed.manageable ?? (known ? 'yes' : 'not_in_inventory'),
      site: seed.site ?? (known ? 'north ridge' : null),
      stack: known ? (seed.stack ?? 'wireless') : null,
      software: seed.software ?? (known ? '7.16' : null),
    },
    radio:
      seed.radio === null || !known
        ? null
        : {
            interface: name,
            stack: seed.stack ?? 'wireless',
            role,
            mode: role === 'master' ? 'bridge' : 'station-bridge',
            mac: seed.mac,
            ssid: 'nr-backhaul',
            name: seed.name,
            protocol: '802.11',
            state: role === 'master' ? 'running-ap' : 'connected-to-ess',
            frequency_mhz: 5745,
            // A slave has no width of its own: the read says so by leaving it out.
            width_mhz: role === 'master' ? 40 : null,
            offset_mhz: role === 'master' ? 10 : null,
            configured_frequency: role === 'master' ? '5745' : null,
            configured_width: role === 'master' ? '20/40mhz-Ce' : null,
            scan_list: role === 'slave' ? 'default,5745,5795' : null,
            scan_numbers: role === 'slave' ? '5745,5795' : null,
            scan_opaque: role === 'slave' ? 'default' : null,
            country: 'germany',
            installation: 'outdoor',
            tx_power_dbm: 24,
            noise_floor_dbm: -104,
            peers: 1,
            auto_channel: false,
            managed_by: 'none',
            ...seed.radio,
          },
    peer:
      seed.peer === null || !known
        ? null
        : {
            interface: name,
            // The device writes the MAC its own way.
            peer_mac: other.mac.toUpperCase(),
            peer_name: other.name,
            signal_dbm: -58,
            signal_chains: '-61,-62',
            remote_signal_dbm: -60,
            snr_db: 44,
            tx_rate_bps: 270_000_000,
            rx_rate_bps: 243_000_000,
            tx_quality_pct: 91,
            rx_quality_pct: 88,
            quality_kind: 'ccq',
            uptime_s: 3 * 86_400 + 4 * 3_600,
            distance_m: 7_800,
            ...seed.peer,
          },
    read_at: seed.read_at === undefined ? (known ? NOW - 2 * MINUTE : null) : seed.read_at,
    peers_read_at: seed.read_at === undefined ? (known ? NOW - 2 * MINUTE : null) : seed.read_at,
    read_error: seed.read_error ?? null,
    not_available: seed.not_available ?? [],
    unverified: seed.unverified ?? known,
  };
}

function reach(seed: EndSeed): Reach {
  return {
    reach: seed.device_id ? 'direct' : 'unknown',
    via: null,
    evidence: seed.device_id ? [`${seed.name} is on the network Nocturne's own address is on.`] : [],
    not_seen: [],
    last_test: null,
    as_of: NOW - 2 * MINUTE,
    ...seed.reach,
  };
}

function controlOf(master: LinkEnd, slave: LinkEnd): RadioLink['control'] {
  if (master.manageable === 'yes') return slave.manageable === 'yes' ? 'both' : 'master_only';
  return slave.manageable === 'yes' ? 'slave_only' : 'none';
}

export interface StoredLink {
  detail: LinkDetail;
  summary: LinkSummary;
  moves: Move[];
  surveys: Survey[];
}

export function link({ slave: slaveSeed, ...rest }: LinkSeed): StoredLink {
  // A slave is on the frequency of its master: two radios on two are no link.
  const frequency_mhz = rest.master.radio?.frequency_mhz ?? 5745;
  const seed: LinkSeed = {
    ...rest,
    slave: slaveSeed.radio === null ? slaveSeed : { ...slaveSeed, radio: { frequency_mhz, ...slaveSeed.radio } },
  };
  const ends: LinkDetail['ends'] = [
    endStatus('master', seed.master, seed.slave),
    endStatus('slave', seed.slave, seed.master),
  ];
  const [master, slave] = ends;
  const ways: LinkDetail['reach'] = [reach(seed.master), reach(seed.slave)];
  const control = seed.control ?? controlOf(master.end, slave.end);
  const state = seed.state ?? 'observing';
  const confidence = seed.confidence ?? (seed.slave.device_id ? 'confirmed' : 'one_sided');
  const evaluation = seed.evaluation ?? null;
  const name = seed.name ?? `${seed.master.name} – ${seed.slave.name}`;
  const radio = master.radio ?? null;
  // What the real feature calls a radio in a sentence.
  const title = ({ device_id, interface: radioName = 'wlan1', name: called, mac }: EndSeed) =>
    device_id ? `${called} ${radioName}` : `${called} (${mac})`;
  const [here, there] = [title(seed.master), title(seed.slave)];

  const brief = (status: EndStatus, end: EndSeed, way: Reach): EndBrief => ({
    device_id: status.end.device_id,
    device_name: end.device_id ? end.name : null,
    interface: status.end.interface,
    mac: status.end.mac,
    seen_as: status.end.seen_as,
    manageable: status.end.manageable,
    reach: way.reach,
    // What an end does not say itself, the other one often reports.
    signal_dbm: status.peer?.signal_dbm ?? ends.find((other) => other !== status)?.peer?.remote_signal_dbm ?? null,
    snr_db: status.peer?.snr_db ?? null,
    quality_pct: status.peer?.quality_kind === 'ccq' ? (status.peer.tx_quality_pct ?? null) : null,
    read_at: status.read_at,
  });

  return {
    detail: {
      link: {
        id: seed.id,
        name,
        ends: [master.end, slave.end],
        pairing: {
          source: confidence === 'manual' ? 'manual' : 'auto',
          confidence,
          evidence:
            confidence === 'confirmed'
              ? [`${there} is the one station registered on ${here}`, `${there} says it is connected to ${here}`]
              : [
                  `${there} is the one station registered on ${here}`,
                  `${here} takes one station only`,
                  `seen from one end only: ${seed.slave.name} is known by its address alone`,
                ],
          seen_many_at: null,
          at: NOW - 40 * DAY,
        },
        control,
        sync_group: null,
        policy: { committed_down_bps: null, committed_up_bps: null, exclude_mhz: [], evaluate: true, ...seed.policy },
        state,
        held_by: seed.held_by ?? [],
        created_at: NOW - 40 * DAY,
        updated_at: NOW - 2 * MINUTE,
      },
      ends,
      reach: ways,
      evaluation,
      proofs: seed.proofs ?? [],
      ladder:
        seed.ladder ??
        ladder(
          null,
          'neither end has been surveyed',
          `the revert has not been tested on ${here}`,
          `the revert has to be tested on ${here} first`,
        ),
      gaps: seed.gaps ?? [],
    },
    summary: {
      id: seed.id,
      name,
      control,
      state,
      held_by: seed.held_by ?? [],
      master: brief(master, seed.master, ways[0]),
      slave: brief(slave, seed.slave, ways[1]),
      channel:
        radio?.frequency_mhz != null && radio.width_mhz != null && radio.offset_mhz != null
          ? channel(radio.frequency_mhz, radio.width_mhz, radio.offset_mhz)
          : null,
      frequency_mhz: radio?.frequency_mhz ?? slave.radio?.frequency_mhz ?? null,
      one_sided: confidence === 'one_sided',
      in_probation: state === 'probation',
      last_evaluation: evaluation && {
        at: evaluation.at,
        ok: evaluation.ok,
        decision: evaluation.decision,
        best: evaluation.best,
        gain: evaluation.gain,
        one_sided: evaluation.basis.one_sided,
        assumed: evaluation.basis.assumed.length > 0,
        trial: evaluation.trial,
        unverified: evaluation.basis.unverified.length > 0,
      },
      problems: seed.problems ?? [],
      last_move: (seed.moves ?? [])[0] ?? null,
      unverified: ends.some((end) => end.unverified),
      lab: seed.lab ?? false,
    },
    moves: seed.moves ?? [],
    surveys: seed.surveys ?? [],
  };
}

// -------------------------------------------------------------- the evidence

export function survey(id: string, linkId: string, over: Partial<Survey> = {}): Survey {
  return {
    id,
    link_id: linkId,
    device_id: 'd-tower-a',
    interface: 'wlan1',
    end: 'master',
    change_id: `ch-${id}`,
    survey: 'scan',
    measures: 'networks',
    started_at: NOW - 22 * HOUR,
    finished_at: NOW - 22 * HOUR + 14_000,
    outage_s: 14,
    covered: { known: true, control_mhz: [5745, 5765, 5785, 5795] },
    networks: [
      { address: '02:11:22:33:44:01', ssid: 'Harbour WISP 3', name: 'hw-sector-3', control_mhz: 5745, width_mhz: 20, offset_mhz: 0, signal_dbm: -78, noise_floor_dbm: null, own: false },
      // Names are chosen by strangers: this one turns the text after it around.
      { address: '02:11:22:33:44:02', ssid: 'free\u202ewifi', name: null, control_mhz: 5765, width_mhz: 40, offset_mhz: 10, signal_dbm: -66, noise_floor_dbm: null, own: false },
      { address: '02:11:22:33:44:03', ssid: 'nr-sector', name: 'SECTOR-1', control_mhz: 5765, width_mhz: 20, offset_mhz: 0, signal_dbm: -52, noise_floor_dbm: null, own: true },
    ],
    rows: [],
    removed: ['48:8f:5a:00:00:02'],
    ok: true,
    error: null,
    unverified: true,
    noise_floor_dbm: -104,
    working: channel(5745),
    ...over,
  };
}

/** The figures a channel is scored with, for a link whose slave nobody surveyed. */
export function scored(control_mhz: number, over: Partial<Scored> = {}): Scored {
  const end = { signal_dbm: -58, quiet_snr_db: 41, busy_snr_db: 32, busy: 0.2, rate_bps: 112_000_000 };
  return {
    channel: channel(control_mhz),
    radar: 'not_radar',
    down_bps: 112_000_000,
    up_bps: 90_000_000,
    q: 0.93,
    harm: 0,
    a: 0.93,
    k_dfs: 1,
    detections: 0,
    gain: 0.22,
    required: 0.2,
    evidence: { master: 'nothing_decoded', slave: 'no_better_than_now' },
    ends: { master: end, slave: { ...end, signal_dbm: null } },
    not_a_target: [],
    slave_unseen: false,
    master_unseen: false,
    assumed: ['occupancy at the master', 'the slave end is no better than now'],
    rank: 1,
    scan_cannot_tell: [],
    ...over,
  };
}

/**
 * What the engine answers for the usual link: only the master can be
 * surveyed, and its survey decodes networks. A trial, in the engine's own
 * words (`nocturne-rf`, `score/decide.rs`).
 */
export function evaluation(linkId: string, over: Partial<Evaluation> = {}): Evaluation {
  return {
    id: `ev-${linkId}`,
    link_id: linkId,
    at: NOW - 8 * HOUR,
    ok: true,
    error: null,
    input: {},
    input_hash: 'f'.repeat(64),
    basis: {
      ends: { master: 'observed', slave: 'blind' },
      one_sided: true,
      surveys: [
        { end: 'master', survey_id: 'sv-1', at: NOW - 22 * HOUR, hours: 'busy', measures: 'networks', coverage_known: true, unverified: true },
      ],
      passive: { window_days: 7, busy_hour_days: 6, samples: 1_904, from: 'monitor' },
      assumed: ['occupancy at the master', 'the slave end is no better than now'],
      not_available: [],
      constants: { headroom: 1.5 },
      unverified: ['the reads of a wireless master', 'the survey of a wireless radio'],
    },
    need: {
      down_bps: 120_000_000,
      up_bps: 18_000_000,
      source: 'traffic',
      ref_bps: 300_000_000,
      airtime: { down: 0.87, up: 0.13, from: 'traffic' },
    },
    achieved: 0.71,
    current: scored(5745, {
      down_bps: 85_000_000,
      up_bps: 80_000_000,
      q: 0.6,
      a: 0.6,
      gain: null,
      required: 0.1,
      evidence: { master: 'heard', slave: 'no_better_than_now' },
      rank: 2,
    }),
    candidates: [scored(5785)],
    not_scored: [{ channel: channel(5500), reason: 'never surveyed at the master' }],
    decision: 'proposal',
    why: '5795/40 would gain 0.220 over 0.710',
    best: channel(5785),
    base: 0.71,
    gain: 0.22,
    required: 0.2,
    trial: true,
    held_by: [
      'row 2 (measured): 5755/40 at the master: as if every network heard were always transmitting; 5755/40 at the slave: assumed no better than now; 5795/40 at the master: not ruled out; 5795/40 at the slave: assumed no better than now',
      'row 3 (both ends seen): no survey at the slave',
      'row 5 (persistence): surveys of 5795/40 that qualified on 1 day at the master and 0 different days at the slave within the last 5 days, where 3 different days are needed at each end, one of them taken in the busy hours; none at the slave was',
    ],
    findings: [],
    ...over,
  };
}

/**
 * The same link where the slave's list lacks the better channel. That is no
 * possible target then, so nothing is proposed: the engine says to stay, and
 * names what the list costs as a finding.
 */
export function unprepared(linkId: string, over: Partial<Evaluation> = {}): Evaluation {
  return evaluation(linkId, {
    candidates: [
      scored(5785, { not_a_target: ['the slave does not look on 5785: prepare it first'], rank: null }),
      scored(5500, {
        radar: 'radar',
        a: 0.81,
        gain: 0.1,
        not_a_target: ['radar channel at the master', 'the slave does not look on 5500: prepare it first'],
        rank: null,
      }),
    ],
    decision: 'stay',
    why: 'no channel but the present one is a possible target',
    best: null,
    gain: null,
    required: null,
    trial: false,
    held_by: [],
    findings: [
      {
        kind: 'slave_cannot_follow',
        text: '5795/40 would gain 0.220, and the slave does not look on 5785: prepare the slave first',
      },
    ],
    ...over,
  });
}

export function proof(id: string, over: Partial<Proof> = {}): Proof {
  return {
    id,
    kind: 'guard',
    device_id: 'd-tower-a',
    interface: 'wlan1',
    role: 'master',
    software: '7.16',
    peer: { device_id: 'd-tower-b', mac: '48:8f:5a:00:00:02', software: '7.16' },
    reach: 'direct',
    account: 'nocturne',
    lines_hash: 'a'.repeat(64),
    stages: { frame: true, real_line: true },
    real_line_from: null,
    measured: { fired_after_s: 61, blinked: true },
    change_id: `ch-${id}`,
    at: NOW - 6 * DAY,
    valid: true,
    invalid_because: null,
    ...over,
  };
}

// --------------------------------------------------------------------- world

/** The link most tests look at: both ends managed, the slave across the link itself. */
export function towerLink(): StoredLink {
  return link({
    id: 'rl-tower',
    state: 'proposal',
    master: {
      name: 'TOWER-A',
      device_id: 'd-tower-a',
      mac: '48:8f:5a:00:00:01',
      reach: {
        evidence: [
          'TOWER-A was last reached at 10.20.0.2, and Nocturne’s own address is on that network',
          'the way does not cross a radio Nocturne has read',
        ],
        not_seen: ['ROUTER-7 has no command line: whether it bridges two radios is not known'],
      },
    },
    slave: {
      name: 'TOWER-B',
      device_id: 'd-tower-b',
      mac: '48:8f:5a:00:00:02',
      site: 'old mill',
      radio: { scan_list: 'default,5745,5785,5795', scan_numbers: '5745,5785,5795' },
      peer: { signal_dbm: -61, signal_chains: '-64,-65', remote_signal_dbm: -58, snr_db: 41, tx_quality_pct: 84, rx_quality_pct: 90, tx_rate_bps: 243_000_000, rx_rate_bps: 270_000_000 },
      reach: {
        reach: 'through_link',
        via: 'TOWER-A – TOWER-B',
        evidence: ['the MAC of TOWER-B is learned on wlan1 of TOWER-A, which is this link'],
      },
    },
    evaluation: evaluation('rl-tower'),
    proofs: [
      proof('pr-1', { device_id: 'd-tower-b', role: 'slave', reach: 'through_link' }),
      proof('pr-2', {
        software: '7.15.3',
        at: NOW - 30 * DAY,
        valid: false,
        invalid_because: 'the software of TOWER-A is 7.16 now, and it was tested on 7.15.3',
      }),
      proof('pr-3', { kind: 'survey', at: NOW - 22 * HOUR, measured: { outage_s: 14 } }),
    ],
    ladder: ladder(
      null,
      null,
      'the revert test on TOWER-A wlan1 no longer counts: the software of TOWER-A is 7.16 now, and it was tested on 7.15.3',
      'the revert has to be tested on TOWER-A wlan1 first',
    ),
    moves: [
      { at: NOW - 13 * HOUR, from: channel(5795), to: channel(5745), by: 'outside', change_id: null, note: 'its configuration changed, and not through Nocturne', from_mhz: 5795, to_mhz: 5745 },
      { at: NOW - 9 * DAY, from: channel(5745), to: channel(5795), by: 'person', change_id: 'ch-77', note: 'a channel change approved in Nocturne: Move TOWER-A to 5805/40', predicted_gain: 0.18, realised_gain: 0.11, outcome: 'held up over 48 hours', from_mhz: 5745, to_mhz: 5795 },
      { at: NOW - 40 * DAY, from: null, to: channel(5745), by: 'unknown', note: "the first read that shows this link's channel", from_mhz: null, to_mhz: 5745 },
    ],
    surveys: [
      survey('sv-1', 'rl-tower'),
      survey('sv-2', 'rl-tower', {
        started_at: NOW - 3 * DAY - 17 * HOUR,
        finished_at: NOW - 3 * DAY - 17 * HOUR,
        ok: false,
        error: 'TOWER-A did not answer inside the time the scan was given',
        outage_s: null,
        covered: { known: false, control_mhz: [] },
        networks: [],
      }),
    ],
  });
}

/** As `nocturne-radio` says it. */
export const SEEN_WITH_MORE =
  'MAST-2 has been seen with more than one station since this link was last accepted: a small sector with one station awake looks like a link, so save the link if it is one';

export function smallWorld(): StoredLink[] {
  return [
    towerLink(),
    link({
      id: 'rl-barn',
      name: 'GATE-N wlan1 – barn-cpe',
      master: { name: 'GATE-N', device_id: 'd-gate', mac: '48:8f:5a:00:00:03', site: 'gate north' },
      slave: { name: 'barn-cpe', mac: '48:8f:5a:00:00:04' },
      moves: [{ at: NOW - 12 * DAY, from: null, to: channel(5745), by: 'unknown', note: "the first read that shows this link's channel", to_mhz: 5745 }],
    }),
    link({
      id: 'rl-school',
      state: 'held',
      held_by: ['MAST-2 chooses its own channel, so Nocturne watches this link and does not move it.'],
      master: {
        name: 'MAST-2',
        device_id: 'd-mast2',
        mac: '48:8f:5a:00:00:05',
        site: 'school',
        radio: { auto_channel: true, configured_frequency: 'auto', frequency_mhz: 5500 },
        peer: { signal_dbm: -79, snr_db: 17, tx_quality_pct: 41, rx_quality_pct: 38 },
        reach: { reach: 'behind_link', via: 'TOWER-A – TOWER-B' },
      },
      slave: {
        name: 'SCHOOL-ROOF',
        device_id: 'd-school',
        mac: '48:8f:5a:00:00:06',
        site: 'school',
        manageable: 'unreachable',
        read_at: NOW - 5 * HOUR,
        read_error: 'the session to SCHOOL-ROOF timed out after 10 s',
        reach: { reach: 'unknown', not_seen: ['no device has learned the MAC of SCHOOL-ROOF'] },
      },
      problems: ['SCHOOL-ROOF does not answer', 'the last read of SCHOOL-ROOF did not work: the session to SCHOOL-ROOF timed out after 10 s'],
      moves: [{ at: NOW - 3 * HOUR, from: channel(5560), to: channel(5500), by: 'device', from_mhz: 5560, to_mhz: 5500, note: "the radio's configuration did not change" }],
    }),
    link({
      id: 'rl-depot',
      // A device with two radios is called by the one this link is on.
      name: 'HQ-ROOF wlan1 – DEPOT wlan1',
      state: 'settled',
      master: { name: 'HQ-ROOF', device_id: 'd-hq', mac: '48:8f:5a:00:00:07', site: 'headquarters', unverified: false },
      slave: { name: 'DEPOT', device_id: 'd-depot', mac: '48:8f:5a:00:00:08', site: 'depot', unverified: false },
      evaluation: evaluation('rl-depot', {
        decision: 'stay',
        why: 'the link has what it needs: it achieves 0.980 of its need in its busy hours',
        candidates: [scored(5805, { gain: 0.02, required: 0.1 })],
        best: channel(5805),
        gain: 0.02,
        required: 0.1,
        achieved: 0.98,
        trial: false,
        held_by: [],
        findings: [],
        basis: {
          ...evaluation('rl-depot').basis,
          ends: { master: 'observed', slave: 'observed' },
          one_sided: false,
          surveys: [
            { end: 'master', survey_id: 'sv-3', at: NOW - 22 * HOUR, hours: 'busy', measures: 'networks', coverage_known: true, unverified: false },
            { end: 'slave', survey_id: 'sv-4', at: NOW - 21 * HOUR, hours: 'busy', measures: 'networks', coverage_known: true, unverified: false },
          ],
          assumed: [],
          unverified: [],
        },
      }),
      surveys: [
        survey('sv-3', 'rl-depot', { device_id: 'd-hq', removed: ['48:8f:5a:00:00:08'], unverified: false }),
        survey('sv-4', 'rl-depot', { device_id: 'd-depot', end: 'slave', started_at: NOW - 21 * HOUR, finished_at: NOW - 21 * HOUR + 16_000, outage_s: 16, removed: ['48:8f:5a:00:00:07'], unverified: false }),
      ],
      // Moved here once already, so every step was passed on the way.
      proofs: [
        proof('pr-4', { device_id: 'd-hq', at: NOW - 8 * DAY }),
        proof('pr-5', { kind: 'retune', device_id: 'd-hq', measured: { follow_s: 9, management_return_s: 6 } }),
        proof('pr-6', { kind: 'survey', device_id: 'd-hq', at: NOW - 22 * HOUR, measured: { outage_s: 14 } }),
        proof('pr-7', { kind: 'survey', device_id: 'd-depot', role: 'slave', at: NOW - 21 * HOUR, measured: { outage_s: 16 } }),
      ],
      ladder: ladder(null, null, null, null),
      moves: [{ at: NOW - 6 * DAY, from: channel(5180), to: channel(5745), by: 'person', change_id: 'ch-61', predicted_gain: 0.31, realised_gain: 0.29, outcome: 'held up over 48 hours', to_mhz: 5745 }],
    }),
    link({
      id: 'rl-lab',
      lab: true,
      state: 'executing',
      master: { name: 'lab-w1', device_id: 'd-lab1', mac: '02:00:00:00:00:01', site: '', unverified: false },
      slave: { name: 'lab-w2', device_id: 'd-lab2', mac: '02:00:00:00:00:02', site: '', unverified: false },
      moves: [],
    }),
  ];
}

export function inventory(): DeviceRow[] {
  const lab = { lab_id: 'lab-1', node: 'w1' };
  return [
    device('d-tower-a', 'TOWER-A'),
    device('d-tower-b', 'TOWER-B', { site: 'old mill' }),
    device('d-gate', 'GATE-N', { site: 'gate north' }),
    device('d-mast2', 'MAST-2', { site: 'school' }),
    device('d-school', 'SCHOOL-ROOF', { site: 'school' }),
    device('d-hq', 'HQ-ROOF', { site: 'headquarters' }),
    device('d-depot', 'DEPOT', { site: 'depot' }),
    device('d-sector', 'SECTOR-1'),
    device('d-core', 'CORE-SW1', { site: 'headquarters', profile: 'cisco_ios' }),
    device('d-far', 'FAR-HILL', { site: 'far hill' }),
    device('d-lab1', 'lab-w1', { site: '', lab, transport: 'sim' }),
    device('d-lab2', 'lab-w2', { site: '', lab: { ...lab, node: 'w2' }, transport: 'sim' }),
  ];
}

export function covered(): RadioDeviceCoverage[] {
  const at = NOW - 2 * MINUTE;
  const row = (device_id: string, state: RadioDeviceCoverage['state'], over: Partial<RadioDeviceCoverage> = {}): RadioDeviceCoverage => ({
    device_id,
    state,
    at,
    unverified: state === 'ok',
    error: null,
    ...over,
  });
  return [
    row('d-tower-a', 'ok'),
    row('d-tower-b', 'ok'),
    row('d-gate', 'ok'),
    row('d-mast2', 'ok'),
    row('d-hq', 'ok'),
    row('d-depot', 'ok'),
    row('d-sector', 'ok'),
    row('d-school', 'failed', { at: NOW - 3 * MINUTE, error: 'the session to SCHOOL-ROOF timed out after 10 s' }),
    row('d-core', 'unsupported', { at: null }),
    row('d-far', 'never', { at: null }),
    row('d-lab1', 'held'),
    row('d-lab2', 'held'),
  ];
}

/** Every method of the contract; a test takes some away to stand for a build without them. */
export const RADIO_METHODS = [
  'radio.status',
  'radio.links',
  'radio.link.get',
  'radio.link.save',
  'radio.link.delete',
  'radio.links.refresh',
  'radio.evaluate',
  'radio.evaluations',
  'radio.surveys',
  'radio.survey.request',
  'radio.retune.propose',
  'radio.prepare.propose',
  'radio.drill.propose',
  'radio.guard.remove.propose',
  'radio.history',
] as const;

const OTHER_METHODS = [
  'app.methods',
  'monitor.status',
  'monitor.radio',
  'alerts.summary',
  'alerts.list',
  'devices.list',
  'devices.get',
  'jobs.get',
  'metrics.series',
  'metrics.query_many',
  'settings.get',
  'profiles.list',
  'changes.guards',
  'changes.reach',
  'changes.get',
  'changes.list',
];

/** What the radio pages read of a device type. */
const deviceType = (id: string, collects: readonly string[]) => ({ id, name: id, collects });

/** Busy in the evening: 0 at midday, 1 at about nine. */
const evening = (hour: number) => Math.max(0, Math.sin((hour - 14) / 3));

/** What each end records of its peer at an hour of the day; `side` 1 is the slave. */
const PER_PEER: Partial<Record<MetricName, (hour: number, side: number) => number>> = {
  'radio.signal_dbm': (hour, side) => -58 - 3 * side - Math.round(2 * Math.sin(hour / 5)),
  'radio.remote_signal_dbm': (hour, side) => -61 + 3 * side - Math.round(2 * Math.sin(hour / 5)),
  'radio.snr_db': (hour, side) => 44 - 5 * side - Math.round(5 * evening(hour)),
  'radio.quality_tx_pct': (hour, side) => 91 - 7 * side - Math.round(22 * evening(hour)),
  'radio.quality_rx_pct': (hour, side) => 84 + 7 * side - Math.round(22 * evening(hour)),
  'radio.tx_rate_bps': (hour, side) => (evening(hour) > 0.6 ? 180_000_000 : 270_000_000) - side * 27_000_000,
  'radio.rx_rate_bps': (hour, side) => (evening(hour) > 0.6 ? 153_000_000 : 243_000_000) + side * 27_000_000,
};

/** An access point with one station that Nocturne does not know. */
function loneMaster(): RadioStatus {
  return {
    device_id: 'd-depot',
    interface: 'wlan2',
    stack: 'wireless',
    role: 'master',
    state: 'running-ap',
    frequency_mhz: 2437,
    width_mhz: 20,
    noise_dbm: -103,
    peers: [
      {
        peer_mac: '4C:5E:0C:00:07:01',
        peer_name: 'guard-hut',
        signal_dbm: -66,
        remote_signal_dbm: null,
        snr_db: 37,
        quality_tx_pct: 88,
        quality_rx_pct: 85,
        tx_rate_bps: 72_000_000,
        rx_rate_bps: 65_000_000,
        retry_pct: null,
        uptime_s: 86_400,
      },
    ],
    not_available: ['remote_signal_dbm'],
    at: NOW - 2 * MINUTE,
    unverified: true,
  };
}

export class RadioWorld {
  links: StoredLink[] = smallWorld();
  devices: DeviceRow[] = inventory();
  coverage: RadioDeviceCoverage[] = covered();
  sectors: NotPointToPoint[] = [
    { device_id: 'd-sector', device_name: 'SECTOR-1', interface: 'wlan2', peers: 23 },
    { device_id: 'd-gate', device_name: 'GATE-N', interface: 'wlan2', peers: 4 },
  ];
  unpaired: UnpairedRadio[] = [
    { device_id: 'd-hq', device_name: 'HQ-ROOF', interface: 'wlan2', role: 'other', why: "it is in a mode (sniffer) that is neither a master's nor a slave's" },
    { device_id: 'd-depot', device_name: 'DEPOT', interface: 'wlan2', role: 'master', why: 'one station, and nothing says that this access point serves only one: save the link by hand if guard-hut (4c:5e:0c:00:07:01) is its other end' },
  ];
  /** Radios that were read and are no end of a link, for `monitor.radio`. */
  lone: RadioStatus[] = [loneMaster()];
  gaps: string[] = [];
  status: Partial<RadioStatusSummary> = {
    unverified: ['the reads of a wireless master', 'the reads of a wireless slave', 'the revert of a wireless radio'],
  };
  ledger: LedgerGuard[] = [];
  /** Whether one of the device types can read a radio. */
  typesRead = true;
  settings: RadioSettings = { enabled: true, evaluate_at: '12:00', pair_after_reads: 3 };
  methods: Set<string> = new Set([...OTHER_METHODS, ...RADIO_METHODS]);
  /** Hours of the week, counted back from now, in which this device was not read. */
  notRead: Record<string, (hoursAgo: number) => boolean> = {
    'd-tower-a': (hours) => hours >= 50 && hours < 57,
    'd-tower-b': (hours) => (hours >= 50 && hours < 57) || (hours >= 100 && hours < 126),
  };
  /** Answers for one method, before anything else is tried. */
  overrides: Record<string, (params: Record<string, unknown>) => unknown> = {};
  /** The job of the latest `radio.links.refresh`. It runs until a test ends it, and says so with `jobs.changed`. */
  reading: Job | null = null;
  readonly calls: Call[] = [];
  /** Methods the interface asked for that this backend does not have. */
  readonly unknown = new Set<string>();

  private readonly sockets = new Set<WebSocketRoute>();

  /** Puts this world in front of the page. Call it before `openApp`. */
  async serve(page: Page): Promise<Backend> {
    await page.clock.setFixedTime(NOW);
    await page.route('**/api/rpc', async (route) => {
      const { method, params } = route.request().postDataJSON() as { method: string; params?: Record<string, unknown> };
      let body: unknown;
      try {
        body = { ok: true, result: await this.reply(method, params) };
      } catch (error) {
        if (!(error instanceof Refusal)) throw error;
        body = { ok: false, error: { code: error.code, message: error.message } };
      }
      await route.fulfill({ json: body });
    });
    await page.routeWebSocket('**/api/events*', (socket) => {
      this.sockets.add(socket);
      socket.onClose(() => this.sockets.delete(socket));
    });
    const url = `http://127.0.0.1:${process.env.NOCTURNE_UI_PORT ?? 5273}`;
    return { url, token: 'not-a-real-token', dataDir: '', log: () => '', stop: () => Promise.resolve() };
  }

  /** One call answered, or refused by throwing a `Refusal`: over HTTP for a browser, directly for a unit test. */
  async reply(method: string, params: Record<string, unknown> = {}): Promise<unknown> {
    const call: Call = { method, params };
    this.calls.push(call);
    return this.answer(call);
  }

  /** Publishes an event, as the engine would. */
  emit(topic: string, payload: unknown): void {
    for (const socket of this.sockets) socket.send(JSON.stringify({ topic, payload, at: NOW }));
  }

  /** The params of every call of one method, in order. */
  asked(method: string): Record<string, unknown>[] {
    return this.calls.filter((call) => call.method === method).map((call) => call.params);
  }

  find(id: unknown): StoredLink {
    const found = this.links.find((entry) => entry.detail.link.id === id);
    if (!found) throw new Refusal('not_found', `there is no radio link ${String(id)}`);
    return found;
  }

  private answer({ method, params }: Call): unknown {
    const override = this.overrides[method];
    if (override) return override(params);
    if (!this.methods.has(method)) {
      this.unknown.add(method);
      throw new Refusal('unknown_method', `there is no method named ${method}`);
    }
    switch (method) {
      case 'app.methods':
        return [...this.methods].sort();
      case 'devices.list':
        return this.devices;
      case 'devices.get': {
        const found = this.devices.find((entry) => entry.id === params['id']);
        if (!found) throw new Refusal('not_found', 'there is no such device');
        return found;
      }
      case 'monitor.status':
        return {
          enabled: true,
          devices_monitored: this.devices.length,
          polls_per_min: 12,
          last_cycle_ms: 840,
          ping_method: 'icmp_datagram',
          checks: { total: 0, up: 0, warning: 0, down: 0, unknown: 0, cannot_run: 0, disabled: 0 },
          problems: [],
        } satisfies MonitorStatus;
      case 'monitor.radio':
        return this.monitorRadio(params);
      case 'alerts.summary':
        return { open: 0, by_severity: {}, newest: null, on_screens: { firing: 0, worst: null } } satisfies AlertSummary;
      case 'alerts.list':
      case 'changes.list':
        return [];
      case 'changes.get':
        throw new Refusal('not_found', 'there is no such change');
      case 'changes.guards':
        return this.ledger;
      case 'settings.get':
        return params['section'] === 'radio' ? this.settings : {};
      case 'profiles.list':
        return { profiles: this.typesRead ? [deviceType('cisco_ios', ['interfaces']), deviceType('my_radio', ['radio', 'radio_peers'])] : [deviceType('cisco_ios', ['interfaces'])], problems: [] };
      case 'metrics.series':
        return this.series(String(params['device_id']));
      case 'metrics.query_many':
        return this.samples(params as never);
      case 'radio.status':
        return this.summary();
      case 'radio.links':
        return this.page(params as RadioLinksParams);
      case 'radio.link.get':
        return this.find(params['id']).detail;
      case 'radio.surveys':
        return this.surveys(params);
      case 'radio.history': {
        const { moves } = this.find(params['link_id']);
        const from = Number(params['cursor'] ?? 0);
        const until = from + Number(params['limit'] ?? 50);
        return { rows: moves.slice(from, until), next_cursor: until < moves.length ? String(until) : null } satisfies RadioPage<Move>;
      }
      case 'radio.evaluate': {
        const { detail } = this.find(params['link_id']);
        detail.evaluation = { ...evaluation(detail.link.id), ...detail.evaluation, at: NOW };
        return detail.evaluation;
      }
      case 'radio.link.save':
        return this.save(params as LinkSaveParams);
      case 'radio.link.delete':
        this.links = this.links.filter((entry) => entry !== this.find(params['id']));
        return null;
      case 'radio.links.refresh': {
        const asked =
          (params as RadioRefreshParams).device_ids ??
          this.coverage.filter(({ state }) => state !== 'unsupported').map(({ device_id }) => device_id);
        this.reading = {
          id: `job-${this.asked(method).length}`,
          kind: 'radio.refresh',
          title: 'Read the radios',
          state: 'running',
          origin: 'user',
          device_ids: asked,
          done: 0,
          total: asked.length,
          message: '',
          started_at: NOW,
          log: [],
          log_dropped: 0,
        };
        return { job_id: this.reading.id };
      }
      case 'jobs.get':
        if (params['id'] !== this.reading?.id) throw new Refusal('not_found', 'there is no such job');
        return this.reading;
      default:
        // The five requests: each makes a change and starts planning it.
        return { change_id: 'ch-new', job_id: 'job-2' };
    }
  }

  private summary(): RadioStatusSummary {
    const inState = (state: RadioLink['state']) => this.links.filter((entry) => entry.summary.state === state).length;
    return {
      links: this.links.length,
      proposals: inState('proposal'),
      held: inState('held'),
      in_probation: inState('probation'),
      planned: [],
      refused: [],
      unverified: [],
      ...this.status,
    };
  }

  private page({ site, control, state, problem_only, device_id, limit = 100, cursor }: RadioLinksParams): RadioLinksPage {
    const sites = new Map(this.devices.map((entry) => [entry.id, entry.site]));
    const rows = this.links
      .map((entry) => entry.summary)
      .filter((row) => !control || row.control === control)
      .filter((row) => !state || row.state === state)
      .filter((row) => !problem_only || row.state === 'held' || (row.problems ?? []).length > 0)
      .filter((row) => !device_id || [row.master.device_id, row.slave.device_id].includes(device_id))
      .filter((row) => !site || [row.master, row.slave].some((end) => end.device_id != null && sites.get(end.device_id) === site));
    const from = cursor ? Number(cursor) : 0;
    return {
      rows: rows.slice(from, from + limit),
      next_cursor: from + limit < rows.length ? String(from + limit) : null,
      not_point_to_point: this.sectors,
      unpaired: this.unpaired,
      gaps: this.gaps,
      coverage: { devices: this.coverage },
    };
  }

  private surveys(params: Record<string, unknown>): RadioPage<Survey> {
    const all = this.links.flatMap((entry) => entry.surveys);
    if (params['id']) return { rows: all.filter((entry) => entry.id === params['id']), next_cursor: null };
    return {
      // As the contract says: rows and networks only when one was asked for by id.
      rows: all.filter((entry) => entry.link_id === params['link_id']).map(({ rows: _rows, networks: _networks, ...rest }) => rest),
      next_cursor: null,
    };
  }

  private save({ id, name, ends, sync_group, policy }: LinkSaveParams): RadioLink {
    if (id) {
      const { detail, summary } = this.find(id);
      const [master, slave] = [summary.master, summary.slave].map((end) => end.device_name ?? end.seen_as ?? end.mac);
      const saved: RadioLink = {
        ...detail.link,
        // An empty name takes a given one away.
        ...(name === undefined ? {} : { name: name || `${master} – ${slave}` }),
        ...(sync_group === undefined ? {} : { sync_group }),
        ...(policy === undefined ? {} : { policy }),
        // Whoever saves a link has looked at it: what was seen of its master until now is answered.
        held_by: detail.link.held_by.filter((reason) => reason !== SEEN_WITH_MORE),
      };
      if (saved.state === 'held' && saved.held_by.length === 0) saved.state = 'observing';
      detail.link = saved;
      Object.assign(summary, { name: saved.name, state: saved.state, held_by: saved.held_by });
      return saved;
    }
    if (!ends) throw new Refusal('invalid', 'a new link needs its two ends');
    const nameOf = (end: (typeof ends)[number]) =>
      this.devices.find((entry) => entry.id === end.device_id)?.name ?? end.seen_as ?? end.mac ?? '?';
    const made = link({
      id: 'rl-made',
      name: name ?? `${nameOf(ends[0])} – ${nameOf(ends[1])}`,
      confidence: 'manual',
      master: { name: nameOf(ends[0]), device_id: ends[0].device_id, interface: ends[0].interface, mac: ends[0].mac ?? '48:8f:5a:00:01:01' },
      slave: { name: nameOf(ends[1]), device_id: ends[1].device_id, interface: ends[1].interface, mac: ends[1].mac ?? '48:8f:5a:00:01:02' },
    });
    this.links.push(made);
    return made.detail.link;
  }

  private monitorRadio(params: Record<string, unknown>): RadioStatusPage {
    const ofLinks = this.links
      .flatMap((entry) => entry.detail.ends)
      .filter(({ end, radio }) => radio && end.device_id === params['device_id'])
      .map(({ end, radio, read_at }): RadioStatus => ({
        device_id: end.device_id ?? '',
        interface: radio?.interface ?? '',
        stack: radio?.stack ?? '',
        role: radio?.role ?? '',
        state: radio?.state ?? null,
        frequency_mhz: radio?.frequency_mhz ?? null,
        width_mhz: radio?.width_mhz ?? null,
        noise_dbm: radio?.noise_floor_dbm ?? null,
        peers: [],
        not_available: [],
        at: read_at ?? NOW,
        unverified: true,
      }));
    const rows = [...ofLinks, ...this.lone.filter((radio) => radio.device_id === params['device_id'])];
    return { rows, next_cursor: null, coverage: { devices: this.coverage } };
  }

  private series(deviceId: string): SeriesSummary[] {
    return this.links
      .flatMap((entry) => entry.detail.ends)
      .filter(({ end, radio }) => radio && end.device_id === deviceId)
      .flatMap(({ radio, peer, not_available }) => {
        const own = radio?.interface ?? '';
        const latest: [number, number] = [NOW - 2 * MINUTE, 0];
        const ofRadio = ['radio.freq_mhz', 'radio.width_mhz', 'radio.noise_dbm', 'radio.peers'].map((metric) => ({ metric, instance: own, latest }));
        if (!peer) return ofRadio;
        // The store writes the MAC in lower case; the peer row has it as the device does.
        const instance = `${own}|${peer.peer_mac.toLowerCase()}`;
        const kept = Object.keys(PER_PEER).filter((metric) => !not_available.some((name) => metric.startsWith(`radio.${name}`)));
        return [...ofRadio, ...kept.map((metric) => ({ metric, instance, latest }))];
      });
  }

  private samples({
    series,
    since,
    until,
    step_s,
  }: {
    series: { device_id: string; metric: MetricName; instance: string }[];
    since: number;
    until?: number;
    step_s: number;
  }): MetricSeries[] {
    // Radios are read every five minutes; the store then averages over the bucket.
    const step = Math.max(step_s, 300) * 1000;
    return series.map(({ device_id, metric, instance }) => {
      const stored = this.links.find((entry) => entry.detail.ends.some(({ end }) => end.device_id === device_id));
      const side = stored?.detail.ends.findIndex(({ end }) => end.device_id === device_id) ?? 0;
      const status = stored?.detail.ends[side];
      const points: [number, number][] = [];
      for (let at = Math.ceil(since / step) * step; at <= (until ?? NOW); at += step) {
        if (this.notRead[device_id]?.((NOW - at) / HOUR)) continue;
        if (status?.read_error && at > (status.read_at ?? 0)) continue;
        const value =
          metric === 'radio.freq_mhz'
            ? frequencyAt(stored, at)
            : metric === 'radio.peers'
              ? (status?.radio?.peers ?? 1)
              : (PER_PEER[metric]?.(new Date(at).getHours(), side) ?? null);
        if (value !== null) points.push([at, value]);
      }
      return { device_id, metric, instance, points, step_s, rollup: step_s >= 3600 ? '1h' : step_s >= 300 ? '5m' : 'raw', recorded: points.length > 0 } as MetricSeries;
    });
  }
}

/** The frequency the history says the link was on at a time: where its last move before then led. */
function frequencyAt(stored: StoredLink | undefined, at: number): number | null {
  const before = stored?.moves.find((move) => move.at <= at);
  if (before) return before.to?.control_mhz ?? before.to_mhz ?? null;
  const first = stored?.moves.at(-1);
  return first?.from?.control_mhz ?? first?.from_mhz ?? stored?.summary.frequency_mhz ?? null;
}

/** A thousand links, some of them with names nobody would choose for a screen. */
export function manyLinks(count: number): StoredLink[] {
  return Array.from({ length: count }, (_, index) =>
    link({
      id: `rl-${index}`,
      master: { name: `BTS-${String(index).padStart(4, '0')}`, device_id: 'd-tower-a', mac: `48:8f:5a:01:${hex(index >> 8)}:${hex(index & 255)}`, peer: { signal_dbm: -50 - (index % 35) } },
      slave: { name: `CPE-${String(index).padStart(4, '0')}`, mac: `48:8f:5a:02:${hex(index >> 8)}:${hex(index & 255)}` },
      moves: [],
    }),
  );
}

function hex(value: number): string {
  return value.toString(16).padStart(2, '0');
}
