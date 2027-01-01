/**
 * Radio changes for the tests of the Changes page.
 *
 * The change engine's half of the radio feature is not built yet, so these
 * are written by hand from its contract (`docs/dev/spec-radio.md`): the
 * shapes are the interface's own types, the arithmetic of the deadlines is
 * the specification's, and the device lines are the ones its profile example
 * gives. None of it was recorded from a radio, and nothing here says how a
 * real one behaves.
 */

import type {
  Change,
  ChangesProgressEvent,
  ChangesReach,
  ChangeState,
  ChangeView,
  Channel,
  GuardEntry,
  Options,
  Plan,
  Proof,
  ProtectedHit,
  RadioContext,
  RadioIntent,
  RadioPlan,
  RadioVerify,
  Step,
  Survey,
  TargetResult,
} from '../../src/api/types/changes';
import type { DeviceRow, Job, ProfileRow } from '../../src/api/types/core';

/** The evening everything below happens on. Specs freeze the browser's clock here. */
export const NOW = Date.UTC(2026, 10, 14, 21, 30, 0);
const MINUTE = 60_000;
/** A change that was applied, or tried, started at 21:10: planned at 21:00 and approved a minute before. */
export const APPLIED_AT = NOW - 20 * MINUTE;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

export const TOWER_A = 'towera2towera2to';
export const TOWER_B = 'towerb2towerb2to';
export const MAC_A = '02:00:5E:10:00:0A';
export const MAC_B = '02:00:5E:10:00:0B';

/** Ids as the engine makes them: sixteen characters of a-z and 2-7. */
export const RETUNE = 'retune2retune2re';
export const PREPARE = 'prepare2prepare2';
export const EARLIER = 'earlier2earlier2';

export const CH_5745: Channel = { control_mhz: 5745, width_mhz: 40, offset_mhz: 10 };
export const CH_5795: Channel = { control_mhz: 5795, width_mhz: 40, offset_mhz: 10 };

export const NAMES: ReadonlyMap<string, string> = new Map([
  [TOWER_A, 'TOWER-A'],
  [TOWER_B, 'TOWER-B'],
]);

export function device(id: string, name: string, over: Partial<DeviceRow> = {}): DeviceRow {
  return {
    id,
    name,
    address: id === TOWER_A ? '192.0.2.10' : '192.0.2.11',
    profile: 'mikrotik_routeros',
    transport: 'ssh',
    site: '',
    role: 'radio',
    tags: [],
    notes: '',
    monitor: { enabled: false, icmp: true, snmp: false, interval_s: 60 } as DeviceRow['monitor'],
    protected: false,
    created_at: NOW - 90 * DAY,
    updated_at: NOW - DAY,
    state: { device_id: id, reachable: true },
    ...over,
  };
}

export const DEVICES: DeviceRow[] = [device(TOWER_A, 'TOWER-A'), device(TOWER_B, 'TOWER-B')];

export const ROUTEROS = {
  id: 'mikrotik_routeros',
  name: 'MikroTik RouterOS',
  vendor: 'MikroTik',
  os: 'RouterOS',
} as ProfileRow;

// --------------------------------------------------------------------- lines

export const guardName = (changeId: string, stage?: 1 | 2) =>
  `nocturne-guard-${changeId}${stage ? `-${stage}` : ''}`;

export function armLine(name: string, delay: number, revert?: string): string {
  const body = [`/system scheduler remove [find name=${name}]`, ...(revert ? [revert] : []), `:log info \\"${name} ran\\"`];
  return `/system scheduler add name=${name} start-time=startup interval=${delay}s on-event="${body.join('; ')}"`;
}

export const checkLine = (name: string) =>
  `/system scheduler print detail without-paging where name="${name}"`;

export const disarmLine = (name: string) => `/system scheduler remove [find name=${name}]`;

const setFrequency = (mhz: number) => `/interface wireless set wlan1 frequency=${mhz}`;
const setList = (list: string) => `/interface wireless set wlan1 scan-list=${list}`;

// --------------------------------------------------------------------- hits

