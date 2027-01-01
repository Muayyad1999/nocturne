/**
 * The change pipeline (`nocturne-changes`): the one path by which Nocturne
 * configures a device — plan, approve, apply, verify, roll back.
 *
 * These types mirror the backend's parameter and result structs exactly:
 * field names are the backend's (`snake_case`), timestamps are milliseconds
 * since the epoch, and `?` marks a field the backend may send as `null` (or a
 * parameter it defaults). Backend source: `crates/nocturne-changes`.
 * Specification: `docs/dev/features/changes.md`.
 *
 * The shape of the flow:
 *
 * 1. `changes.create` — what should happen, on which devices.
 * 2. `changes.plan` — for each device: the exact commands, the predicted
 *    configuration, the rollback, the risk and the protected resources.
 * 3. `changes.approve` — a signature on *those* plans (`plan_hash`), with the
 *    device's name typed out for every device with a protected hit. Planning
 *    again or editing the change invalidates it.
 * 4. `changes.apply` — connect, drift check, snapshot, backup, arm the
 *    dead-man switch, send, settle, verify, roll back on any failure, disarm,
 *    save, final backup.
 *
 * Undoing an applied change later (`changes.rollback`) is the same flow: it
 * sends nothing, and answers a new change that takes the devices back, which
 * is planned, approved and applied like any other.
 */

// ------------------------------------------------------------------- model

/**
 * One command and the device's answer (`nocturne_drivers::session::CommandOutput`).
 */
export interface CommandOutput {
  command: string;
  output: string;
  /** The line that matched one of the platform's error patterns, if any. */
  error?: string;
  elapsed_ms: number;
}

/** Where a change came from. */
export type ChangeOrigin =
  | 'user'
  | 'assistant'
  | 'template'
  | 'compliance'
  | 'restore'
  | 'drift'
  | 'playbook'
  /** Proposed by the radio links feature; only a person may apply it. */
  | 'radio';

/** Where a change is in its life. */
export type ChangeState =
  | 'draft'
  | 'planned'
  | 'approved'
  | 'applying'
  | 'applied'
  | 'failed'
  | 'rolled_back'
  | 'partially_applied'
  | 'cancelled';

/** How a change ended on one device. */
export type TargetState =
  | 'pending'
  | 'applying'
  | 'applied'
  | 'failed'
  | 'rolled_back'
  | 'rollback_failed'
  | 'skipped'
  /**
   * Its dead-man switch will fire and take the change away: unreachable after
   * the session was lost, it would not cancel the switch, or Nocturne was
   * closed in the middle. Also where it may fire over nothing: the session died
   * while the switch was being armed, and the device could not be asked again.
   */
  | 'guard_fired'
  /**
   * It did not go through, what the device took of it is (or may be) still on
   * it, and nothing was sent to undo it: see {@link Plan.no_way_back}.
   */
  | 'left_as_is';

export type RiskLevel = 'low' | 'medium' | 'high' | 'critical';

/** Configuration-mode lines exactly as they would be typed. */
export interface LinesIntent {
  type: 'lines';
  /** Section headers included; abbreviations are refused at planning. */
  lines: string[];
}

/** A desired configuration; the commands are computed by a hierarchical diff. */
export interface IntendedIntent {
  type: 'intended';
  config: string;
  /**
   * `true`: the device must equal `config` (what is not in it is removed).
   * `false` (default): `config` must be present — removals are dropped.
   */
  exact?: boolean;
  /** What the device kept apart from `config` when it printed it; an undo has it. */
  apart?: string;
}

/**
 * A radio channel, written `5795/40`: its centre and its width. The centre is
 * the control frequency plus the offset.
 */
export interface Channel {
  /** The 20 MHz primary channel the platform configures. */
  control_mhz: number;
  width_mhz: number;
  offset_mhz: number;
}

