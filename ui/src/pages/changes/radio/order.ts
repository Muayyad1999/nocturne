/**
 * A radio change step by step: before it runs, what will be done on which
 * device with which lines; while it runs, where it is.
 *
 * The order is the specification's ("The order, exactly"). The lines, the
 * read that confirms them and every wait are the plan's, and each line the
 * plan holds is shown whatever the engine files it under: a line this view
 * did not expect still ends up in the last step rather than out of sight.
 */

import type { Plan, RadioPlan, TargetResult } from '@/api/types/changes';
import type { StepperRow } from '../change';
import { stepLabel } from '../change';
import { anythingSent, channelText, inSeconds, noUndo, startPeer, type RadioFacts } from './words';

export interface OrderStep {
  id: string;
  /** The device it runs on, or both. */
  on: string;
  title: string;
  text: string;
  /** Exactly what is sent, in this order. */
  lines?: readonly string[];
  /** The read that has to confirm it before anything else happens. */
  read?: string;
  /** The longest it may take, in seconds. */
  within_s?: number;
  /** A step this kind of change usually has, left out here for the reason its text gives. */
  leftOut?: boolean;
}

/** What is done, and sent, when the change is not confirmed. */
export interface Fallback {
  title: string;
  text: string;
  lines: readonly string[];
}

type Guard = NonNullable<RadioPlan['guard']>;

/** `nocturne-guard-<change id>-1`: the stage of a test of the revert a line belongs to. */
function stageOf(line: string): 1 | 2 | undefined {
  const found = /nocturne-guard-[a-z2-7]{16}-([12])/.exec(line);
  return found ? (found[1] === '1' ? 1 : 2) : undefined;
}

/**
 * Whether a test of the revert has its second stage, which sets the radio to
 * its own values. The names of the reverts say so; where they carry no stage,
 * a test that can touch the link is one that has it.
 */
export function hasSecondStage(radio: RadioPlan): boolean {
  const stages = [radio.guard?.name ?? '', ...(radio.guard?.arm ?? [])].map(stageOf);
  if (stages.includes(2)) return true;
  if (stages.includes(1)) return false;
  return radio.link_effect !== 'none';
}

/** Both ends by name, or the one that is read. */
function both(facts: RadioFacts): string {
  return facts.peer.read ? `${facts.device} and ${facts.peer.name}` : facts.device;
}

/**
 * The longest the plan gives a step, in seconds; nothing for one it sets no
 * limit for. `again`: the second run of a test, which may interrupt the link.
 */
function limitOf(name: string, { step, plan }: RadioFacts, again = false): number | undefined {
  if (!plan) return undefined;
  switch (name) {
    case 'follow':
      return step === 'prepare' ? plan.follow_deadline_s + plan.management_return_s : plan.follow_deadline_s;
    case 'management':
    case 'witness':
      return plan.management_return_s;
    case 'verify':
      return step === 'survey' ? plan.return_deadline_s : undefined;
    case 'home':
      return plan.return_deadline_s;
    case 'drill':
      if (!plan.guard) return undefined;
      // The radio may restart, and a device behind its own link answers only
      // some time after that link is back.
      return again
        ? plan.guard.delay_s +
            plan.return_deadline_s +
            (plan.reach.value === 'direct' ? 0 : plan.management_return_s)
        : plan.guard.delay_s;
    default:
      return undefined;
  }
}

/** The steps of a planned radio change, in the order they run. */
export function orderOf(facts: RadioFacts, plan: Plan): OrderStep[] {
  const radio = facts.plan;
  if (!radio) return [];
  const steps = facts.nothing ? [] : [before(facts), ...body(facts, plan, radio), after(facts)];

  const shown = new Set(steps.flatMap((step) => [...(step.lines ?? []), ...(step.read ? [step.read] : [])]));
  const guard = radio.guard ?? undefined;
  const missed = [
    ...plan.commands,
    ...radio.operate,
    ...(guard ? [...guard.arm, guard.check] : []),
    // A test's removal is only sent when it is stopped: `fallbackOf` has it.
    ...(guard && facts.step !== 'drill' ? guard.disarm : []),
  ].filter((line) => line !== '' && !shown.has(line));
  if (missed.length > 0) {
    steps.push({
      id: 'also',
      on: facts.device,
      title: 'Also in this plan',
      text: 'Lines this view has no place for. They are part of what is approved.',
      lines: [...new Set(missed)],
    });
  }
  return steps;
}

