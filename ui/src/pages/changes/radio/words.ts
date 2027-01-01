/**
 * What a radio change says, in words.
 *
 * The Changes page was written for configuration lines, and most of its
 * sentences are untrue of a radio: "nothing was left changed on the devices
 * that failed" is the wrong thing to read about a link that did not come
 * back. So every sentence that depends on the kind of radio change is made
 * here, from the plan and nothing else, and is pure so that it can be tested
 * without a screen (`docs/dev/spec-radio.md`, "The interface").
 *
 * No wait or limit is taken from the settings or repeated from memory: a lab
 * link's are not a real link's, and only the plan knows which it was given.
 */

import type {
  Change,
  ChangeState,
  Channel,
  Intent,
  Plan,
  RadioIntent,
  RadioPlan,
  RadioReachValue,
  RadioVerify,
  RiskLevel,
  Target,
  TargetResult,
  TargetState,
} from '@/api/types/changes';
import type { StatusTone } from '@/design/tone';
import { formatCount, formatDuration } from '@/lib/format';
import {
  RISK_LABEL,
  TARGET_STATE_LABEL,
  targetStateTone,
  type Linked,
  type StepperRow,
  type UndoNotice,
} from '../change';
import type { Underway } from '../live';

export type RadioStep = RadioPlan['step'];

const STEP_OF: Record<RadioIntent['type'], RadioStep> = {
  radio_prepare: 'prepare',
  radio_retune: 'retune',
  radio_survey: 'survey',
  radio_guard_drill: 'drill',
  radio_guard_remove: 'guard_remove',
};

function radioIntent(intent: Intent): RadioIntent | undefined {
  return intent.type in STEP_OF ? (intent as RadioIntent) : undefined;
}

/** Which kind of radio change a target is, planned or not; nothing for any other change. */
export function radioStep(target: Pick<Target, 'intent' | 'plan'>): RadioStep | undefined {
  if (target.plan?.radio) return target.plan.radio.step;
  const intent = radioIntent(target.intent);
  return intent && STEP_OF[intent.type];
}

/** One MAC address, however its two writers punctuate it. */
export function sameMac(one: string | undefined, other: string | undefined): boolean {
  if (!one || !other) return false;
  const bare = (mac: string) => mac.toLowerCase().replace(/[^0-9a-f]/g, '');
  return bare(one) !== '' && bare(one) === bare(other);
}

/** The other end of the link, as far as this change knows it. */
export interface PeerEnd {
  /** How a sentence names it: its inventory name, or the radio's MAC. */
  name: string;
  deviceId?: string;
  mac?: string;
  /** Nocturne reads it while the change runs. Otherwise it is judged by what the written device reports. */
  read: boolean;
}

/** One radio target with everything its sentences need. */
export interface RadioFacts {
  step: RadioStep;
  deviceId: string;
  /** The written device's name. */
  device: string;
  lab: boolean;
  intent?: RadioIntent;
  /** The radio's interface; not known for the removal of a revert until it is planned. */
  interface?: string;
  peer: PeerEnd;
  plan?: RadioPlan;
  verify?: RadioVerify;
  /** A move or a longer list that is planned and has nothing to send: the device already has what was asked for. */
  nothing: boolean;
  /**
   * The engine refuses to apply this plan as things stand: not all it rests on
   * has met a real device, and the setting that lets such a plan through is
   * off now, whatever it was when this was planned.
   */
  heldBack: boolean;
}

/**
 * Nothing for a target that is not a radio change. `writesAllowed`: the
 * setting `changes.allow_unverified_writes`, where it has been read.
 */