/** A link's slave: make sure it will look on these control frequencies. Adds; never removes. */
export interface RadioPrepareIntent {
  type: 'radio_prepare';
  interface: string;
  peer_mac: string;
  add: number[];
}

/** A link's master: move to this channel. */
export interface RadioRetuneIntent {
  type: 'radio_retune';
  interface: string;
  peer_mac: string;
  to: Channel;
}

/** Either end: run the profile's survey `survey` on this radio. */
export interface RadioSurveyIntent {
  type: 'radio_survey';
  interface: string;
  survey: string;
}

/**
 * Either end: arm the dead-man with a revert that changes nothing, let it
 * fire, and check what it did and when.
 */
export interface RadioGuardDrillIntent {
  type: 'radio_guard_drill';
  interface: string;
}

/** Either end: remove a revert of Nocturne's that was left behind and did not fire. */
export interface RadioGuardRemoveIntent {
  type: 'radio_guard_remove';
  /** `nocturne-guard-<change id>`, with `-1` or `-2` for a drill's stages. */
  name: string;
}

/**
 * The typed radio changes. A change with one of them has exactly that one
 * target and the engine's fixed options: a second target, and any `options`
 * that differ, are refused.
 */
export type RadioIntent =
  | RadioPrepareIntent
  | RadioRetuneIntent
  | RadioSurveyIntent
  | RadioGuardDrillIntent
  | RadioGuardRemoveIntent;

/** What a change is, before it is turned into commands. */
export type Intent = LinesIntent | IntendedIntent | RadioIntent;

/** One line of a unified diff (`nocturne_drivers::hier::DiffLine`). */
export interface DiffLine {
  /** `" "`, `"+"`, `"-"` or `"@"` for a gap between hunks. */
  tag: string;
  text: string;
  old_line?: number;
  new_line?: number;
}

export interface TextDiff {
  lines: DiffLine[];
  added: number;
  removed: number;
}

/** How dangerous a plan is, and why — in words to show the approver. */
export interface Risk {
  level: RiskLevel;
  reasons: string[];
}

/** A resource that may not be touched without a human typing the device name. */
export interface ProtectedHit {
  /**
   * Which rule matched: `protected_device`, `management_interface`,
   * `management_vlan`, `default_route`, `default_gateway`, `ip_routing`,
   * `access_vty`, `access_user`, `access_enable`, `access_aaa`, `access_ssh`,
   * `access_crypto`, `access_http`, `access_acl`, `access_service`,
   * `access_firewall`, `trunk_allowed_replace`, `trunk_allowed`, `uplink`,
   * `vlan_removal`, `spanning_tree`, `routing_removal`, `hostname`. And
   * `no_dead_man_switch`, which touches nothing in particular: lines a person
   * typed, for a device type with nothing that could take them back.
   *
   * On a radio change: `radio_management_path`, `radio_unverified_write`,
   * `radio_link_down_return`, `radio_only_path`, `radio_slave_unseen`,
   * `radio_master_serves_many`, `radio_return_through_radar`,
   * `radio_survey_outage`, `radio_drill_may_blink`, `radio_guard_remove`. On
   * typed lines or a configuration that touch a radio: `radio_config`,
   * `radio_regulatory`.
   */
  kind: string;
  /** What is protected: an interface, a VLAN, an address, the device. */
  subject: string;
  /** The command that would touch it. */
  command: string;
  /** What would happen, in words. */
  why: string;
}

/** The dead-man switch armed around the change. */
export interface GuardPlan {
  /** The platform's name for it, e.g. `reload timer`. */
  name: string;
  minutes: number;
  /** Exec commands that arm it. */
  arm: string[];
  /** Exec commands that cancel it once the change is verified. */
  disarm: string[];
  /** What happens if it fires. */
  effect: string;
}

// ----------------------------------------------------------- radio changes
//
// The change engine's half of `docs/dev/spec-radio.md` ("Typed targets",
// "`plan.rs`", "`verify.rs`", "Proofs", "RPC, events and settings"), field by
// field as that specification has them.