function before(facts: RadioFacts): OrderStep {
  return {
    id: 'before',
    on: both(facts),
    title: 'Before anything is sent',
    text: `One radio change at a time: Nocturne takes the lock and holds ${both(facts)}, so that no backup and no monitor read gets in between. It looks for reverts left armed, reads everything again and compares it with this plan, checks the configuration for drift, backs up ${facts.device}, opens a maintenance window and notes ${facts.plan?.home ? `whether ${facts.peer.name} is registered` : 'the signal'}, the uptime and the clock. If any of this fails, the change ends with nothing sent.`,
  };
}

function after(facts: RadioFacts): OrderStep {
  const kept: Record<RadioFacts['step'], string> = {
    retune: 'the times this link needed are kept for its next plan',
    prepare: 'the change ends',
    survey: 'what was heard is kept with this change',
    drill: 'the result is kept as the proof that the dead-man works here, with this software and this login',
    guard_remove: 'the change ends',
  };
  return {
    id: 'after',
    on: both(facts),
    title: 'Back up, and let go',
    text: `A last backup is taken, ${facts.peer.read ? 'both devices are' : `${facts.device} is`} released, and ${kept[facts.step]}.`,
  };
}

function body(facts: RadioFacts, plan: Plan, radio: RadioPlan): OrderStep[] {
  const { step, device, peer } = facts;
  const guard = radio.guard ?? undefined;
  const from = radio.from ? channelText(radio.from) : 'the old channel';
  const to = radio.to ? channelText(radio.to) : 'the new channel';
  const ofGuard = new Set(guard ? [...guard.arm, ...guard.disarm] : []);
  const own = plan.commands.filter((line) => !ofGuard.has(line));
  const run = radio.operate.filter((line) => !own.includes(line));

  switch (step) {
    case 'retune':
      return [
        ...(guard ? [arm(facts, guard, `sets ${from} again`)] : []),
        {
          id: 'set',
          on: device,
          title: 'Set the frequency',
          text: radio.home
            ? `If the link is up, it goes down here. The wait for ${peer.name} begins.`
            : `The link goes down here, and the wait for ${peer.name} begins.`,
          lines: [...own, ...run],
        },
        {
          id: 'reach_test',
          on: device,
          title: `Test the way to ${device}`,
          text: `${device} is read again and again, each read as soon as the last one is answered. Two answers in a row that show ${peer.name} gone prove that ${device} is reached without this link. Without them the change is never confirmed, whatever is read afterwards.`,
        },
        {
          id: 'follow',
          on: device,
          title: `Wait for ${peer.name}`,
          text: `${startPeer(peer)} has to be registered with ${device} again, on ${to}.`,
          within_s: limitOf('follow', facts),
        },
        ...(peer.read
          ? [
              {
                id: 'management',
                on: peer.name,
                title: `Wait for ${peer.name} to answer`,
                text: `It has to answer Nocturne, and report that it is registered with ${device} and no other master.`,
                within_s: limitOf('management', facts),
              },
            ]
          : []),
        {
          id: 'verify',
          on: both(facts),
          title: 'Check that it holds',
          text: 'Everything under “What has to hold” is checked, by reading until it is true or its time is up.',
        },
        {
          id: 'confirm',
          on: device,
          title: guard ? 'Confirm, and remove the dead-man' : 'Confirm',
          text: guard
            ? `Only while the dead-man has not run and has time left by the clock of ${device}, and only if ${device} has not restarted and its clock was not moved${
                peer.read ? `, and no revert is armed on ${peer.name}` : ''
              }. A read has to show the dead-man gone, and the frequency is read once more.`
            : 'The frequency is read once more.',
          lines: guard?.disarm,
        },
        ...(peer.read
          ? [
              {
                id: 'witness',
                on: peer.name,
                title: `Read how long ${peer.name} has been up`,
                text: 'Once, before the change is marked, to tell a restart from a slow search. If it does not answer in time, the record says so.',
                within_s: limitOf('witness', facts),
              },
            ]
          : []),
      ];

    case 'prepare':
      return [
        ...(guard ? [arm(facts, guard, 'puts its old list back')] : []),
        {
          id: 'set',
          on: device,
          title: 'Set the new list',
          text: `${startPeer(peer)} is not touched, so ${device} finds it where it was.`,
          lines: [...own, ...run],
        },
        {
          id: 'follow',
          on: device,
          title: `Wait for ${device}, and read it back`,
          text: `It has to answer, be registered with ${peer.name}, and its list has to read exactly as planned. A session lost while the list changes is expected.`,
          within_s: limitOf('follow', facts),
        },
        ...(guard
          ? [
              {
                id: 'confirm',
                on: device,
                title: 'Remove the dead-man',
                text: `A read has to show that no revert of Nocturne’s is left on ${device}. If that read cannot be made, Nocturne waits past the time the revert is due and reads again.`,
                lines: guard.disarm,
              },
            ]
          : []),
      ];

    case 'survey':
      return [
        {
          id: 'survey',
          on: device,
          title: 'Run the survey',
          text: 'No command stops a scan: it ends by itself, or Nocturne closes its session after the longest time the device type allows.',
          lines: [...own, ...run],
        },
        {
          id: 'verify',
          on: device,
          title: 'Wait for the link',
          text: `The radio has to be back on its channel with ${peer.name} registered, and the configuration has to be what it was.`,
          within_s: limitOf('verify', facts),
        },
      ];

    case 'drill':
      return drill(facts, guard, [...own, ...run]);

    case 'guard_remove':
      return [
        {
          id: 'guard_remove',
          on: device,
          title: 'Remove the revert',
          text: 'Sent at once, whatever its next run is. Racing it costs nothing: the read afterwards says which of the two happened.',
          lines: plan.commands,
        },
        {
          id: 'disarmed',
          on: device,
          title: `Read ${device} again`,
          text: 'Only a read that shows no revert of that name closes its entry in the list of armed reverts.',
        },
      ];
  }
}