export function hit(kind: string, subject: string, why: string, command = ''): ProtectedHit {
  return { kind, subject, why, command };
}

const unverifiedHit = (operations: readonly string[]) =>
  hit(
    'radio_unverified_write',
    operations.join(', '),
    'These have met no real device, and the setting that allows them is installation-wide.',
  );

const SETTING_A_CHANNEL = ['set_channel', 'allowed', 'config_check', 'guard'];
const SETTING_A_LIST = ['set_scan', 'allowed', 'config_check', 'guard'];

export const UNVERIFIED_HIT = unverifiedHit(SETTING_A_CHANNEL);

export const SLAVE_UNSEEN_HIT = hit(
  'radio_slave_unseen',
  'the slave’s list, country, regulatory mode and power mode',
  'If the slave does not look on 5795, the link is down until the revert, provided it still looks on 5745; Nocturne cannot read its list.',
);

export const ONLY_PATH_HIT = hit(
  'radio_only_path',
  'SW-HILL-1, SW-HILL-2 and possibly others Nocturne cannot see',
  'They are reached across this link and are cut off for as long as it is down.',
);

export const LINK_DOWN_HIT = hit(
  'radio_link_down_return',
  'TOWER-A',
  'The link may be down when this is sent, and Nocturne cannot test the path, the signal or the slave’s list first; the slave’s list is shown as it was last read on 2026-11-12.',
);

// --------------------------------------------------------------------- plans

const WALK = [
  'TOWER-A sees Nocturne at 192.0.2.200: taken from Nocturne’s socket, not from the device.',
  'TOWER-A sends to 192.0.2.1 by ether1: a cable, by its kind.',
  'TOWER-B was asked for both addresses of this stretch: neither is in its table.',
  'CORE-1 holds 192.0.2.1 and reaches Nocturne by sfp1: a cable, by its kind.',
];

/** The way to TOWER-B, which stands at the far end of the link. */
const THROUGH_ITS_LINK: RadioPlan['reach'] = {
  value: 'through_link',
  via: 'TOWER-A wlan1',
  evidence: [
    'TOWER-B sees Nocturne at 192.0.2.200: taken from Nocturne’s socket, not from the device.',
    'TOWER-B sends to 192.0.2.10 by wlan1: a radio.',
  ],
  not_seen: ['RIDGE-1 to RIDGE-2'],
};

/** The plan of a move of TOWER-A from 5745/40 to 5795/40, both ends read, with the real link's estimates. */
export function retunePlan(over: Partial<RadioPlan> = {}): RadioPlan {
  const name = guardName(RETUNE);
  return {
    step: 'retune',
    interface: 'wlan1',
    stack: 'wireless',
    role: 'master',
    reach: { value: 'direct', evidence: WALK, not_seen: [] },
    witness: { device_id: TOWER_B, interface: 'wlan1', mac: MAC_B, manageable: true },
    changes: [{ property: 'frequency', from: '5745', to: '5795' }],
    from: CH_5745,
    to: CH_5795,
    home: false,
    link_down: false,
    operate: [],
    notes: ['TOWER-B also looks on 5180 to 5320, where no radio of yours carries this network name.'],
    setting_opened: true,
    link_effect: 'down',
    guard: {
      name,
      delay_s: 510,
      arm: [armLine(name, 510, setFrequency(5745))],
      check: checkLine(name),
      disarm: [disarmLine(name)],
    },
    follow_deadline_s: 180,
    management_return_s: 120,
    return_deadline_s: 360,
    outage_worst_s: 870,
    measured: false,
    follow_set_by: 'estimated, never measured on this link',
    engine: {
      input_hash: 'c0ffee',
      claimed: { channel: CH_5795, q: 1, gain: 0.42 },
      recomputed: { channel: CH_5795, q: 1, gain: 0.42 },
      agrees: true,
    },
    unverified: SETTING_A_CHANNEL,
    ...over,
  };
}

