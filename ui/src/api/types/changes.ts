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
  | 'playbook';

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
  /**
   * Section headers included. Names of ports and sections may be spelled any
   * way a device takes them, several ports in one header too; the plan says
   * what is sent for them (`Plan.written`). Keywords that are cut short are
   * refused at planning, all of them at once (`RefusedLinesDetails`).
   */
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

/** What a change is, before it is turned into commands. */
export type Intent = LinesIntent | IntendedIntent;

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

/**
 * A line that is sent in other words than it was given in: the device writes
 * `interface fa0/1` as `interface FastEthernet0/1`, and takes `interface range
 * fa0/1 - 4` for four sections.
 */
export interface Written {
  /** The line as it was given. */
  given: string;
  /** What is sent for it; several lines where it stood for several. */
  sent: string[];
}

/** A word of a line that is not written out, and what it stands for. */
export interface ShortWord {
  /** Which word of the line it is, from 0, counted between blanks. */
  at: number;
  given: string;
  full: string;
}

/** A line that cannot be planned as it is written. */
export interface RefusedLine {
  /** Which of the intent's `lines` it is, from 0. */
  index: number;
  /** The line, with `<hidden>` for a secret value. */
  given: string;
  /**
   * The line with every keyword written out. `null` where no word is cut
   * short, or where one can be read in two ways. It can hold `<hidden>`: to
   * correct the lines a person typed, put `words` into them, never this.
   */
  full: string | null;
  /** A clause: why it is refused. */
  why: string;
  /** What to replace in the line as it was typed. Empty where `full` is `null`. */
  words: ShortWord[];
}

/**
 * `error.details` of an `invalid` answer of `changes.preview` about typed
 * lines: every line that was refused. `index`, `line` and `section` are the
 * first one's. The job of `changes.plan` has the message only: ask for a
 * preview of the same lines on that device.
 */
export interface RefusedLinesDetails {
  index: number;
  line: string;
  section: string | null;
  lines: RefusedLine[];
}

/** Exactly what will be sent to one device, and what it is predicted to do. */
export interface Plan {
  /** Exactly what will be sent in configuration mode, in order. */
  commands: string[];
  /**
   * The lines that are sent in other words than they were given in, each
   * once. Empty where every line is sent as it was given; absent in the plan
   * of a change from before there was such a list.
   */
  written?: Written[];
  /** What undoes it; empty means it could not be derived (see `warnings`). */
  rollback: string[];
  /**
   * RouterOS: the commands were worked out item by item. Absent on a plan of an
   * earlier version, which is made again before it can be sent or exported.
   */
  by_items?: boolean;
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
  /** `verified`, `community` or `experimental`. */
  maturity: string;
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
  /** The check could not be made: it did not pass, and it stopped nothing. */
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

/** `changes.delete` {@link ChangeIdParams} → {@link ChangeDeleted} (not while applying) */

export interface ChangesPreviewParams {
  /** Device id, name or address. */
  device_id: string;
  intent: Intent;
  options?: Options;
}

/** `changes.preview` {@link ChangesPreviewParams} → {@link Plan}, creating nothing */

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
}

/** How much the assistant may do by itself; part of the `assistant` section. */
export type Autonomy = 'draft' | 'lab' | 'low_risk';