/** What a survey will be able to claim: which control frequencies it walks. */
export interface Coverage {
  /** `false`: what it walks cannot be told, and it rules no channel in. */
  known: boolean;
  /** Each a 20 MHz channel of its own. */
  control_mhz: number[];
}

/** Which radio links the way between Nocturne and a device crosses. */
export type RadioReachValue =
  /** None. Only then is a master moved, or an end surveyed. */
  | 'direct'
  /** The device's own link. */
  | 'through_link'
  /** Another link, named in `via`. */
  | 'behind_link'
  /** A fact is missing; the evidence says which. */
  | 'unknown';

/** What the latest retune of a master showed about the way to it, while its link was down. */
export interface RadioReachTest {
  change_id: string;
  at: number;
  /** Two reads in a row were answered showing the peer gone. */
  passed: boolean;
  seen: string;
}

/** How the written device is reached, and what that rests on. */
export interface RadioPlanReach {
  value: RadioReachValue;
  /** The link the way crosses. */
  via?: string;
  /** The walk from the device toward Nocturne, hop by hop, with the rule that decided each. */
  evidence: string[];
  /** Links whose radios could not be asked: if one is on the way, Nocturne cannot tell. */
  not_seen: string[];
  last_test?: RadioReachTest;
}

/** One radio change, as it was planned from both devices' own reads. */
export interface RadioPlan {
  step: 'prepare' | 'retune' | 'survey' | 'drill' | 'guard_remove';
  interface: string;
  /** Which of the platform's radio stacks the radio runs on. */
  stack: string;
  /** `master` or `slave`. */
  role: string;
  reach: RadioPlanReach;
  /** The other end, read and never written. Absent on a move home, and where it is not known. */
  witness?: { device_id: string; interface: string; mac: string; manageable: boolean };
  /** The prediction: these properties take these values, and nothing else changes. */
  changes: { property: string; from: string; to: string }[];
  from?: Channel;
  to?: Channel;
  /** A return to the channel the last forward move of this link left. */
  home: boolean;
  /**
   * True on every move home and only there: what the person confirms by
   * typing the names, never a read.
   */
  link_down: boolean;
  /** The survey command; empty otherwise. */
  operate: string[];
  /** A survey: what it will be able to claim. */
  coverage?: Coverage;
  /** Sentences a person must read before approving. */
  notes: string[];
  /** Can be applied only because `changes.allow_unverified_writes` is on. */
  setting_opened: boolean;
  link_effect: 'none' | 'down' | 'unknown';
  /** The revert the device runs by itself unless it is removed in time. */
  guard?: { name: string; delay_s: number; arm: string[]; check: string; disarm: string[] };
  /** From setting the frequency to "the peer is registered". */
  follow_deadline_s: number;
  /** From "registered" to "the far end answers". */
  management_return_s: number;
  /** On the way home, before "did not come back" may be said. */
  return_deadline_s: number;
  /** Forward, failed, reverted, home. */
  outage_worst_s: number;
  /** A follow time this link has shown set the follow deadline, and not an estimate. */
  measured: boolean;
  /** What set the follow deadline, in words. */
  follow_set_by: string;
  /** The engine's own recomputation, beside the figures the proposer claimed. */
  engine?: { input_hash: string; claimed: unknown; recomputed: unknown; agrees: boolean };
  /** The operations and reads this plan stands on that have not met a real device. */
  unverified: string[];
}

/** What must hold before a radio change is confirmed; filled in by the planner. */
export interface RadioVerify {
  /** The control frequency the master must report, and the slave where it can be read. */
  on?: Channel;
  peer_mac: string;
  /** Seconds the peer's uptime must keep growing. Default 60. */
  stable_s: number;
  /**
   * The weakest signal accepted, per end, the master first. `null`: not
   * worked out yet, or that end reported no signal before the change.
   */
  signal_floor_dbm: [number | null, number | null];
  /** What the checks rest on that was not read. */
  assumed: string[];
}