export function planOf(radio: RadioPlan, over: Partial<Plan> = {}): Plan {
  return {
    commands: [setFrequency(5795)],
    rollback: [setFrequency(5745)],
    diff: { lines: [], added: 0, removed: 0 },
    risk: { level: 'critical', reasons: ['It stands on writes that have met no real device.'] },
    protected_hits: [UNVERIFIED_HIT, ONLY_PATH_HIT],
    warnings: [],
    base_version_id: 41,
    base_sha256: 'b'.repeat(64),
    predicted_sha256: '',
    plan_hash: `${radio.step}${'0'.repeat(58)}`,
    planned_at: NOW - 30 * MINUTE,
    profile: 'mikrotik_routeros',
    maturity: 'unverified',
    radio,
    ...over,
  };
}

export function verifyOf(over: Partial<RadioVerify> = {}): RadioVerify {
  return {
    on: CH_5795,
    peer_mac: MAC_B,
    stable_s: 60,
    signal_floor_dbm: [null, null],
    assumed: [],
    ...over,
  };
}

const RETUNE_INTENT: RadioIntent = {
  type: 'radio_retune',
  interface: 'wlan1',
  peer_mac: MAC_B,
  to: CH_5795,
};

export interface ChangeParts {
  id: string;
  title: string;
  deviceId?: string;
  intent: RadioIntent;
  state?: ChangeState;
  plan?: Plan;
  result?: TargetResult;
  verify?: RadioVerify;
  radio?: RadioContext;
  over?: Partial<Change>;
}

export function changeOf(parts: ChangeParts): ChangeView {
  const deviceId = parts.deviceId ?? TOWER_A;
  const state = parts.state ?? (parts.plan ? 'planned' : 'draft');
  const signed = !['draft', 'planned'].includes(state);
  const options: Options = { verify: { radio: parts.verify } };
  return {
    id: parts.id,
    title: parts.title,
    description: '',
    origin: 'radio',
    state,
    targets: [
      {
        device_id: deviceId,
        intent: parts.intent,
        plan: parts.plan,
        result: parts.result,
      },
    ],
    options,
    approval:
      signed && parts.plan
        ? {
            by: 'user',
            at: NOW - 21 * MINUTE,
            plan_hashes: [parts.plan.plan_hash],
            confirmed_devices: parts.plan.protected_hits.length > 0 ? [NAMES.get(deviceId) ?? deviceId] : [],
            note: '',
          }
        : undefined,
    created_at: NOW - 40 * MINUTE,
    updated_at: NOW - 5 * MINUTE,
    created_by: 'user',
    radio: parts.radio,
    redacted: true,
    hidden: 0,
    ...parts.over,
  };
}

// ------------------------------------------------------------------- changes

/** The proposer's word for who the two ends are, as the radio links feature sends it. */
export const ENDS: RadioContext = {
  ends: [
    { role: 'master', device_id: TOWER_A, interface: 'wlan1', mac: MAC_A },
    { role: 'slave', device_id: TOWER_B, interface: 'wlan1', mac: MAC_B },
  ],
};

export function retune(over: Partial<ChangeParts> = {}, radio: Partial<RadioPlan> = {}): ChangeView {
  return changeOf({
    id: RETUNE,
    title: 'Move Hill link to 5805/40',
    intent: RETUNE_INTENT,
    plan: planOf(retunePlan(radio)),
    verify: verifyOf(),
    radio: ENDS,
    ...over,
  });
}

/** A master Nocturne reads whose slave it does not manage. */
export function masterOnly(): ChangeView {
  const radio = retunePlan({
    witness: undefined,
    reach: { value: 'direct', evidence: WALK.filter((hop) => !hop.startsWith('TOWER-B')), not_seen: [] },
    notes: ['Where else the slave looks cannot be read, so whether it could join another master is not known.'],
  });
  return retune({
    plan: planOf(radio, { protected_hits: [UNVERIFIED_HIT, SLAVE_UNSEEN_HIT] }),
    verify: verifyOf({ assumed: ['the slave’s permitted power on 5805/40'] }),
    radio: undefined,
  });
}