export function radioFacts(
  change: Pick<Change, 'options' | 'radio'>,
  target: Pick<Target, 'device_id' | 'intent' | 'plan'>,
  names: ReadonlyMap<string, string>,
  lab: boolean,
  writesAllowed?: boolean,
): RadioFacts | undefined {
  const step = radioStep(target);
  if (!step) return undefined;
  const intent = radioIntent(target.intent);
  const plan = target.plan?.radio ?? undefined;
  return {
    step,
    deviceId: target.device_id,
    device: names.get(target.device_id) ?? target.device_id,
    lab,
    intent,
    interface: plan?.interface || (intent && 'interface' in intent ? intent.interface : undefined),
    peer: peerOf(change, intent, plan, names),
    plan,
    verify: change.options.verify?.radio ?? undefined,
    nothing: (step === 'prepare' || step === 'retune') && target.plan != null && sendsNothing(target.plan),
    heldBack: target.plan != null && target.plan.maturity !== 'verified' && writesAllowed === false,
  };
}

/** No line anywhere in a plan: one that only arms its dead-man sends something all the same. */
function sendsNothing({ commands, radio }: Plan): boolean {
  return radio != null && commands.length + radio.operate.length + (radio.guard?.arm.length ?? 0) === 0;
}

function peerOf(
  change: Pick<Change, 'radio'>,
  intent: RadioIntent | undefined,
  plan: RadioPlan | undefined,
  names: ReadonlyMap<string, string>,
): PeerEnd {
  const witness = plan?.witness;
  if (witness) {
    return {
      name: names.get(witness.device_id) ?? witness.device_id,
      deviceId: witness.device_id,
      mac: witness.mac,
      read: witness.manageable,
    };
  }
  const mac = intent && 'peer_mac' in intent ? intent.peer_mac : undefined;
  if (!mac) return { name: 'the other end', read: false };
  // A move home names no witness, and a draft has no plan yet. Whose radio
  // that MAC is, is then only what the proposer believes: good enough for a
  // name, and for nothing the engine decides.
  const believed = believedEnd(change.radio?.ends, mac, names);
  return { name: believed?.name ?? `the radio ${mac}`, deviceId: believed?.deviceId, mac, read: false };
}

/** The proposer's link end with this MAC, when it is a device of the inventory. */
function believedEnd(
  ends: unknown,
  mac: string,
  names: ReadonlyMap<string, string>,
): { deviceId: string; name: string } | undefined {
  if (!Array.isArray(ends)) return undefined;
  for (const end of ends as unknown[]) {
    if (typeof end !== 'object' || end === null) continue;
    const { device_id: deviceId, mac: own } = end as Record<string, unknown>;
    if (typeof deviceId !== 'string' || typeof own !== 'string' || !sameMac(own, mac)) continue;
    const name = names.get(deviceId);
    if (name !== undefined) return { deviceId, name };
  }
  return undefined;
}

/** The peer at the start of a sentence. A device's own name is never touched. */
export function startPeer(peer: PeerEnd): string {
  return peer.name.startsWith('the ') ? `The ${peer.name.slice(4)}` : peer.name;
}

// ------------------------------------------------------------------- figures

/** `5795/40`: the centre and the width. */
export function channelText(channel: Channel): string {
  return `${channel.control_mhz + channel.offset_mhz}/${channel.width_mhz}`;
}

/**
 * The channel with its control frequency, where the two differ. The lines of
 * a plan set the control frequency, so without it `5805/40` beside
 * `frequency=5795` reads as a mistake.
 */
export function channelInFull(channel: Channel): string {
  return channel.offset_mhz === 0
    ? channelText(channel)
    : `${channelText(channel)} (control ${channel.control_mhz})`;
}

/** `5745, 5795 MHz` */
export function frequencies(mhz: readonly number[]): string {
  return `${mhz.join(', ')}\u00a0MHz`;
}

/** The figure in seconds, as the plan is bound to it, and from two minutes on in minutes too. */
export function inSeconds(value: number): string {
  const exact = `${formatCount(value)}\u00a0s`;
  return value >= 120 ? `${exact} (${formatDuration(value * 1000)})` : exact;
}

// --------------------------------------------------------------------- kinds

/**
 * How many things in the plan the device's name is typed for. Once it has
 * been typed, that is a fact about the approval and nothing left to do.
 */