function arm(facts: RadioFacts, guard: Guard, action: string): OrderStep {
  return {
    id: 'arm',
    on: facts.device,
    title: 'Arm the dead-man',
    text: `Unless it is removed in time, ${facts.device} ${action} by itself, ${inSeconds(guard.delay_s)} after this. Nothing else is sent until a read shows it armed, and due when it should be.`,
    lines: guard.arm,
    read: guard.check,
  };
}

function drill(facts: RadioFacts, guard: Guard | undefined, other: readonly string[]): OrderStep[] {
  const { device, peer, plan: radio } = facts;
  if (!radio) return [];
  const delay = guard?.delay_s;
  const armed = guard?.arm ?? [];
  const second = hasSecondStage(radio);
  // By the stage in the name; a line that carries none goes to the first
  // stage, unless it is the second of two.
  const stage = (line: string, index: number) =>
    stageOf(line) ?? (second && armed.length > 1 && index >= armed.length / 2 ? 2 : 1);
  const lines = (which: 1 | 2) => armed.filter((line, index) => stage(line, index) === which);
  const check = (which: 1 | 2) =>
    guard && (stageOf(guard.check) ?? which) === which ? guard.check : undefined;

  const steps: OrderStep[] = [
    {
      id: 'arm-1',
      on: device,
      title: 'Arm a revert that only removes itself',
      text: `It has to run${delay === undefined ? '' : ` ${inSeconds(delay)} after this`}, remove itself and leave its mark in the log. Nothing touches the radio.`,
      lines: lines(1),
      read: check(1),
    },
    {
      id: 'drill-1',
      on: device,
      title: 'Wait until it has run',
      text: 'It passes only if the revert is gone when it should be, its mark is in the log and the clock was not moved.',
      within_s: limitOf('drill', facts),
    },
  ];
  if (second) {
    steps.push(
      {
        id: 'arm-2',
        on: device,
        title: 'Arm a revert that sets what the radio already has',
        text: 'Only if the first one passed. This is the line a real revert would run, with the values the radio has now.',
        lines: lines(2).length > 0 ? lines(2) : other,
        read: check(2),
      },
      {
        id: 'drill-2',
        on: device,
        title: 'Wait until it has run, and for the link',
        text: `The same checks, and the radio’s values have to read as they were. If ${peer.name} was registered just before, it has to be registered again; how long it has been up tells whether the radio restarted.`,
        within_s: limitOf('drill', facts, true),
      },
    );
  } else {
    steps.push({
      id: 'arm-2',
      on: device,
      title: 'The second stage is not run here',
      text: `It would set the radio to its own values, and ${device} is on a radar channel or on one whose status is not known: a restart there would put it through a wait nobody has measured. What that stage proves is taken from a test that passed on another radio of the same role, software, login and line.`,
      leftOut: true,
    });
  }
  return steps;
}