/** Back to 5745, the channel the last move left, while the link may be down. */
export function moveHome(over: Partial<ChangeParts> = {}): ChangeView {
  const name = guardName(RETUNE);
  const radio = retunePlan({
    witness: undefined,
    home: true,
    link_down: true,
    from: CH_5795,
    to: CH_5745,
    changes: [{ property: 'frequency', from: '5795', to: '5745' }],
    engine: undefined,
    notes: [
      'The list of TOWER-B, as last read on 2026-11-12: default,5745,5795.',
      'A revert armed on TOWER-B at 2026-11-14 may still put back default,5745, which looks on 5745.',
    ],
    guard: {
      name,
      delay_s: 510,
      arm: [armLine(name, 510, setFrequency(5795))],
      check: checkLine(name),
      disarm: [disarmLine(name)],
    },
  });
  return retune({
    title: 'Move Hill link home to 5755/40',
    intent: { ...RETUNE_INTENT, to: CH_5745 } as RadioIntent,
    plan: planOf(radio, {
      commands: [setFrequency(5745)],
      rollback: [setFrequency(5795)],
      protected_hits: [UNVERIFIED_HIT, LINK_DOWN_HIT],
    }),
    verify: verifyOf({ on: CH_5745 }),
    ...over,
  });
}

/** TOWER-B, reached through its own link, gets 5795 added to where it looks. */
export function prepare(over: Partial<ChangeParts> = {}): ChangeView {
  const name = guardName(PREPARE);
  const radio = retunePlan({
    step: 'prepare',
    role: 'slave',
    reach: THROUGH_ITS_LINK,
    witness: { device_id: TOWER_A, interface: 'wlan1', mac: MAC_A, manageable: true },
    changes: [{ property: 'scan-list', from: 'default,5745', to: 'default,5745,5795' }],
    to: undefined,
    from: CH_5745,
    link_effect: 'unknown',
    engine: undefined,
    notes: ['Nocturne adds and does not remove: once applied, these entries are taken out by hand or not at all.'],
    unverified: SETTING_A_LIST,
    guard: {
      name,
      delay_s: 510,
      arm: [armLine(name, 510, setList('default,5745'))],
      check: checkLine(name),
      disarm: [disarmLine(name)],
    },
  });
  return changeOf({
    id: PREPARE,
    title: 'Let Hill link’s far end look on 5795',
    deviceId: TOWER_B,
    intent: { type: 'radio_prepare', interface: 'wlan1', peer_mac: MAC_A, add: [5795] },
    plan: planOf(radio, {
      commands: [setList('default,5745,5795')],
      rollback: [setList('default,5745')],
      protected_hits: [
        unverifiedHit(SETTING_A_LIST),
        hit('radio_management_path', 'TOWER-B', 'It is reached through the link its own list is for.'),
      ],
    }),
    radio: ENDS,
    ...over,
  });
}

/** The same change when TOWER-B looks on 5795 already: planned, and without a line. */
export function prepareNothing(over: Partial<ChangeParts> = {}): ChangeView {
  const radio = retunePlan({
    step: 'prepare',
    role: 'slave',
    reach: THROUGH_ITS_LINK,
    witness: { device_id: TOWER_A, interface: 'wlan1', mac: MAC_A, manageable: true },
    changes: [],
    to: undefined,
    from: CH_5745,
    link_effect: 'none',
    engine: undefined,
    notes: ['The scan list of wlan1 is default,5745,5795: there is nothing to add.'],
    setting_opened: false,
    unverified: [],
    guard: undefined,
    outage_worst_s: 0,
  });
  return prepare({
    plan: planOf(radio, {
      commands: [],
      rollback: [],
      protected_hits: [],
      risk: { level: 'medium', reasons: ['Every radio change is at least a medium risk.'] },
    }),
    ...over,
  });
}

export function survey(over: Partial<ChangeParts> = {}): ChangeView {
  const radio = retunePlan({
    step: 'survey',
    changes: [],
    to: undefined,
    operate: ['/interface wireless scan wlan1 rounds=1'],
    coverage: { known: true, control_mhz: [5745, 5765, 5785, 5805] },
    engine: undefined,
    notes: [],
    guard: undefined,
    return_deadline_s: 360,
    outage_worst_s: 480,
    unverified: ['scan'],
  });
  return changeOf({
    id: 'survey2survey2su',
    title: 'Survey TOWER-A',
    intent: { type: 'radio_survey', interface: 'wlan1', survey: 'scan' },
    plan: planOf(radio, {
      commands: [],
      rollback: [],
      protected_hits: [
        hit('radio_survey_outage', 'wlan1', 'No revert protects a survey: it changes no configuration.'),
      ],
    }),
    radio: ENDS,
    ...over,
  });
}

