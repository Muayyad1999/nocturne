/**
 * Words and tones for the change pipeline, and the small decisions a screen
 * makes from a change record. Everything here is pure: no React, no RPC, so
 * the rules that decide whether a change may be applied can be unit tested
 * on their own.
 */

import type {
  Change,
  ChangeOrigin,
  ChangeState,
  DiffLine,
  Plan,
  ProtectedHit,
  RiskLevel,
  Step,
  TargetResult,
  TargetState,
} from '@/api/types/changes';
import type { StatusTone } from '@/design/tone';

// --------------------------------------------------------------------- words

export const STATE_LABEL: Record<ChangeState, string> = {
  draft: 'Draft',
  planned: 'Waiting for approval',
  approved: 'Approved',
  applying: 'Applying',
  applied: 'Applied',
  failed: 'Failed',
  rolled_back: 'Rolled back',
  partially_applied: 'Partly applied',
  cancelled: 'Cancelled',
};

export const STATE_SENTENCE: Record<ChangeState, string> = {
  draft: 'Nothing has been worked out yet. Plan it to see the exact commands.',
  planned: 'The commands below are what will be sent. Read them, then approve.',
  approved: 'Approved and bound to these exact plans. It has not been applied yet.',
  applying: 'Being applied now: backup, drift check, send, settle, verify.',
  applied: 'Applied and verified on every device.',
  failed: 'It did not go through, and nothing of it was left on a device.',
  rolled_back: 'Undone: every device it reached is back to the configuration it had before.',
  partially_applied: 'Some devices were changed and some were not. Read each one.',
  cancelled: 'Cancelled before it reached a device.',
};

/**
 * Whether a device that did not take the change as planned holds some of it,
 * or may. Lines were on their way once the engine's step `apply` is there.
 */
function mayHoldTheChange(result: TargetResult | null | undefined): boolean {
  switch (result?.state) {
    case 'rollback_failed':
    case 'guard_fired':
    case 'left_as_is':
      return true;
    case 'failed': {
      if (!result.steps.some((step) => step.name === 'apply')) return false;
      // Only a configuration read afterwards, and found the same, says that
      // none of them stayed.
      const read = result.difference;
      return !(read && read.added + read.removed === 0);
    }
    default:
      return false;
  }
}

/** Whether the device's configuration was held against a prediction (or the one asked for) and was right. */
function configurationChecked(result: TargetResult | null | undefined): boolean {
  return (
    result?.verification.some(
      (check) => check.name === 'configuration' && check.ok && !check.not_run,
    ) ?? false
  );
}

/**
 * What the state means for the person reading it: one sentence under the
 * title, so nobody has to know the pipeline to know where they are. It says
 * of the devices what their own results say, and no more: "nothing was left
 * changed" over a device left to its dead-man switch sends nobody to look at it.
 */
export function stateSentence(change: Pick<Change, 'state' | 'targets' | 'undoes'>): string {
  const results = change.targets.map((target) => target.result);
  switch (change.state) {
    case 'applied':
      if (results.some((result) => result?.error))
        return results.every(configurationChecked)
          ? 'Applied and verified on every device, and something is left for you to do. Read each one.'
          : 'Applied on every device, and something is left for you to do. Read each one.';
      if (results.every(configurationChecked)) return STATE_SENTENCE.applied;
      return results.some((result) =>
        result?.verification.some((check) => check.name === 'configuration' && check.not_run),
      )
        ? 'Applied: every line was accepted. Not every configuration could be checked against a prediction; what is different is shown with each device.'
        : 'Applied on every device. The configuration was not checked afterwards.';
    case 'failed':
      return results.some(mayHoldTheChange)
        ? 'It did not go through, and what was sent may still be on a device. Read each one below.'
        : STATE_SENTENCE.failed;
    case 'partially_applied':
      return results.some((result) => result?.state === 'left_as_is')
        ? 'It did not go through on every device, and nothing was sent to undo it where that could not be worked out: what such a device took of it is still on it. Read each one below.'
        : STATE_SENTENCE.partially_applied;
    case 'rolled_back':
      return change.undoes
        ? 'This undo did not go through: every device it reached is back to what it had before the undo.'
        : STATE_SENTENCE.rolled_back;
    default:
      return STATE_SENTENCE[change.state];
  }
}