/** What happens when the change is not confirmed, fails or is stopped, and the lines for it. */
export function fallbackOf(facts: RadioFacts, plan: Plan): Fallback | undefined {
  const { step, device, peer, plan: radio } = facts;
  if (!radio || (facts.nothing && plan.rollback.length === 0)) return undefined;
  const from = radio.from ? channelText(radio.from) : 'the old channel';
  switch (step) {
    case 'retune': {
      const wait = inSeconds(radio.return_deadline_s);
      // A link that was down when a move home began has nobody to wait for.
      const back = radio.home
        ? `${device} is set back to ${from}, the frequency it was found on. If the link was up there, Nocturne waits for ${peer.name} to register again, for up to ${wait}.`
        : `${device} is set to ${from} again, and Nocturne waits there for ${peer.name}, for up to ${wait}.`;
      return {
        title: 'If it is not confirmed',
        text: radio.guard
          ? `${back} The dead-man stays armed through all of it: if it runs, ${device} sets ${from} by itself once more, and that wait may start again.`
          : back,
        lines: plan.rollback,
      };
    }
    case 'prepare':
      return {
        title: 'If the list does not read as planned',
        text: radio.guard
          ? `The old list is put back, by Nocturne or by the dead-man, and ${device} is read again.`
          : `Nocturne puts the old list back and reads ${device} again.`,
        lines: plan.rollback,
      };
    case 'drill':
      return {
        title: 'If the test is stopped',
        text: `The revert under test is removed, and ${device} is read to see that it is gone.`,
        lines: [...(radio.guard?.disarm ?? []), ...plan.rollback],
      };
    case 'survey':
    case 'guard_remove':
      return {
        title: 'If it has to be undone',
        text: noUndo(facts) ?? '',
        lines: plan.rollback,
      };
  }
}

// -------------------------------------------------------------- while it runs

/** The engine's step names, short enough for the stepper's first column. */
const LABEL: Record<string, string> = {
  lock: 'Radio lock',
  hold: 'Hold the devices',
  ledger: 'Armed reverts',
  reach: 'Read again',
  arm: 'Arm dead-man',
  armed: 'Dead-man armed',
  set: 'Set',
  reach_test: 'Reach test',
  follow: 'Peer registers',
  management: 'Far end answers',
  confirm: 'Confirm',
  disarmed: 'Dead-man gone',
  revert: 'Set back',
  home: 'Way home',
  witness: 'Far end’s uptime',
  survey: 'Survey',
  drill: 'Revert ran',
  guard_remove: 'Remove the revert',
};

export function radioStepLabel(name: string): string {
  return LABEL[name] ?? stepLabel(name);
}

const BEFORE = ['lock', 'hold', 'connect', 'ledger', 'reach', 'drift check', 'backup'];