/** What the radio links feature says about a change it proposes. Shown, never trusted. */
export interface RadioContext {
  /** The link's two ends as the proposer believes them. */
  ends?: unknown;
  /** What the evaluation was computed from, and its hash. */
  input?: unknown;
  input_hash?: string;
  claimed?: unknown;
}

/** One frequency of a survey that measures airtime or power. */
export interface SurveyRow {
  control_mhz: number;
  width_mhz?: number;
  busy_pct?: number;
  noise_floor_dbm?: number;
  networks?: number;
  max_signal_dbm?: number;
  avg_dbm?: number;
  peak_dbm?: number;
}

/** A transmitter a survey decoded. Its names were chosen by strangers: text, and nothing else. */
export interface SurveyNetwork {
  address: string;
  ssid?: string;
  name?: string;
  control_mhz: number;
  width_mhz?: number;
  offset_mhz?: number;
  signal_dbm?: number;
  noise_floor_dbm?: number;
  /** One of the operator's own radios. */
  own: boolean;
}

/** One survey of one end, kept in the result of the change that ran it. */
export interface Survey {
  id: string;
  link_id?: string;
  device_id: string;
  interface: string;
  end: 'master' | 'slave';
  change_id: string;
  /** The profile's survey id. */
  survey: string;
  /**
   * `networks`: transmitters the radio could decode, and nothing about
   * anything else. `usage`: how busy each frequency was. `spectrum`: power
   * per frequency.
   */
  measures: 'networks' | 'usage' | 'spectrum';
  started_at: number;
  finished_at: number;
  /** `null`: could not be measured. */
  outage_s?: number;
  covered: Coverage;
  rows: SurveyRow[];
  networks: SurveyNetwork[];
  /** Addresses left out because they are this link's own peer. */
  removed: string[];
  ok: boolean;
  error?: string;
  /** Its reader has not met output recorded from a real device. */
  unverified: boolean;
  noise_floor_dbm?: number;
  working?: Channel;
}

/** The engine's own record that something was seen to work here. */
export interface Proof {
  id: string;
  kind: 'guard' | 'prepare' | 'retune' | 'survey';
  device_id: string;
  interface: string;
  role: string;
  /** Of the written device, at the time. */
  software: string;
  peer?: { device_id?: string; mac: string; software?: string };
  reach: RadioReachValue;
  /** The login Nocturne used, never its secret. */
  account: string;
  lines_hash: string;
  /** A drill: which of its two stages passed on this device. */
  stages: { frame: boolean; real_line: boolean };
  /** A drill whose second stage was not run here: the proof it was taken from. */
  real_line_from?: string;
  measured: {
    fired_after_s?: number;
    /** Whether setting the radio to the value it has restarted it. */
    blinked?: boolean;
    follow_s?: number;
    management_return_s?: number;
    outage_s?: number;
  };
  change_id: string;
  at: number;
  valid: boolean;
  invalid_because?: string;
}

/** A revert Nocturne armed on a device: one line of the engine's own ledger. */
export interface GuardEntry {
  /** The inventory device it was written for. */
  device_id: string;
  /** The MAC of that device's radio: the entry follows the radio. */
  mac: string;
  name: string;
  /** The change that armed it. */
  change_id: string;
  /** What it puts back when it runs; empty for a drill's first stage. */
  restores: { property: string; value: string }[];
  armed_at: number;
  due_at: number;
  /** No read has shown it gone. */
  open: boolean;
}