export function drill(stages: 1 | 2, over: Partial<ChangeParts> = {}): ChangeView {
  const id = 'drill2drill2dril';
  const first = guardName(id, 1);
  const second = guardName(id, 2);
  const radio = retunePlan({
    step: 'drill',
    changes: [],
    to: undefined,
    link_effect: stages === 2 ? 'unknown' : 'none',
    engine: undefined,
    notes: [],
    guard: {
      name: guardName(id),
      delay_s: 60,
      arm: [armLine(first, 60), ...(stages === 2 ? [armLine(second, 60, setFrequency(5745))] : [])],
      check: checkLine(first),
      disarm: [disarmLine(first), ...(stages === 2 ? [disarmLine(second)] : [])],
    },
    outage_worst_s: stages === 2 ? 540 : 0,
    unverified: ['guard'],
  });
  return changeOf({
    id,
    title: 'Test the revert on TOWER-A',
    intent: { type: 'radio_guard_drill', interface: 'wlan1' },
    plan: planOf(radio, {
      commands: [],
      rollback: [],
      protected_hits: [
        hit(
          'radio_drill_may_blink',
          'wlan1',
          'Setting a radio to the value it already has may restart it; whether it does on this device is what this test records.',
        ),
      ],
    }),
    radio: ENDS,
    ...over,
  });
}

export function guardRemove(over: Partial<ChangeParts> = {}): ChangeView {
  const name = guardName(PREPARE);
  const radio = retunePlan({
    step: 'guard_remove',
    role: 'slave',
    reach: THROUGH_ITS_LINK,
    witness: undefined,
    changes: [],
    to: undefined,
    from: undefined,
    link_effect: 'none',
    engine: undefined,
    notes: [
      'It would put scan-list back to default,5745. “Let Hill link’s far end look on 5795” armed it at 2026-11-14 20:10.',
      'The device gives its own next run as 2026-11-14 21:33, and its mark is not in the log.',
    ],
    guard: undefined,
    follow_deadline_s: 0,
    management_return_s: 0,
    return_deadline_s: 0,
    outage_worst_s: 0,
    unverified: ['guard'],
  });
  return changeOf({
    id: 'remove2remove2re',
    title: 'Remove the leftover revert on TOWER-B',
    deviceId: TOWER_B,
    intent: { type: 'radio_guard_remove', name },
    plan: planOf(radio, {
      commands: [disarmLine(name)],
      rollback: [],
      protected_hits: [hit('radio_guard_remove', name, 'It would have put scan-list back to default,5745. Cannot be undone.')],
    }),
    over: { origin: 'user' },
    ...over,
  });
}

/**
 * A move between two radios of a lab. Its waits are the lab profile's, its
 * lines the lab radio's own, and nothing about it is unverified or needs a
 * setting opened.
 */