// ------------------------------------------------ what a plan cannot promise

/** Nothing predicts what the lines of this plan do. */
export function notPredicted(plan: Plan | undefined): boolean {
  return plan !== undefined && plan.predicted_sha256 === '';
}

/** Why nothing is sent by itself when this goes wrong, or undefined where it is. */
export function noWayBack(plan: Plan | null | undefined): string | undefined {
  return plan?.no_way_back || undefined;
}

const NO_SWITCH = 'no_dead_man_switch';

/** The protected resources a plan really touches. */
export function touchedHits(plan: Plan | undefined): ProtectedHit[] {
  return (plan?.protected_hits ?? []).filter((hit) => hit.kind !== NO_SWITCH);
}

/** The name has to be typed because nothing takes a typed line back. */
export function withoutSwitch(plan: Plan | undefined): boolean {
  return (plan?.protected_hits ?? []).some((hit) => hit.kind === NO_SWITCH);
}

/** What becomes of a device that is being configured when its change is stopped, or fails. */
export function ifItFails(change: Change): string {
  return change.targets.some((target) => noWayBack(target.plan))
    ? 'finishes or, where Nocturne can work out how, is rolled back; otherwise it keeps what it took'
    : 'finishes or is rolled back';
}

export const TARGET_STATE_LABEL: Record<TargetState, string> = {
  pending: 'Waiting',
  applying: 'Applying',
  applied: 'Applied',
  failed: 'Failed',
  rolled_back: 'Rolled back',
  rollback_failed: 'Rollback failed',
  left_as_is: 'Left as it is',
  skipped: 'Skipped',
  guard_fired: 'Dead-man switch will fire',
};

export const RISK_LABEL: Record<RiskLevel, string> = {
  low: 'Low risk',
  medium: 'Medium risk',
  high: 'High risk',
  critical: 'Critical risk',
};

export const ORIGIN_LABEL: Record<ChangeOrigin, string> = {
  user: 'A person',
  assistant: 'Assistant',
  template: 'Template',
  compliance: 'Compliance',
  restore: 'Restore',
  drift: 'Drift',
  playbook: 'Playbook',
};

/** The protected-resource rules, in words an approver can act on. */
const HIT_KIND_LABEL: Record<string, string> = {
  protected_device: 'Protected device',
  management_interface: 'Management interface',
  management_vlan: 'Management VLAN',
  default_route: 'Default route',
  default_gateway: 'Default gateway',
  ip_routing: 'IP routing',
  access_vty: 'Login lines',
  access_user: 'Login account',
  access_enable: 'Enable secret',
  access_aaa: 'AAA',
  access_ssh: 'SSH',
  access_crypto: 'Crypto keys',
  access_http: 'HTTP server',
  access_acl: 'Access list',
  access_service: 'Management service',
  access_firewall: 'Firewall',
  trunk_allowed_replace: 'Trunk allowed-VLAN list (replaced)',
  trunk_allowed: 'Trunk allowed-VLAN list',
  uplink: 'Uplink',
  vlan_removal: 'VLAN removal',
  spanning_tree: 'Spanning tree',
  routing_removal: 'Routing',
  hostname: 'Hostname',
  no_dead_man_switch: 'No dead-man switch',
};

/** A rule this build has no word for is shown as the backend named it. */
export function hitKindLabel(kind: string): string {
  return HIT_KIND_LABEL[kind] ?? kind.replace(/_/g, ' ');
}

// --------------------------------------------------------------------- tones

export function stateTone(state: ChangeState): StatusTone {
  switch (state) {
    case 'applied':
      return 'ok';
    case 'failed':
      return 'crit';
    case 'partially_applied':
    case 'rolled_back':
    case 'planned':
      return 'warn';
    case 'applying':
    case 'approved':
      return 'info';
    case 'cancelled':
    case 'draft':
      return 'idle';
  }
}