export function hitsText(count: number, change: Pick<Change, 'approval'>): string {
  return change.approval ? `${count} confirmed by name` : `${count} to confirm by name`;
}

/** The kind of change, for a badge. */
export function kindLabel({ step, plan }: Pick<RadioFacts, 'step' | 'plan'>): string {
  switch (step) {
    case 'retune':
      return plan?.home ? 'Move home' : 'Channel move';
    case 'prepare':
      return 'Scan list';
    case 'survey':
      return 'Survey';
    case 'drill':
      return 'Test of the revert';
    case 'guard_remove':
      return 'Removal of a revert';
  }
}

/** The channel a retune goes to: the plan's, or what was asked for while there is none. */
export function goalOf(facts: RadioFacts): Channel | undefined {
  return facts.plan?.to ?? (facts.intent?.type === 'radio_retune' ? facts.intent.to : undefined);
}

/** What the change does, in one sentence. */
export function whatItDoes(facts: RadioFacts): string {
  const { step, device, intent, plan } = facts;
  const radio = facts.interface ? `${facts.interface} of ${device}` : `the radio of ${device}`;
  switch (step) {
    case 'retune': {
      const to = goalOf(facts);
      const goal = to ? channelInFull(to) : 'another channel';
      const from = plan?.from ? ` from ${channelInFull(plan.from)}` : '';
      return plan?.home
        ? `Moves ${radio}${from} back to ${goal}, the channel this link left last.`
        : `Moves ${radio}${from} to ${goal}.`;
    }
    case 'prepare':
      return intent?.type === 'radio_prepare'
        ? `Makes sure that ${radio} looks for its master on ${frequencies(intent.add)}.`
        : `Adds to the list of frequencies ${radio} looks on.`;
    case 'survey':
      return `Has ${radio} listen for what else is on the air${
        intent?.type === 'radio_survey' ? `, with the survey “${intent.survey}”` : ''
      }.`;
    case 'drill':
      return `Tests the dead-man on ${device}: arms a revert that changes nothing, lets it run, and records when it ran and what it did.`;
    case 'guard_remove':
      return intent?.type === 'radio_guard_remove'
        ? `Removes ${intent.name}, a revert that was left armed on ${device}.`
        : `Removes a revert that was left armed on ${device}.`;
  }
}

/** Why a plan has no lines. */
export function nothingToSend({ step, device, intent }: RadioFacts): string {
  return step === 'prepare' && intent?.type === 'radio_prepare'
    ? `The list on ${device} holds ${frequencies(intent.add)} already, so this plan sends nothing.`
    : `${device} already has what this change asks for, so this plan sends nothing.`;
}

/** What the change does to the link, as far as the plan can tell. */
export function linkEffect(facts: RadioFacts): string | undefined {
  const { step, device, peer, plan } = facts;
  if (!plan) return undefined;
  if (facts.nothing) return nothingToSend(facts);
  const channel = plan.to ? channelText(plan.to) : 'the new channel';
  switch (step) {
    case 'retune':
      return plan.home
        ? `The link may be down already. If it is up, it goes down until ${peer.name} finds ${device} on ${channel}, and sessions and routing adjacencies across this link will be torn down and rebuilt.`
        : `The link goes down when the frequency is set and stays down until ${peer.name} finds ${device} on ${channel}. Sessions and routing adjacencies across this link will be torn down and rebuilt.`;
    case 'prepare':
      if (plan.link_effect === 'none') return 'The link stays up.';
      return plan.link_effect === 'down'
        ? 'The link drops while the list changes and forms again on the channel it is on now.'
        : 'Whether changing the list restarts this radio is not known. If it does, the link drops and forms again on the channel it is on now.';
    case 'survey': {
      const effect = {
        none: 'The link stays up while the radio listens.',
        down: 'The radio leaves its channel to listen, so the link is down while the survey runs.',
        unknown: 'Whether the link stays up while the radio listens is not known: count on it being down.',
      }[plan.link_effect];
      return `${effect} No revert protects a survey: it changes no configuration.`;
    }
    case 'drill':
      return plan.link_effect === 'none'
        ? 'Nothing touches the radio, so the link stays up.'
        : 'Setting a radio to the value it already has may restart it. Whether it does on this device is what this test records.';
    case 'guard_remove':
      return 'Nothing on the radio is changed, so the link stays as it is.';
  }
}