/** Exactly what will be sent to one device, and what it is predicted to do. */
export interface Plan {
  /** Exactly what will be sent in configuration mode, in order. */
  commands: string[];
  /** What undoes it; empty means it could not be derived (see `warnings`). */
  rollback: string[];
  /** The predicted running configuration, before → after. */
  diff: TextDiff;
  risk: Risk;
  /** Why this needs a typed confirmation at approval. */
  protected_hits: ProtectedHit[];
  /** Everything a person should read before approving. */
  warnings: string[];
  /** The running-config backup the plan was computed against. */
  base_version_id: number;
  base_sha256: string;
  /**
   * What the device keeps apart from the configuration it prints (the VLANs of
   * a switch), as configuration. Absent where the change is not about that, or
   * the device prints it.
   */
  apart?: string;
  /** sha256 of the predicted configuration; empty when it could not be predicted. */
  predicted_sha256: string;
  /** The dead-man switch that will be armed, if any. */
  guard?: GuardPlan;
  /**
   * Set where Nocturne sends nothing by itself if the change goes wrong
   * half-way: why, and what a person can do instead. Empty (or absent, on a
   * plan from before it existed): a failed change is undone.
   */
  no_way_back?: string;
  /** sha256 over device, commands, rollback, base_sha256, `apart` and options. */
  plan_hash: string;
  planned_at: number;
  /** The device type the plan was computed for. */
  profile: string;
  /**
   * `verified`, `community` or `experimental`; `unverified` for a radio plan
   * that rests on something no real device has met.
   */
  maturity: string;
  /** A radio change's plan; `diff` is then empty, because its prediction is `radio.changes`. */
  radio?: RadioPlan;
}

/** What must still be true after the change. */
export interface Verify {
  /** Re-read the running configuration and check it is what was predicted. Default true. */
  config?: boolean;
  /** No LLDP/CDP neighbour that existed before may be gone. Default true. */
  neighbors?: boolean;
  /** No interface that was up may be down, except the ones being shut down. Default true. */
  interfaces?: boolean;
  /** Default false. */
  routes?: boolean;
  /** Addresses the device itself must still be able to ping. */
  pings?: string[];
  /** Seconds to wait before verifying (0 on lab devices). Default 5. */
  settle_s?: number;
  /** A radio change's own checks, filled in by the planner. */
  radio?: RadioVerify;
}

/** How a change is applied. */
export interface Options {
  /** Write to the startup configuration after a verified apply. Default true. */
  save?: boolean;
  /** Arm the dead-man switch for this many minutes; omitted = decide from the risk. `0` = never. */
  guard_minutes?: number;
  /** Devices at a time. Default 1 — one after another, in order. */
  parallel?: number;
  /** A failed device stops the ones after it. Default true. */
  stop_on_failure?: boolean;
  verify?: Verify;
  /** Reserved for the lab twin; ignored for now. */
  rehearse?: boolean;
}

/** A human's (or the autonomy policy's) signature on specific plans. */
export interface Approval {
  /** `user`, or `policy:draft` / `policy:lab` / `policy:low_risk`. */
  by: string;
  at: number;
  /** The `plan_hash` of every target, as it was approved. */
  plan_hashes: string[];
  note: string;
  /** Devices whose name was typed out to confirm a protected hit. */
  confirmed_devices: string[];
}

/** One step of the apply pipeline. */
export interface Step {
  /**
   * `connect`, `drift check`, `snapshot`, `backup`, `arm guard`, `apply`,
   * `verify`, `rollback`, `way back` (nothing was sent to undo it),
   * `reconnect`, `guard`, `disarm guard`, `save`.
   *
   * A radio change also has `lock`, `hold`, `ledger`, `reach`, `arm`,
   * `armed`, `set`, `follow`, `reach_test`, `management`, `confirm`,
   * `disarmed`, `revert`, `home`, `witness`, `survey`, `drill` and
   * `guard_remove`.
   */
  name: string;
  ok: boolean;
  detail: string;
  at: number;
}