export function riskTone(level: RiskLevel): StatusTone {
  switch (level) {
    case 'low':
      return 'ok';
    case 'medium':
      return 'warn';
    case 'high':
    case 'critical':
      return 'crit';
  }
}

export function targetStateTone(state: TargetState): StatusTone {
  switch (state) {
    case 'applied':
      return 'ok';
    case 'applying':
      return 'info';
    case 'failed':
    case 'rollback_failed':
    case 'guard_fired':
    case 'left_as_is':
      return 'crit';
    case 'rolled_back':
      return 'warn';
    case 'pending':
    case 'skipped':
      return 'idle';
  }
}

// ------------------------------------------------------------------- the flow

/** A change that has reached its end: nothing more will happen by itself. */
export function isFinished(state: ChangeState): boolean {
  return (
    state === 'applied' ||
    state === 'failed' ||
    state === 'rolled_back' ||
    state === 'partially_applied' ||
    state === 'cancelled'
  );
}

/**
 * Whether the backend will plan this again. It refuses for a change whose
 * devices were actually changed: those results are the record of what
 * happened and the rollback still needs them.
 */
export function canPlan(state: ChangeState): boolean {
  return state === 'draft' || state === 'planned' || state === 'approved' || state === 'failed' || state === 'rolled_back';
}

/** Only a planned change can be approved (`changes.approve`). */
export function canApprove(state: ChangeState): boolean {
  return state === 'planned';
}

/** Title, description and ticket are editable; targets only while editable. */
export function canEdit(state: ChangeState): boolean {
  return state === 'draft' || state === 'planned';
}

export function canCancel(state: ChangeState): boolean {
  return !isFinished(state);
}

/**
 * The heading over the commands of a plan, and what is known of their way to
 * the device. A result alone does not mean that they were sent: a device can
 * fail at the drift check, and an apply that was cut off wrote down no answers.
 */
export function sendingWords(
  result: TargetResult | undefined,
  byHand = false,
): { title: string; caption: string } {
  if (!result || result.state === 'pending' || result.state === 'applying')
    return {
      title: 'What will be sent',
      caption: byHand
        ? 'In this order, one line at a time. A line the device rejects stops it there; the lines before it stay on the device.'
        : 'In configuration mode, in this order, one line at a time. A line the device rejects stops it there and the change is rolled back.',
    };
  if (result.sent.length > 0)
    return {
      title: 'What was sent',
      caption:
        'Sent in configuration mode, in this order, one line at a time, with what the device answered.',
    };
  return {
    title: 'What was to be sent',
    caption: result.steps.some((step) => step.name === 'apply')
      ? 'No answer of the device was written down: how much of this it took is not known.'
      : 'None of it was sent to the device.',
  };
}

/**
 * The devices an undo can be asked for: the ones the change left changed, or
 * may have ({@link mayHoldTheChange}), with a backup of what they had before.
 * None on an undo: the engine does not undo an undo (to have the change back,
 * it is planned again), and none where nothing is worked out for the device
 * type. The engine's own rule (`rollback::undo_of`).
 */
export function rollbackCandidates(change: Change): string[] {
  if (change.undoes) return [];
  return change.targets
    .filter(
      (target) =>
        target.result?.before_version_id != null &&
        !noWayBack(target.plan) &&
        (target.result.state === 'applied' || mayHoldTheChange(target.result)),
    )
    .map((target) => target.device_id);
}

// ------------------------------------------------------------ the undo link

/** The change at the other end of an undo link, as far as it has been read. */
export type Linked =
  | { status: 'loading' }
  /** Deleted since. */
  | { status: 'missing' }
  | { status: 'unreadable'; message: string }
  | { status: 'found'; change: Pick<Change, 'id' | 'title' | 'state'> };

/** What a `changes.get` of the linked change came back with. */
export function linkedFrom(
  change: Pick<Change, 'id' | 'title' | 'state'> | undefined,
  error: { code?: string; message: string } | null | undefined,
): Linked {
  if (change) return { status: 'found', change };
  if (error) {
    return error.code === 'not_found'
      ? { status: 'missing' }
      : { status: 'unreadable', message: error.message };
  }
  return { status: 'loading' };
}