// --------------------------------------------------------------------- reach

export const REACH_LABEL: Record<RadioReachValue, string> = {
  direct: 'Reached directly',
  through_link: 'Reached through its own link',
  behind_link: 'Reached across another link',
  unknown: 'The way is not known',
};

/** Not direct is never good news here; a missing fact is not a fault. */
export const REACH_TONE: Record<RadioReachValue, StatusTone> = {
  direct: 'ok',
  through_link: 'warn',
  behind_link: 'warn',
  unknown: 'idle',
};

export function reachSentence(value: RadioReachValue, device: string, via: string | undefined): string {
  switch (value) {
    case 'direct':
      return `No radio link lies between Nocturne and ${device}, as far as the walk below could see.`;
    case 'through_link':
      return `Nocturne talks to ${device} across the link this change touches${via ? ` (${via})` : ''}: while that link is down, ${device} cannot be reached.`;
    case 'behind_link':
      return `The way to ${device} crosses ${via ?? 'another radio link'}: while that link is down, ${device} cannot be reached.`;
    case 'unknown':
      return `A fact is missing, and the walk below ends where it is. Until it is known, ${device} is treated as if it were reached across a link.`;
  }
}

// -------------------------------------------------------------------- states

/**
 * The steps that send something to the device: once one was tried, a failure
 * may have left a trace. `apply` is what the engine writes, of any change, for
 * what nobody lived to write down when Nocturne was closed (`db::interrupted`).
 */
const SENDING = new Set(['arm', 'armed', 'set', 'survey', 'drill', 'guard_remove', 'apply']);

/**
 * Whether the record shows that anything was sent, or was tried; `undefined`
 * where there is no record. One without a single step is none: every change
 * that is tried has at least the step it stopped at. A device that was
 * skipped was not touched, and has none for that reason.
 */
export function anythingSent(
  result: (Pick<TargetResult, 'sent' | 'steps'> & { state?: TargetState }) | undefined,
): boolean | undefined {
  if (!result) return undefined;
  if (result.sent.length > 0) return true;
  if (result.state === 'skipped') return false;
  return result.steps.length > 0 ? result.steps.some((step) => SENDING.has(step.name)) : undefined;
}

/**
 * What the state of a radio change means for the person reading it.
 * `lapsed`: its plan is too old to be used. `how`: what is known of a change
 * that is being applied.
 */
export function stateSentence(
  state: ChangeState,
  facts: RadioFacts,
  result: TargetResult | undefined,
  { lapsed = false, how = 'known' }: { lapsed?: boolean; how?: Underway['status'] } = {},
): string {
  const { step, device, plan } = facts;
  switch (state) {
    case 'draft':
      return 'Nothing has been worked out yet. Planning reads the radios, works out the exact lines and the way back, and sends nothing.';
    case 'planned':
      if (lapsed) return 'Nothing has been sent, and the plan has lapsed: plan it again before it is approved.';
      return facts.nothing
        ? `${nothingToSend(facts)} The change can be cancelled.`
        : 'Nothing has been sent. Read the plan below, then approve it.';
    case 'approved':
      return lapsed
        ? 'It was approved, but the plan has lapsed since. Nothing has been sent: plan it again, and approve the new plan.'
        : 'Approved and bound to this exact plan. Nothing has been sent yet.';
    case 'applying':
      if (how === 'interrupted') return 'It was stopped in the middle, and what became of it is not known yet.';
      return `Being applied now.${how === 'known' ? ' The steps below fill in as they happen.' : ''}`;
    case 'applied':
      return doneSentence(facts);
    case 'failed': {
      const sent = anythingSent(result);
      if (sent === undefined) {
        return `It failed, and there is no record of what was sent. Read ${device} before anything else is done.`;
      }
      return sent
        ? 'It did not end as planned, and something may be left for a person to do. Read below how it ended.'
        : 'It was stopped before anything was sent. Read below why.';
    }
    case 'rolled_back':
      if (step === 'retune' && plan?.from) return `Put back: ${device} is on ${channelText(plan.from)} again.`;
      if (step === 'prepare') return `Put back: the list on ${device} reads as it did before.`;
      return 'Put back: nothing was left changed.';
    case 'cancelled':
      return 'Cancelled. Nothing on the radio was changed.';
    case 'partially_applied':
      return 'It was not carried out in full. Read below how it ended.';
  }
}