/** One check run after the change. */
export interface Check {
  /** `configuration`, `neighbours`, `interfaces`, `routes`, `state`, `ping <address>`. */
  name: string;
  ok: boolean;
  detail: string;
  /**
   * The check could not be made: the device type does not read what it needs,
   * or the read failed. `ok` then only says that this did not stop the
   * change; nothing counts it as passed.
   */
  not_run?: boolean;
}

/** What happened on one device. */
export interface TargetResult {
  state: TargetState;
  started_at: number;
  finished_at?: number;
  steps: Step[];
  /** Every configuration line with the device's answer. */
  sent: CommandOutput[];
  /** Index into `plan.commands` of the line the device rejected. */
  failed_line?: number;
  error?: string;
  before_version_id?: number;
  after_version_id?: number;
  /**
   * The configuration as the device showed it before and after, where there
   * was no prediction to hold it against. Null: predicted, or not read.
   */
  difference?: TextDiff | null;
  verification: Check[];
  /** Redacted session transcript. */
  transcript: string;
  /** What a radio survey heard. */
  survey?: Survey;
}

/** One device and what it should get. */
export interface Target {
  device_id: string;
  intent: Intent;
  plan?: Plan;
  result?: TargetResult;
}

/** One intended configuration change, from draft to applied. */
export interface Change {
  id: string;
  title: string;
  description: string;
  origin: ChangeOrigin;
  state: ChangeState;
  targets: Target[];
  options: Options;
  approval?: Approval;
  created_at: number;
  updated_at: number;
  /** `user`, `assistant`, or whatever created it. */
  created_by: string;
  /** Free-text reference (a change-request number). */
  ticket?: string;
  /** The job planning or applying this change, or the last one that did. */
  job_id?: string;
  /**
   * Set on a change that `changes.rollback` created: the id of the change it
   * undoes. Its devices go back to the configuration they had before that
   * change, by commands worked out from what they hold now. Its targets
   * cannot be replaced.
   */
  undoes?: string;
  /** The latest change `changes.rollback` created to undo this one. */
  undone_by?: string;
  /** What the radio links feature said when it proposed this. */
  radio?: RadioContext;
}

/**
 * A change as the methods answer it (`changes.get`, `changes.create`,
 * `changes.update`, `changes.approve`, `changes.unapprove`,
 * `changes.rollback`): the record, with a placeholder (`<secret:N>`) where
 * each secret value of its lines stands unless `changes.get` was asked for
 * them whole.
 */
export interface ChangeView extends Change {
  /** Placeholders stand where the secret values of the intents and plans are. */
  redacted: boolean;
  /** How many different values are hidden; 0 means the lines shown are the lines that will be sent. */
  hidden: number;
}

/** One device inside a {@link ChangeSummary}. */
export interface DeviceSummary {
  device_id: string;
  name: string;
  planned: boolean;
  risk?: RiskLevel;
  protected_hits: number;
  commands: number;
  state?: TargetState;
}

/** A change as a list shows it: no plans, results or transcripts. */
export interface ChangeSummary {
  id: string;
  title: string;
  description: string;
  origin: ChangeOrigin;
  state: ChangeState;
  ticket?: string;
  created_at: number;
  updated_at: number;
  created_by: string;
  job_id?: string;
  /** The worst risk of any planned target, once every target is planned. */
  risk?: RiskLevel;
  /** Protected resources over every target. */
  protected_hits: number;
  approved_by?: string;
  devices: DeviceSummary[];
}

// --------------------------------------------------------------- methods

export interface ChangesListParams {
  /** A {@link ChangeState}, or `open` for everything not finished. */
  state?: string;
  device_id?: string;
  origin?: ChangeOrigin;
  /** Default 50, at most 500. */
  limit?: number;
  /** The `id` of the last change of the previous page. */
  cursor?: string;
}

/** `changes.list` {@link ChangesListParams} → {@link ChangeSummary}[] (newest first) */

export interface ChangeIdParams {
  id: string;
}

/** `changes.get` {@link ChangeIdParams} → {@link ChangeView} */