/**
 * Whether the undo named by `undone_by` is still waiting to be finished — the
 * engine refuses a second one meanwhile, so the screen does not offer it. Not
 * known yet counts as waiting: the offer appears once the undo has been read.
 */
export function openUndo(undo: Linked): boolean {
  if (undo.status === 'loading') return true;
  return undo.status === 'found' && !isFinished(undo.change.state);
}

export interface UndoNotice {
  /** `undo`: this change undoes the other one. `original`: the other one undoes this. */
  role: 'undo' | 'original';
  /** The other change's id, for the link. */
  id: string;
  headline: string;
  /** The other change's title, once it has been read. */
  linkText?: string;
  sentence: string;
  tone: 'info' | 'warn';
}

/** What the page of an undo says about itself, in the words of its state. */
function undoSentence(state: ChangeState): string {
  switch (state) {
    case 'draft':
      return 'Nothing has been sent. Plan it to work out, from what each device holds now, the commands that take it back to the configuration it had before that change; then read them, approve it and apply it like any other change.';
    case 'planned':
      return 'Nothing has been sent yet. The commands below were worked out from what each device holds now and take it back to the configuration it had before that change. Read them, then approve and apply it like any other change.';
    case 'approved':
      return 'Approved. Nothing has been sent yet: applying it backs each device up, sends these commands, checks the result and undoes them if it is not as predicted, like any other change.';
    case 'applying':
      return 'Being applied now, like any other change.';
    case 'applied':
      return 'Applied: the devices it names are back to the configuration they had before that change. An undo is not undone in turn: to have that change back, plan it again.';
    case 'cancelled':
      return 'Cancelled before it reached a device: the change it undoes still stands.';
    default:
      return 'It did not go through on every device: read each one below. Where it did not, the change it undoes still stands.';
  }
}

/**
 * The notices an undo link puts at the top of a change's page: on an undo,
 * which change it undoes and that nothing is sent before it is approved and
 * applied; on the original, where its undo is.
 */
export function undoNotices(change: Change, undoes: Linked, undoneBy: Linked): UndoNotice[] {
  const notices: UndoNotice[] = [];
  if (change.undoes) {
    const found = undoes.status === 'found' ? undoes.change : undefined;
    notices.push({
      role: 'undo',
      id: change.undoes,
      headline:
        undoes.status === 'missing'
          ? 'This change undoes another one, which has since been deleted'
          : 'This change undoes',
      linkText: found?.title,
      sentence:
        undoes.status === 'unreadable'
          ? `${undoSentence(change.state)} (The change it undoes could not be read: ${undoes.message})`
          : undoSentence(change.state),
      tone: isFinished(change.state) && change.state !== 'applied' ? 'warn' : 'info',
    });
  }
  if (change.undone_by && undoneBy.status === 'found') {
    const undo = undoneBy.change;
    const waiting = !isFinished(undo.state);
    notices.push({
      role: 'original',
      id: undo.id,
      headline: waiting
        ? 'An undo of this change is waiting:'
        : undo.state === 'applied'
          ? 'Undone by'
          : 'An undo of this change did not go through:',
      linkText: undo.title,
      sentence: waiting
        ? 'It is a change of its own and nothing has been sent from it: open it to read its commands, then approve and apply it.'
        : undo.state === 'applied'
          ? 'The devices it names were put back to the configuration they had before this change.'
          : 'Read it to see why. This change still stands on the devices it did not put back.',
      tone: waiting || undo.state === 'applied' ? 'info' : 'warn',
    });
  }
  if (change.undone_by && undoneBy.status === 'unreadable') {
    notices.push({
      role: 'original',
      id: change.undone_by,
      headline: 'This change has an undo',
      sentence: `It could not be read: ${undoneBy.message}`,
      tone: 'warn',
    });
  }
  return notices;
}

// ----------------------------------------------------------------- the stepper

/**
 * The pipeline in the order it runs, so a device that has only reached
 * "backup" still shows what is coming. `reconnect`, `guard`, `rollback` and
 * `disarm guard` only appear when the engine reports them.
 */