function doneSentence({ step, plan, device, nothing }: RadioFacts): string {
  if (nothing) return `Done: ${device} had what was asked for already, and nothing was sent.`;
  switch (step) {
    case 'retune':
      return `Done: the link was verified on ${plan?.to ? channelText(plan.to) : 'the new channel'}, and the dead-man was removed.`;
    case 'prepare':
      return 'Done: the list reads back as planned.';
    case 'survey':
      return 'Done: the survey ran, and the link is back on its channel.';
    case 'drill':
      return 'Done: the revert ran when it should and did what it should.';
    case 'guard_remove':
      return 'Done: a read shows that the revert is gone.';
  }
}

/**
 * How a radio change that was being applied ended, for the word said about it
 * in passing. The one for configuration counts devices, and calls a change the
 * device took back itself "rolled back on 0".
 */
export function radioOutcome(
  change: Pick<Change, 'state' | 'targets'>,
  facts: RadioFacts,
): { title: string; detail?: string; tone: 'ok' | 'warn' | 'crit' } {
  const result = change.targets[0]?.result ?? undefined;
  const title = stateSentence(change.state, facts, result);
  // Applied, with an error: something is left for a person to do.
  if (change.state === 'applied' && !result?.error) return { title, tone: 'ok' };
  const mild = change.state === 'applied' || change.state === 'rolled_back' || change.state === 'cancelled';
  return { title, detail: result?.error ?? undefined, tone: mild ? 'warn' : 'crit' };
}

/**
 * The state of the device, beside its name. Where the change was put back, a
 * dead-man that ran is how it ended. Under any other ending nobody has seen it
 * run, and the word is the one every change has for a switch that is armed.
 */
export function deviceState(
  state: TargetState,
  change: ChangeState,
  how: Underway['status'] = 'known',
): { tone: StatusTone; label: string } | undefined {
  const underWay = state === 'pending' || state === 'applying';
  if (underWay && how === 'interrupted') return { tone: 'warn', label: 'Interrupted' };
  // Until the engine is done with a device its record says `pending` or
  // `applying`, and not which of its steps it is at: "waiting" is true only
  // where no step is known to have been reported.
  if (state === 'pending' && how === 'reading') return undefined;
  if (underWay && how === 'unreadable') return { tone: 'idle', label: 'Not known' };
  const label =
    state === 'guard_fired' && change === 'rolled_back'
      ? 'Put back by the device'
      : state === 'rolled_back'
        ? 'Put back'
        : TARGET_STATE_LABEL[state];
  return { tone: targetStateTone(state), label };
}

/** Where a change stands while it runs, for the banner above it. */
export function nowSentence(rows: readonly StepperRow[], { device, peer, plan }: RadioFacts, how: Underway): string {
  if (how.status === 'reading') return 'Reading how far it is.';
  if (how.status === 'unreadable') return `How far it is could not be read: ${how.why}`;
  if (how.status === 'interrupted') {
    // The rule the engine starts with. Whether it is at it now, or will be when
    // Nocturne is started again, is not told.
    const ends = peer.read ? `${device} and ${peer.name}` : device;
    const wait = plan?.guard ? ', waits until a dead-man that is still armed has run,' : '';
    return `${how.why.charAt(0).toUpperCase()}${how.why.slice(1)}. When Nocturne starts, it reads ${ends} again${wait} and records here how the change ended.`;
  }
  const at = rows.find((row) => row.status === 'running');
  return at
    ? `Now at “${at.label}”${at.detail ? `: ${at.detail}` : ''}.`
    : `The steps on ${device} fill in below as they happen.`;
}

