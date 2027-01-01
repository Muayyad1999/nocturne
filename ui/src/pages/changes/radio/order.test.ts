import { describe, expect, it } from 'vitest';
import type { ChangeView, Plan } from '@/api/types/changes';
import {
  drill,
  guardRemove,
  masterOnly,
  moveHome,
  NAMES,
  prepare,
  prepareNothing,
  resultOf,
  retune,
  steps,
  survey,
} from '../../../../tests/support/radioChanges';
import { fallbackOf, hasSecondStage, orderOf, radioStepper, stoppedAt } from './order';
import { radioFacts, type RadioFacts } from './words';

function read(change: ChangeView): { facts: RadioFacts; plan: Plan } {
  const target = change.targets[0]!;
  return { facts: radioFacts(change, target, NAMES, false)!, plan: target.plan! };
}

const order = (change: ChangeView) => {
  const { facts, plan } = read(change);
  return orderOf(facts, plan);
};
const ids = (change: ChangeView) => order(change).map((step) => step.id);

const EVERY_KIND: [string, () => ChangeView][] = [
  ['a move', retune],
  ['a move whose slave is not managed', masterOnly],
  ['a move home', moveHome],
  ['a longer list', prepare],
  ['a list that is long enough already', prepareNothing],
  ['a survey', survey],
  ['a test in two stages', () => drill(2)],
  ['a test in one stage', () => drill(1)],
  ['the removal of a revert', guardRemove],
];

describe('the order of a radio change', () => {
  it('arms the dead-man before it sets the frequency, and removes it only after the link was checked', () => {
    expect(ids(retune())).toEqual([
      'before',
      'arm',
      'set',
      'reach_test',
      'follow',
      'management',
      'verify',
      'confirm',
      'witness',
      'after',
    ]);
  });

  it('says on which device each step runs', () => {
    const on = new Map(order(retune()).map((step) => [step.id, step.on]));
    expect(on.get('before')).toBe('TOWER-A and TOWER-B');
    expect(on.get('arm')).toBe('TOWER-A');
    expect(on.get('set')).toBe('TOWER-A');
    expect(on.get('management')).toBe('TOWER-B');
    expect(on.get('witness')).toBe('TOWER-B');
  });

  it('expects nothing of a far end that Nocturne does not read', () => {
    for (const change of [masterOnly(), moveHome()]) {
      expect(ids(change)).not.toContain('management');
      expect(ids(change)).not.toContain('witness');
      expect(order(change).every((step) => !step.on.includes('TOWER-B'))).toBe(true);
    }
  });

  it('confirms only with no revert left on a far end it reads, and claims no such read of one it does not', () => {
    const confirm = (change: ChangeView) => order(change).find((step) => step.id === 'confirm')?.text;
    expect(confirm(retune())).toMatch(/its clock was not moved, and no revert is armed on TOWER-B\./);
    for (const change of [masterOnly(), moveHome()]) expect(confirm(change)).not.toMatch(/no revert is armed on/);
  });

  it('has a time on every wait, and it is the plan’s', () => {
    const steps = order(retune());
    expect(steps.find((step) => step.id === 'follow')?.within_s).toBe(180);
    expect(steps.find((step) => step.id === 'management')?.within_s).toBe(120);
  });

  it('arms no dead-man for a list whose slave is reached without its link', () => {
    const change = prepare();
    change.targets[0]!.plan!.radio!.guard = undefined;
    expect(ids(change)).toEqual(['before', 'set', 'follow', 'after']);
    const { facts, plan } = read(change);
    expect(fallbackOf(facts, plan)?.text).toBe('Nocturne puts the old list back and reads TOWER-B again.');
  });

  it('sends the removal of a revert as its only line, and then reads', () => {
    expect(ids(guardRemove())).toEqual(['before', 'guard_remove', 'disarmed', 'after']);
  });

  it.each(EVERY_KIND)('shows every line of the plan of %s, whatever it is filed under', (_name, make) => {
    const change = make();
    const { facts, plan } = read(change);
    // Every place the contract has for a line gets one nobody expects there.
    plan.commands = [...plan.commands, 'line in commands'];
    plan.rollback = [...plan.rollback, 'line in rollback'];
    plan.radio!.operate = [...plan.radio!.operate, 'line in operate'];
    const guard = plan.radio!.guard ?? { name: 'g', delay_s: 1, arm: [], check: 'line in check', disarm: [] };
    plan.radio!.guard = {
      ...guard,
      arm: [...guard.arm, 'line in arm'],
      disarm: [...guard.disarm, 'line in disarm'],
    };

    const shown = [
      ...orderOf(facts, plan).flatMap((step) => [...(step.lines ?? []), step.read]),
      ...(fallbackOf(facts, plan)?.lines ?? []),
    ];
    for (const line of [
      ...plan.commands,
      ...plan.rollback,
      ...plan.radio!.operate,
      ...plan.radio!.guard.arm,
      plan.radio!.guard.check,
      ...plan.radio!.guard.disarm,
    ]) {
      expect(shown, line).toContain(line);
    }
  });

  it('shows a line once when the engine files it in two places', () => {
    const change = retune();
    const { facts, plan } = read(change);
    plan.commands = [...plan.radio!.guard!.arm, ...plan.commands];
    const lines = orderOf(facts, plan).flatMap((step) => step.lines ?? []);
    expect(lines.filter((line) => line === plan.radio!.guard!.arm[0])).toHaveLength(1);
  });
});