export const APPLY_STEPS = [
  'connect',
  'drift check',
  'snapshot',
  'backup',
  'arm guard',
  'apply',
  'verify',
  'disarm guard',
  'save',
  'final backup',
] as const;

export const STEP_LABEL: Record<string, string> = {
  connect: 'Connect',
  'drift check': 'Drift check',
  snapshot: 'Snapshot',
  backup: 'Backup',
  'arm guard': 'Arm dead-man switch',
  apply: 'Send',
  verify: 'Verify',
  rollback: 'Roll back',
  'way back': 'Not undone',
  /** On the change an undo put back, once that undo has been applied. */
  undone: 'Undone',
  reconnect: 'Reconnect',
  guard: 'Dead-man switch',
  'disarm guard': 'Disarm dead-man switch',
  save: 'Save',
  'final backup': 'Backup afterwards',
};

export function stepLabel(name: string): string {
  return STEP_LABEL[name] ?? name;
}

export type StepStatus = 'done' | 'failed' | 'running' | 'waiting';

export interface StepperRow {
  name: string;
  label: string;
  status: StepStatus;
  detail?: string;
  at?: number;
}

/**
 * The live stepper for one device: every step the engine has reported, in the
 * order it reported them, followed by the ones still to come while the device
 * is working. Nothing is invented — a step that has not happened is
 * "waiting", never "done".
 */
export function stepper(
  result: TargetResult | undefined,
  options: { guard?: boolean; noWayBack?: boolean } = {},
): StepperRow[] {
  const steps: Step[] = result?.steps ?? [];
  const running = result?.state === 'applying' || result === undefined;
  const rows: StepperRow[] = steps.map((step) => ({
    name: step.name,
    label: stepLabel(step.name),
    status: step.ok ? 'done' : 'failed',
    detail: step.detail,
    at: step.at,
  }));

  // While a device is still working, show what is still to come. Once it has
  // stopped, the steps that happened are the whole truth.
  if (!running) return rows;

  const reported = new Set(steps.map((step) => step.name));
  // A snapshot that could not read everything only leaves a check out.
  const failed = steps.some((step) => !step.ok && step.name !== 'snapshot');
  const upcoming = APPLY_STEPS.filter((name) => {
    if (reported.has(name)) return false;
    if (name === 'arm guard' || name === 'disarm guard') return options.guard === true;
    return true;
  });
  // Where nothing is worked out, a failure is followed by a last look only.
  if (failed && options.noWayBack) return rows;
  // After a failure the pipeline rolls back instead of carrying on.
  if (failed) return [...rows, { name: 'rollback', label: stepLabel('rollback'), status: 'running' }];

  const [next, ...rest] = upcoming;
  return [
    ...rows,
    ...(next === undefined ? [] : [{ name: next, label: stepLabel(next), status: 'running' as StepStatus }]),
    ...rest.map((name) => ({ name, label: stepLabel(name), status: 'waiting' as StepStatus })),
  ];
}

// -------------------------------------------------------------------- the diff

export interface DiffCounts {
  added: number;
  removed: number;
}

/** `+5 −2`, or nothing to show when the prediction is no different. */
export function diffCounts(plan: Plan | undefined): DiffCounts {
  return { added: plan?.diff.added ?? 0, removed: plan?.diff.removed ?? 0 };
}

/** A diff line's accessible prefix: screen readers must not rely on colour. */
export function diffTagLabel(line: DiffLine): string {
  switch (line.tag) {
    case '+':
      return 'added';
    case '-':
      return 'removed';
    case '@':
      return 'unchanged lines skipped';
    default:
      return 'unchanged';
  }
}

/**
 * The predicted configuration, as far as the diff shows it: the context and
 * added lines, with a marker where unchanged lines were left out. This is the
 * engine's own prediction re-read, never a re-computation of it.
 */
export function predictedLines(plan: Plan): string[] {
  return plan.diff.lines
    .filter((line) => line.tag !== '-')
    .map((line) => (line.tag === '@' ? '…' : line.text));
}