/** What planning reads, for the banner while it runs. */
export function planningSentence(facts: RadioFacts): string {
  return facts.step === 'guard_remove'
    ? `Reading ${facts.device}, to see whether the revert is still armed there. Nothing is changed.`
    : 'Reading the radios at both ends of this link, where they can be read, and the devices on the way to them. Nothing is changed.';
}

/** What approving means. The sentence that binds it to the plan is the approve bar's own. */
export function approveSentence(facts: RadioFacts, risk: RiskLevel | undefined): string {
  const { step, device, peer, plan } = facts;
  if (facts.nothing) return `${nothingToSend(facts)} Approving it changes nothing on ${device}.`;
  const at = risk ? ` at ${RISK_LABEL[risk].toLowerCase()}` : '';
  // After a clause of its own the risk would read as part of that clause.
  const andAt = at && `,${at}`;
  switch (step) {
    case 'retune': {
      const to = goalOf(facts);
      const where = to ? channelText(to) : 'the new channel';
      const down = plan ? ` The link can be down for up to ${inSeconds(plan.outage_worst_s)}.` : '';
      // What cannot be read is what the person states by approving.
      const looks =
        plan && !plan.home && !peer.read
          ? ` ${startPeer(peer)} cannot be read: by approving you state that it looks on ${where}.`
          : '';
      return `Approving lets Nocturne move ${device} ${plan?.home ? 'back ' : ''}to ${where}${at}.${down}${looks}`;
    }
    case 'prepare':
      return `Approving lets Nocturne add to the list of frequencies ${device} looks on${andAt}. Every entry makes each later reconnection of this link a little slower, for good: Nocturne never takes one out again.`;
    case 'survey':
      return `Approving lets Nocturne run a survey on ${device}${at}${
        plan && plan.link_effect !== 'none' ? ', with the link down while it runs' : ''
      }.`;
    case 'drill':
      return `Approving lets Nocturne arm a revert on ${device} and wait until it has run${andAt}.`;
    case 'guard_remove':
      return `Approving lets Nocturne remove the revert from ${device}${at}. That cannot be undone.`;
  }
}

/** What applying will do, for the bar with the Apply button. */
export function applySentence(facts: RadioFacts): string {
  const { step, device, peer, plan } = facts;
  if (facts.nothing) return `Applying reads ${device} again and sends nothing.`;
  const again =
    step === 'retune' && plan?.home
      ? `Applying reads ${device} again and stops if anything differs from this plan`
      : 'Applying reads the radios again and stops if anything differs from this plan';
  switch (step) {
    case 'retune': {
      const to = goalOf(facts);
      return `${again}. It arms the dead-man on ${device}, sets ${to ? channelText(to) : 'the channel'} and gives ${peer.name} ${plan ? inSeconds(plan.follow_deadline_s) : 'its time'} to follow. If the link is not verified, ${plan?.from ? channelText(plan.from) : 'the old channel'} is set again.`;
    }
    case 'prepare':
      return `${again}. It sets the new list and reads it back. If it does not read as planned, the old list is put back.`;
    case 'survey':
      return `${again}. It runs the survey and waits until the link is back on its channel.`;
    case 'drill':
      return `${again}. It arms the revert, waits until it has run, and checks when it ran and what it did.`;
    case 'guard_remove':
      return `Applying sends the one line that removes the revert, then reads ${device} to see that it is gone.`;
  }
}