export function labMove() {
  const node = (id: string, name: string) =>
    device(id, name, {
      profile: 'nocturne_sim_radio',
      transport: 'sim',
      lab: { lab_id: 'lab2lab2lab2lab2', node: name },
    });
  const name = guardName(RETUNE);
  const from: Channel = { control_mhz: 5745, width_mhz: 20, offset_mhz: 0 };
  const to: Channel = { control_mhz: 5785, width_mhz: 20, offset_mhz: 0 };
  const set = (mhz: number) => `radio Dot11Radio0 set channel ${mhz}`;
  const radio = retunePlan({
    interface: 'Dot11Radio0',
    stack: 'radio',
    witness: { device_id: TOWER_B, interface: 'Dot11Radio0', mac: MAC_B, manageable: true },
    reach: {
      value: 'direct',
      evidence: [
        'RB1 sees Nocturne at 10.0.0.250: taken from Nocturne’s socket, not from the device.',
        'RB1 sends to 10.0.0.250 by GigabitEthernet0: a cable, by its kind.',
      ],
      not_seen: [],
    },
    changes: [{ property: 'channel', from: '5745', to: '5785' }],
    from,
    to,
    notes: [],
    setting_opened: false,
    unverified: [],
    engine: undefined,
    follow_deadline_s: 30,
    management_return_s: 20,
    return_deadline_s: 60,
    outage_worst_s: 160,
    guard: {
      name,
      delay_s: 100,
      arm: [
        `schedule add ${name} startup interval 100 run "schedule remove ${name}; ${set(5745)}; log mark \\"${name} ran\\""`,
      ],
      check: `show schedule ${name}`,
      disarm: [`schedule remove ${name}`],
    },
  });
  const change = changeOf({
    id: RETUNE,
    title: 'Move the tower link to 5785/20',
    intent: { type: 'radio_retune', interface: 'Dot11Radio0', peer_mac: MAC_B, to },
    plan: planOf(radio, {
      commands: [set(5785)],
      rollback: [set(5745)],
      profile: 'nocturne_sim_radio',
      maturity: 'verified',
      risk: { level: 'high', reasons: ['Devices behind this link are cut off for as long as it is down.'] },
      protected_hits: [
        hit('radio_only_path', 'RB2', 'It is reached across this link and is cut off for as long as it is down.'),
      ],
    }),
    verify: verifyOf({ on: to, stable_s: 10 }),
    radio: ENDS,
  });
  const profile = {
    id: 'nocturne_sim_radio',
    name: 'Lab radio',
    vendor: 'Nocturne',
    os: 'lab radio',
  } as ProfileRow;
  return { change, devices: [node(TOWER_A, 'RB1'), node(TOWER_B, 'RB2')], profile };
}

// ------------------------------------------------------------------- results

/** A step by its name, with what it said, whether it went well, and the seconds it took. */
export type StepEntry = string | [name: string, detail: string, ok?: boolean, took_s?: number];

export function steps(...entries: StepEntry[]): Step[] {
  let at = APPLIED_AT;
  return entries.map((entry) => {
    const [name, detail = '', ok = true, took_s = 2] = typeof entry === 'string' ? [entry] : entry;
    at += took_s * 1000;
    return { name, detail, ok, at };
  });
}

export function resultOf(over: Partial<TargetResult> = {}): TargetResult {
  return {
    state: 'applying',
    steps: [],
    sent: [],
    verification: [],
    transcript: '',
    before_version_id: 42,
    ...over,
  } as TargetResult;
}

/** What the engine writes for every device the moment it begins to apply a change, and leaves there until it is done with it. */
export const PENDING = { state: 'pending', started_at: 0, steps: [], sent: [], verification: [], transcript: '' } as TargetResult;

/** A change that is being applied, the job that does it, and the event of its latest step. */
export interface Underway {
  changes: [ChangeView];
  jobs: [Job];
  said?: ChangesProgressEvent;
}

/**
 * A change in the middle of being applied, as today's engine tells of it
 * (`crates/nocturne-changes/src/apply.rs`): its record says `pending` until the
 * device may be changed, and then `applying` with the steps up to there. What
 * has happened so far is in the log of the job, one line for each step.
 */
export function underway(change: ChangeView, ...entries: StepEntry[]): Underway {
  const target = change.targets[0]!;
  const device_id = target.device_id;
  const done = steps(...entries);
  const last = done.at(-1);
  const marked = done.findIndex((step) => step.name === 'arm');
  const result = marked < 0 ? PENDING : resultOf({ steps: done.slice(0, marked) });
  const job = planningJob({
    id: 'apply2apply2appl',
    kind: 'changes.apply',
    title: 'Applying',
    started_at: APPLIED_AT,
    log: done.map((step) => ({
      ts: step.at,
      level: step.ok ? 'info' : 'error',
      message: `${NAMES.get(device_id)}: ${step.name} — ${step.detail}`,
      device_id,
    })),
  });
  return {
    changes: [{ ...change, state: 'applying', job_id: job.id, targets: [{ ...target, result }] }],
    jobs: [job],
    said: last && { change_id: change.id, device_id, step: last.name, ok: last.ok, detail: last.detail },
  };
}