describe('a change that finds its work done', () => {
  it('has no steps and no way back, because nothing is sent', () => {
    const { facts, plan } = read(prepareNothing());
    expect(orderOf(facts, plan)).toEqual([]);
    expect(fallbackOf(facts, plan)).toBeUndefined();
  });

  it('is not taken for one by a survey or a test, whose lines are not commands', () => {
    for (const change of [survey(), drill(1), drill(2)]) {
      expect(read(change).plan.commands).toEqual([]);
      expect(read(change).facts.nothing).toBe(false);
      expect(ids(change)).toContain('before');
    }
  });

  it('is not called one while its plan still arms a revert', () => {
    const change = prepare();
    const { facts } = read({
      ...change,
      targets: [{ ...change.targets[0]!, plan: { ...change.targets[0]!.plan!, commands: [] } }],
    });
    expect(facts.plan?.guard?.arm).not.toEqual([]);
    expect(facts.nothing).toBe(false);
  });
});

describe('a test of the revert', () => {
  it('gives each stage its own line', () => {
    const steps = order(drill(2));
    expect(steps.find((step) => step.id === 'arm-1')?.lines?.[0]).toContain('-1 start-time');
    expect(steps.find((step) => step.id === 'arm-2')?.lines?.[0]).toContain('-2 start-time');
    expect(steps.find((step) => step.id === 'arm-2')?.leftOut).toBeUndefined();
  });

  it('says why the second stage is left out, instead of leaving it out silently', () => {
    const second = order(drill(1)).find((step) => step.id === 'arm-2');
    expect(second?.leftOut).toBe(true);
    expect(second?.text).toMatch(/radar channel or on one whose status is not known/);
    expect(second?.text).toMatch(/another radio of the same role/);
  });

  it('goes by the names of the reverts, and by the effect on the link only where they carry no stage', () => {
    const { plan } = read(drill(1));
    expect(hasSecondStage({ ...plan.radio!, link_effect: 'unknown' })).toBe(false);
    const nameless = { ...plan.radio!.guard!, name: 'g', arm: ['arm it'] };
    expect(hasSecondStage({ ...plan.radio!, guard: nameless, link_effect: 'unknown' })).toBe(true);
    expect(hasSecondStage({ ...plan.radio!, guard: nameless, link_effect: 'none' })).toBe(false);
  });
});