/** What happens to a change that is stopped while it is being applied. */
export function stopSentence(facts: RadioFacts): string {
  const { step, device, plan } = facts;
  switch (step) {
    case 'retune':
      return `Until the frequency is set, the dead-man is removed again and nothing has changed. After that Nocturne does not stop where it is: it sets ${plan?.from ? channelText(plan.from) : 'the old channel'} again and waits for the link to come home${plan ? `, for up to ${inSeconds(plan.return_deadline_s)}` : ''}.`;
    case 'prepare':
      return `Until the list is set, nothing has changed. After that Nocturne does not stop where it is: it puts the old list back and reads ${device} again.`;
    case 'survey':
      return 'Until the survey starts, nothing has been sent. Once it runs, no command stops it: the radio finishes listening by itself, and Nocturne checks that the link is back.';
    case 'drill':
      return `The revert under test is removed again, and ${device} is read to see that it is gone. It never sets anything but what the radio already has.`;
    case 'guard_remove':
      return 'It is a single line: either it has been sent or it has not. Nothing after it changes the device.';
  }
}

/** Why a change has no way back; nothing for a retune that has one. */
export function noUndo(facts: RadioFacts, change?: Pick<Change, 'targets'>): string | undefined {
  const { step, intent } = facts;
  if (facts.nothing) return 'There is nothing to undo: nothing was sent.';
  switch (step) {
    case 'retune':
      return change && throughRadar(change)
        ? 'Nocturne does not move this link back: the channel it left is a radar channel, or one whose radar status is not known.'
        : undefined;
    case 'prepare':
      return `Nocturne does not take entries out of a slave’s list${
        intent?.type === 'radio_prepare' ? `; this change adds ${frequencies(intent.add)}` : ''
      }. Once applied, they are taken out by hand or not at all.`;
    case 'survey':
      return 'There is nothing to undo: a survey changes no configuration.';
    case 'drill':
      return 'There is nothing to undo: the test sets nothing the radio does not already have.';
    case 'guard_remove':
      return 'Cannot be undone: Nocturne does not put back a revert nobody planned.';
  }
}

/** The question before the way back of a retune is planned. */
export function undoQuestion(facts: RadioFacts): { title: string; description: string } {
  const { device, plan } = facts;
  const back = plan?.from ? channelText(plan.from) : 'the channel it left';
  return {
    title: `Plan the way back for ${device}?`,
    description: `Nocturne works out a move of ${device} back to ${back}, the channel this change left. Only the channel moves: nothing else on the device is touched. It becomes a new change, opened next: nothing is sent until it is approved and applied, and it takes the link down like any other move.`,
  };
}

/** What the two pages of an undone retune say about each other. */
export function undoSentence(role: 'undo' | 'original', state: ChangeState, facts: RadioFacts): string {
  const { device, plan } = facts;
  // On the undo the way back is where it goes; on the original, where it came from.
  const home = role === 'undo' ? goalOf(facts) : plan?.from;
  const back = home ? channelText(home) : 'the channel it had';
  if (role === 'original') {
    switch (state) {
      case 'applied':
        return `It moved ${device} back to ${back}. Nothing else on the device was touched.`;
      case 'failed':
      case 'rolled_back':
      case 'partially_applied':
      case 'cancelled':
        return 'Read it to see why. This change still stands.';
      default:
        return `It moves ${device} back to ${back}. It is a change of its own and nothing has been sent from it: open it to read its plan, then approve and apply it.`;
    }
  }
  switch (state) {
    case 'draft':
      return `It moves ${device} back to ${back}, and that is not replaced by hand. Nothing has been sent: plan it, read the plan, then approve and apply it like any other radio change.`;
    case 'planned':
    case 'approved':
      return `It moves ${device} back to ${back}, and that is not replaced by hand. Nothing has been sent yet.`;
    case 'applying':
      return `It is moving ${device} back to ${back} now.`;
    case 'applied':
      return `${device} is back on ${back}. Nothing else on the device was touched. An undo is not undone in turn: to move the link again, propose the move again.`;
    case 'cancelled':
      return 'Cancelled before the radio was changed: the change it undoes still stands.';
    default:
      return 'It did not end as planned: read below how it ended. Until the radio is back on that channel, the change it undoes still stands.';
  }
}