const sent = (...lines: string[]) => lines.map((command) => ({ command, output: '', elapsed_ms: 120 }));

/** What a move sends when it is confirmed, and when it is put back. */
export const SENT_RETUNE = sent(
  armLine(guardName(RETUNE), 510, setFrequency(5745)),
  setFrequency(5795),
  disarmLine(guardName(RETUNE)),
);
export const SENT_BACK = [...SENT_RETUNE.slice(0, 2), ...sent(setFrequency(5745))];

export function surveyResult(over: Partial<Survey> = {}): Survey {
  return {
    id: 'heard2heard2hear',
    device_id: TOWER_A,
    interface: 'wlan1',
    end: 'master',
    change_id: 'survey2survey2su',
    survey: 'scan',
    measures: 'networks',
    started_at: APPLIED_AT + 4_000,
    finished_at: APPLIED_AT + 10_000,
    outage_s: 47,
    covered: { known: true, control_mhz: [5745, 5765, 5785, 5805] },
    rows: [],
    networks: [
      { address: '02:00:5E:20:00:01', ssid: 'valley-link', control_mhz: 5765, width_mhz: 20, signal_dbm: -74, own: false },
      { address: '02:00:5E:20:00:02', ssid: '', control_mhz: 5805, width_mhz: 40, signal_dbm: -81, own: false },
      { address: '02:00:5E:20:00:03', ssid: 'ridge', name: 'RIDGE-1', control_mhz: 5785, width_mhz: 20, signal_dbm: -69, own: true },
    ],
    removed: [MAC_B],
    ok: true,
    unverified: true,
    ...over,
  };
}

// -------------------------------------------------------------------- ledger

export function guardEntry(over: Partial<GuardEntry> = {}): GuardEntry {
  return {
    device_id: TOWER_B,
    mac: MAC_B,
    name: guardName(PREPARE),
    change_id: PREPARE,
    restores: [{ property: 'scan-list', value: 'default,5745' }],
    armed_at: NOW - 80 * MINUTE,
    due_at: NOW - 80 * MINUTE + 510_000,
    open: true,
    ...over,
  };
}

export function guardProof(over: Partial<Proof> = {}): Proof {
  return {
    id: 'proof2proof2proo',
    kind: 'guard',
    device_id: TOWER_A,
    interface: 'wlan1',
    role: 'master',
    software: '7.16.2',
    peer: { device_id: TOWER_B, mac: MAC_B },
    reach: 'direct',
    account: 'nocturne',
    lines_hash: 'feed',
    stages: { frame: true, real_line: true },
    measured: { fired_after_s: 61, blinked: true },
    change_id: 'drill2drill2dril',
    at: NOW - 3 * DAY,
    valid: true,
    ...over,
  };
}

/** The job that is still working a plan out, started by whoever made the change. */
export function planningJob(over: Partial<Job> = {}): Job {
  return {
    id: 'job2job2job2job2',
    kind: 'changes.plan',
    title: 'Planning',
    state: 'running',
    origin: 'user',
    device_ids: [TOWER_A],
    done: 0,
    total: 1,
    message: '',
    started_at: NOW - 2 * MINUTE,
    log: [],
    log_dropped: 0,
    ...over,
  };
}

/** The same job, of a planner that refused. */
export function refusedJob(reason: string): Job {
  return planningJob({
    state: 'failed',
    done: 1,
    finished_at: NOW - MINUTE,
    error: `1 of 1 devices could not be planned: ${reason}`,
  });
}

/** What `changes.reach` answers while a fact is missing: the walk ends there, and the reach is not known. */
export const REACH_NOT_KNOWN: ChangesReach = {
  reach: 'unknown',
  evidence: ['No session with this device is on record, so the address it sees Nocturne at is not known.'],
  not_seen: [],
  as_of: NOW - 3 * HOUR,
};