/** One device of a new change. */
export interface TargetInput {
  /** Device id, name or address. */
  device_id: string;
  intent: Intent;
}

export interface ChangesCreateParams {
  title: string;
  description?: string;
  origin?: ChangeOrigin;
  ticket?: string;
  targets: TargetInput[];
  options?: Options;
  /** Start planning straight away. */
  plan?: boolean;
  /** Who is creating it; defaults from `origin`. */
  created_by?: string;
  radio?: RadioContext;
}

/**
 * The result of `changes.create` when `plan: true` was asked for, and of
 * `changes.rollback`: the new change, and the job that is planning it.
 */
export interface ChangeCreatedWithJob {
  change: ChangeView;
  job_id: string;
}

/** `changes.create` {@link ChangesCreateParams} → {@link Change}, or {@link ChangeCreatedWithJob} when `plan` is true */

export interface ChangesUpdateParams {
  id: string;
  title?: string;
  description?: string;
  ticket?: string;
  /** Replacing the targets discards every plan and the approval. */
  targets?: TargetInput[];
  /** Changing the options does the same. */
  options?: Options;
  radio?: RadioContext;
}

/** `changes.update` {@link ChangesUpdateParams} → {@link Change} (only while `draft` or `planned`) */

/** What a method that starts a job returns. */
export interface JobStarted {
  job_id: string;
}

/** `changes.plan` {@link ChangeIdParams} → {@link JobStarted}; fills `target.plan`, state → `planned` */

export interface ChangesApproveParams {
  id: string;
  /** The `plan_hash` of every target, exactly as they are now. */
  plan_hashes: string[];
  /** Device name → the same name typed out, for every device with a protected hit. */
  confirm?: Record<string, string>;
  note?: string;
  /** Who is approving; default `user`. */
  by?: string;
}

/** `changes.approve` {@link ChangesApproveParams} → {@link Change} (state `approved`) */

/** `changes.unapprove` {@link ChangeIdParams} → {@link Change} (back to `planned`) */

/** `changes.apply` {@link ChangeIdParams} → {@link JobStarted}; needs `approved` with the hashes still matching */

/**
 * `changes.assistant_apply` {@link ChangeIdParams} → {@link JobStarted}, or
 * `forbidden` (`details.needs: "human_approval"`) with the reason a person is
 * needed — for an approved change as much as for a planned one.
 */

export interface ChangesRollbackParams {
  id: string;
  /**
   * Devices to undo, by id, name or address; empty = every device the change
   * left changed and backed up before. A device named that cannot be undone
   * is refused with the reason.
   */
  device_ids?: string[];
}

/**
 * `changes.rollback` {@link ChangesRollbackParams} → {@link ChangeCreatedWithJob}.
 * Sends nothing: `change` is the undo (state `draft`, `undoes` set), `job_id`
 * the job planning it. `conflict` (with `details.change_id`) while another
 * undo of the same change is not finished.
 *
 * Of the radio changes only a retune has a way back, a retune to the channel
 * it left (refused when that is a radar channel, or its status is unknown);
 * every other is refused with the reason.
 */

/** What `changes.cancel` answers. */
export interface ChangeCancelled {
  cancelled: boolean;
  /** `cancelled`, or `applying` when the running job was asked to stop. */
  state: ChangeState;
}

/** `changes.cancel` {@link ChangeIdParams} → {@link ChangeCancelled} */

/** What `changes.delete` answers. */
export interface ChangeDeleted {
  deleted: boolean;
}

/**
 * `changes.delete` {@link ChangeIdParams} → {@link ChangeDeleted} (not while
 * applying, and not while a valid {@link Proof} or an open {@link GuardEntry}
 * refers to it)
 */

export interface ChangesPreviewParams {
  /** Device id, name or address. */
  device_id: string;
  intent: Intent;
  options?: Options;
}