describe('what happens when it is not confirmed', () => {
  it('waits at home for a move forward, and leaves a move home where it found it', () => {
    const forward = read(retune());
    expect(fallbackOf(forward.facts, forward.plan)?.text).toMatch(/set to 5755\/40 again, and Nocturne waits there for TOWER-B/);
    const home = read(moveHome());
    expect(fallbackOf(home.facts, home.plan)?.text).toMatch(/set back to 5805\/40, the frequency it was found on. If the link was up there/);
  });

  it('says that the device may do it by itself once more, and that the wait then starts again', () => {
    const { facts, plan } = read(retune());
    expect(fallbackOf(facts, plan)?.text).toMatch(
      /if it runs, TOWER-A sets 5755\/40 by itself once more, and that wait may start again/,
    );
  });
});

describe('the live steps', () => {
  const names = (change: ChangeView, ...reported: Parameters<typeof steps>) =>
    radioStepper(resultOf({ steps: steps(...reported) }), read(change).facts).map(
      (row) => `${row.name}:${row.status}`,
    );

  it('shows what is still to come after the last step reported', () => {
    expect(names(retune(), 'lock', 'hold', 'ledger', 'reach', 'drift check', 'backup', 'arm', 'armed', 'set')).toEqual([
      'lock:done',
      'hold:done',
      'ledger:done',
      'reach:done',
      'drift check:done',
      'backup:done',
      'arm:done',
      'armed:done',
      'set:done',
      'reach_test:running',
      'follow:waiting',
      'management:waiting',
      'verify:waiting',
      'confirm:waiting',
      'disarmed:waiting',
      'witness:waiting',
      'final backup:waiting',
    ]);
  });

  it('never shows a step the engine passed without a word as running', () => {
    const rows = names(retune(), 'lock', 'set');
    expect(rows).toEqual(expect.arrayContaining(['lock:done', 'set:done', 'reach_test:running']));
    expect(rows.some((row) => row.startsWith('hold') || row.startsWith('arm'))).toBe(false);
  });

  it('turns to the way back once a step after the set has failed', () => {
    expect(names(retune(), 'arm', 'armed', 'set', 'reach_test', ['follow', 'TOWER-B is not registered', false])).toEqual([
      'arm:done',
      'armed:done',
      'set:done',
      'reach_test:done',
      'follow:failed',
      'revert:running',
      'home:waiting',
      'disarmed:waiting',
      'witness:waiting',
      'final backup:waiting',
    ]);
  });

  it('turns to the way back when it was cancelled, though no step failed', () => {
    const rows = names(retune(), 'set', 'reach_test', 'revert');
    expect(rows.slice(-4)).toEqual(['home:running', 'disarmed:waiting', 'witness:waiting', 'final backup:waiting']);
  });

  it('announces no way back once the dead-man is gone: what fails after that changes nothing on the radio', () => {
    const checked = ['set', 'reach_test', 'follow', 'management', 'verify', 'confirm', 'disarmed'] as const;
    const late = names(retune(), ...checked, ['witness', 'it did not answer in time', false]);
    expect(late.slice(-2)).toEqual(['witness:failed', 'final backup:running']);
    const last = names(retune(), ...checked, 'witness', ['final backup', 'the session was lost', false]);
    expect(last.at(-1)).toBe('final backup:failed');
    // Without a dead-man nothing says that the list was confirmed but the step that follows it.
    expect(names(prepare(), 'set', 'follow', 'verify', ['final backup', 'no', false]).at(-1)).toBe('final backup:failed');
  });

  it('claims nothing of what follows a dead-man that no read shows gone', () => {
    const rows = names(retune(), 'set', 'reach_test', 'follow', 'verify', 'confirm', ['disarmed', 'it is still there', false]);
    expect(rows.at(-1)).toBe('disarmed:failed');
    expect(names(prepare(), 'set', 'follow', ['disarmed', 'no answer', false]).at(-1)).toBe('disarmed:failed');
  });

  it('promises no way back when nothing had been set', () => {
    expect(names(retune(), 'lock', ['hold', 'TOWER-B is held by another change', false])).toEqual([
      'lock:done',
      'hold:failed',
    ]);
    expect(names(retune(), ['armed', 'due too early', false])).toEqual(['armed:failed']);
  });

  it('follows a test through both of its stages, whose steps have the same names', () => {
    const once = names(drill(2), 'backup', 'arm', 'armed', 'drill');
    expect(once.slice(-4)).toEqual(['arm:running', 'armed:waiting', 'drill:waiting', 'final backup:waiting']);
    const twice = names(drill(2), 'backup', 'arm', 'armed', 'drill', 'arm', 'armed', 'drill');
    expect(twice.slice(-1)).toEqual(['final backup:running']);
  });

  it('says how long the step that runs may take, by the plan', () => {
    const running = (change: ChangeView, ...reported: Parameters<typeof steps>) =>
      radioStepper(resultOf({ steps: steps(...reported) }), read(change).facts).find(
        (row) => row.status === 'running',
      )?.detail;
    expect(running(retune(), 'set', 'reach_test')).toBe('in progress, up to 180\u00a0s (3m)');
    expect(running(retune(), 'set', 'reach_test', 'follow')).toBe('in progress, up to 120\u00a0s (2m)');
    expect(running(retune(), 'set', 'reach_test', 'revert')).toBe(
      'in progress, up to 360\u00a0s (6m) from the last time it was set back',
    );
    // A list is waited for as long as its device may be out of reach.
    expect(running(prepare(), 'set')).toBe('in progress, up to 300\u00a0s (5m)');
    expect(running(survey(), 'survey')).toBe('in progress, up to 360\u00a0s (6m)');
    // The second stage of a test may restart the radio, and has the wait for that on top.
    expect(running(drill(2), 'arm', 'armed')).toBe('in progress, up to 60\u00a0s');
    expect(running(drill(2), 'arm', 'armed', 'drill', 'arm', 'armed')).toBe('in progress, up to 420\u00a0s (7m)');
    // Where the device stands behind that link, it answers some time after the link is back.
    const far = drill(2);
    far.targets[0]!.plan!.radio!.reach.value = 'through_link';
    expect(running(far, 'arm', 'armed', 'drill', 'arm', 'armed')).toBe('in progress, up to 540\u00a0s (9m)');
  });

  it('gives no limit to a step the plan sets none for', () => {
    const rows = radioStepper(resultOf({ steps: steps('lock', 'hold') }), read(retune()).facts);
    const running = rows.find((row) => row.status === 'running');
    expect(running?.name).toBe('connect');
    expect(running?.detail).toBeUndefined();
  });

  it('says nothing of what is still to come where the steps reported could not all be read', () => {
    const { facts } = read(retune());
    expect(radioStepper(undefined, facts, false)).toEqual([]);
    const rows = radioStepper(resultOf({ steps: steps('lock', 'hold') }), facts, false);
    expect(rows.map((row) => row.status)).toEqual(['done', 'done']);
  });

  it('adds nothing once the change has ended', () => {
    const { facts } = read(retune());
    const rows = radioStepper(resultOf({ state: 'applied', steps: steps('set', 'final backup') }), facts);
    expect(rows.map((row) => row.status)).toEqual(['done', 'done']);
  });

  it('shows a step it has no word for under the engine’s own name', () => {
    const { facts } = read(retune());
    const rows = radioStepper(resultOf({ state: 'failed', steps: steps('something new') }), facts);
    expect(rows[0]?.label).toBe('something new');
  });
});

describe('a change stopped before anything was sent', () => {
  it('names the step and what the engine said', () => {
    expect(
      stoppedAt(resultOf({ state: 'failed', steps: steps('lock', ['reach', 'the way changed', false]) })),
    ).toEqual({ label: 'Read again', detail: 'the way changed' });
  });

  it('is not claimed once a line went out', () => {
    expect(stoppedAt(resultOf({ steps: steps('arm', 'armed', 'set', ['follow', 'no', false]) }))).toBeUndefined();
    expect(stoppedAt(undefined)).toBeUndefined();
  });
});