/**
 * The notices of an undo link in the words of a retune. The ones made for
 * configuration say that a device goes back to what it held before; here only
 * the channel moves.
 */
export function radioNotices(
  notices: readonly UndoNotice[],
  facts: RadioFacts,
  own: ChangeState,
  linked: { undoes: Linked; undoneBy: Linked },
): UndoNotice[] {
  return notices.map((notice) => {
    if (notice.role === 'undo') {
      const unread =
        linked.undoes.status === 'unreadable'
          ? ` (The change it undoes could not be read: ${linked.undoes.message})`
          : '';
      return { ...notice, sentence: `${undoSentence('undo', own, facts)}${unread}` };
    }
    return linked.undoneBy.status === 'found'
      ? { ...notice, sentence: undoSentence('original', linked.undoneBy.change.state, facts) }
      : notice;
  });
}

/**
 * Whether the way back of a retune is offered. The engine refuses one to a
 * radar channel or one whose status is not known, and the plan already said
 * so when it was approved.
 */
export function canUndo(facts: RadioFacts, change: Pick<Change, 'state' | 'undoes' | 'targets'>): boolean {
  return (
    facts.step === 'retune' &&
    !facts.nothing &&
    change.state === 'applied' &&
    !change.undoes &&
    !throughRadar(change)
  );
}

function throughRadar(change: Pick<Change, 'targets'>): boolean {
  return change.targets.some((target) =>
    target.plan?.protected_hits.some((hit) => hit.kind === 'radio_return_through_radar'),
  );
}

// ----------------------------------------------------------- what was checked

/** The names the profile gives its operations, in words. */
const OPERATION: Record<string, string> = {
  allowed: 'the list of permitted channels, with its radar marks and power limits',
  effective_scan_list: 'the list a radio really walks',
  config_check: 'the shape of this radio’s line in the configuration',
  single_peer: 'whether the master serves this one station only',
  set_channel: 'the line that sets the channel',
  set_scan: 'the line that sets the scan list',
  scan: 'the survey, and what is read out of its output',
  guard: 'the dead-man on the device',
  reads: 'the reads of the radio itself',
  radio: 'the read of the radio itself',
  radio_peers: 'the read of the stations registered with it',
};

/** What an unverified operation or read is; one this screen has no word for keeps its own. */
export function operationWords(name: string): string {
  return OPERATION[name] ?? name;
}

/** Said before anybody signs a plan the engine would only refuse once it is to be applied. */
export const HELD_BACK =
  'As things stand Nocturne refuses to apply this plan: the installation-wide setting “allow unverified writes” (changes.allow_unverified_writes) is off.';

/**
 * The setting that opens one unverified write opens them all, and the plan has
 * to say so. Nothing where it needs none.
 */
export function settingSentence(state: ChangeState, { plan, heldBack }: RadioFacts): string | undefined {
  const ahead = state === 'draft' || state === 'planned' || state === 'approved';
  if (ahead && heldBack) {
    return `${HELD_BACK} Turned on, it also opens the unverified writes of every other device type.`;
  }
  if (!plan?.setting_opened) return undefined;
  return `This plan ${ahead ? 'can' : 'could'} be applied only because the installation-wide setting “allow unverified writes” ${ahead ? 'is' : 'was'} on; that setting also opens the unverified writes of every other device type.`;
}

/** A text of the engine's that ends a sentence here. It may have closed it itself, or not. */
export function asSentence(text: string): string {
  const said = text.trimEnd();
  return said === '' || /[.!?]$/.test(said) ? said : `${said}.`;
}

/**
 * Text that came over the air or from a device's own configuration, made safe
 * to stand in a line: a network's name can hold characters that turn the
 * direction of the text after it, or that cannot be seen at all. (The
 * Operations page's `visibleText` is for recorded screens and keeps the
 * characters of no width; in the name of a network they are there to deceive.)
 */
export function airText(text: string): string {
  return text.replace(
    /[\u0000-\u001f\u007f-\u009f\u061c\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]/g,
    '\ufffd',
  );
}