/** `changes.preview` {@link ChangesPreviewParams} → {@link Plan}, creating nothing */

export interface ChangesReachParams {
  device_id: string;
  interface: string;
}

/** How a device's radio is reached, worked out from the stored reads. */
export interface ChangesReach {
  reach: RadioReachValue;
  via?: string;
  evidence: string[];
  not_seen: string[];
  last_test?: RadioReachTest;
  /** When the reads it rests on were made; a plan reads again. */
  as_of: number;
}

/** `changes.reach` {@link ChangesReachParams} → {@link ChangesReach}; opens no session */

export interface ChangesGuardsParams {
  /** The entries written for this device, and those whose MAC is its radio's. */
  device_id?: string;
}

/** `changes.guards` {@link ChangesGuardsParams} → {@link GuardEntry}[]: the ledger of armed reverts */

export interface ChangesGuardsCheckParams {
  device_id: string;
}

/**
 * `changes.guards.check` {@link ChangesGuardsCheckParams} → {@link JobStarted}:
 * reads what is left on the device and closes the entries the read shows gone
 */

export interface ChangesProofsParams {
  device_id?: string;
  interface?: string;
}

/** `changes.proofs` {@link ChangesProofsParams} → {@link Proof}[] */

// ---------------------------------------------------------------- events

/** `changes.changed` — any state change; the payload is the summary. */
export type ChangesChangedEvent = ChangeSummary;

/** `changes.progress` — one step of an apply, as it happens. */
export interface ChangesProgressEvent {
  change_id: string;
  device_id: string;
  /** See {@link Step.name}. */
  step: string;
  ok: boolean;
  detail: string;
}

// -------------------------------------------------------------- settings

/** The `changes` settings section (`settings.get` / `settings.set`). */
export interface ChangesSettings {
  /** Minutes the dead-man switch is armed for when the plan does not say. Default 10. */
  guard_minutes: number;
  /** The most devices a change may be applied to at once. Default 8. */
  parallel_limit: number;
  /** Attempts to reach a device again after a session is lost mid-apply. Default 3. */
  reconnect_attempts: number;
  /** Seconds between those attempts. Default 20. */
  reconnect_interval_s: number;
  /** Seconds to wait for a device another operation is holding. Default 45. */
  connect_wait_s: number;
  /** Keep the redacted session transcript in the change record. Default true. */
  keep_transcripts: boolean;
  /** Refuse to approve a change that names no ticket. Default false. */
  require_ticket: boolean;
  /** Allow changes to devices whose device type has never met real hardware. Default false. */
  allow_unverified_writes?: boolean;
  /** Radio changes. */
  radio?: ChangesRadioSettings;
}

/** The waits and limits of a radio change (`changes.radio`). */
export interface ChangesRadioSettings {
  /** Seconds the peer's uptime must keep growing before a change is confirmed. Default 60. */
  stable_s: number;
  /** Seconds allowed for verifying. Default 120. */
  verify_budget_s: number;
  /** Seconds the dead-man must still have when the change is confirmed. Default 30. */
  confirm_margin_s: number;
  /** Seconds between two reads while the link is waited for. Default 2. */
  follow_poll_s: number;
  /** How much weaker the signal may be than just before the move. Default 6. */
  max_signal_drop_db: number;
  /** No deadline may exceed this. Default 1800. */
  max_deadline_s: number;
  /** The wait allowed for on a radar channel nobody has measured. Default 600. */
  unknown_wait_s: number;
  /** Seconds the test of the revert is armed for. Default 60. */
  drill_delay_s: number;
  /** Hours after which a plan has lapsed. Default 12. */
  plan_valid_h: number;
  /** Real seconds a lab's clock may stand still before the change ends. Default 120. */
  lab_stall_s: number;
}

/** How much the assistant may do by itself; part of the `assistant` section. */
export type Autonomy = 'draft' | 'lab' | 'low_risk';