/** The step names a change of this kind goes through when nothing goes wrong. */
function expected(facts: RadioFacts): string[] {
  const guard = facts.plan?.guard != null;
  const far = facts.peer.read;
  switch (facts.step) {
    case 'retune':
      return [
        ...BEFORE,
        ...(guard ? ['arm', 'armed'] : []),
        'set',
        'reach_test',
        'follow',
        ...(far ? ['management'] : []),
        'verify',
        'confirm',
        ...(guard ? ['disarmed'] : []),
        ...(far ? ['witness'] : []),
        'final backup',
      ];
    case 'prepare':
      return [
        ...BEFORE,
        ...(guard ? ['arm', 'armed'] : []),
        'set',
        'follow',
        'verify',
        ...(guard ? ['disarmed'] : []),
        'final backup',
      ];
    case 'survey':
      return [...BEFORE, 'survey', 'verify', 'final backup'];
    case 'drill': {
      const stage = ['arm', 'armed', 'drill'];
      const second = facts.plan ? hasSecondStage(facts.plan) : false;
      return [...BEFORE, ...stage, ...(second ? stage : []), 'final backup'];
    }
    case 'guard_remove':
      return [...BEFORE, 'guard_remove', 'final backup'];
  }
}

/** The steps of the way back, once the channel or the list was touched and is not confirmed. */
function wayBack(facts: RadioFacts): string[] {
  const guard = facts.plan?.guard != null ? ['disarmed'] : [];
  if (facts.step === 'retune') {
    return ['revert', 'home', ...guard, ...(facts.peer.read ? ['witness'] : []), 'final backup'];
  }
  return facts.step === 'prepare' ? ['revert', ...guard, 'final backup'] : [];
}

/** What comes after the decision. One of these that fails takes nothing back from the radio. */
const DECIDED = new Set(['disarmed', 'witness', 'final backup']);

/**
 * The live stepper of a radio change: every step the engine has reported, in
 * the order it reported them, then the ones still to come while the device is
 * being worked on. A step the engine passed without a word is left out, never
 * shown as running, and none is ticked that nobody reported. Without `known`
 * the steps reported may not be all there were, and nothing is said of the rest.
 */
export function radioStepper(
  result: TargetResult | undefined,
  facts: RadioFacts,
  known = true,
): StepperRow[] {
  const steps = result?.steps ?? [];
  const rows: StepperRow[] = steps.map((step) => ({
    name: step.name,
    label: radioStepLabel(step.name),
    status: step.ok ? 'done' : 'failed',
    detail: step.detail,
    at: step.at,
  }));
  const running = result === undefined || result.state === 'applying' || result.state === 'pending';
  if (!running || !known) return rows;

  const names = steps.map((step) => step.name);
  // Whether a revert is gone that no read shows gone decides what follows, and
  // only the engine knows.
  if (steps.filter((step) => step.name === 'disarmed').at(-1)?.ok === false) return rows;
  const failed = steps.some((step) => !step.ok && !DECIDED.has(step.name));
  const touched = names.includes('set');
  const back = names.includes('revert') || (failed && touched);
  // Failed with nothing set: the change ends here, and no way back is due.
  if (failed && !back) return rows;

  const plan = back ? wayBack(facts) : expected(facts);
  const from = back ? Math.max(names.lastIndexOf('set') + 1, 0) : 0;
  let reached = -1;
  // A name can come twice (a test arms two reverts), so each reported step is
  // looked for after the last one found, and one out of its order moves nothing.
  for (const name of names.slice(from)) {
    const at = plan.indexOf(name, reached + 1);
    if (at >= 0) reached = at;
  }
  return [
    ...rows,
    ...plan.slice(reached + 1).map((name, index): StepperRow => {
      const label = radioStepLabel(name);
      if (index > 0) return { name, label, status: 'waiting' };
      const limit = limitOf(name, facts, names.includes(name));
      return {
        name,
        label,
        status: 'running',
        // The wait for the way home is counted from the last time the old
        // frequency was set, and the dead-man may set it once more.
        detail:
          limit === undefined
            ? undefined
            : `in progress, up to ${inSeconds(limit)}${name === 'home' ? ' from the last time it was set back' : ''}`,
      };
    }),
  ];
}

/** The step a change stopped at with nothing sent, for the banner that offers to plan again. */
export function stoppedAt(result: TargetResult | undefined): { label: string; detail: string } | undefined {
  if (!result || anythingSent(result) !== false) return undefined;
  const step = result.steps.find((entry) => !entry.ok);
  if (!step) return undefined;
  return { label: radioStepLabel(step.name), detail: step.detail };
}
