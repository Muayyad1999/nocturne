import { describe, expect, it } from 'vitest';
import type { Change, Plan, Step, TargetResult } from '@/api/types/changes';
import {
  canApprove,
  canPlan,
  diffTagLabel,
  hitKindLabel,
  ifItFails,
  isFinished,
  linkedFrom,
  openUndo,
  planRefusal,
  predictedLines,
  rollbackCandidates,
  sendingWords,
  STATE_SENTENCE,
  stateSentence,
  stateTone,
  stepper,
  targetStateTone,
  touchedHits,
  undoNotices,
  withoutSwitch,
} from './change';
import { describeOutcome } from './useChangeJob';

function steps(...entries: [string, boolean][]): Step[] {
  return entries.map(([name, ok], index) => ({ name, ok, detail: `${name} detail`, at: index }));
}

function result(state: TargetResult['state'], ...entries: [string, boolean][]): TargetResult {
  return {
    state,
    started_at: 0,
    steps: steps(...entries),
    sent: [],
    verification: [],
    transcript: '',
  };
}

describe('stepper', () => {
  it('shows what is still to come while a device is being configured', () => {
    const rows = stepper(result('applying', ['connect', true], ['drift check', true]), {});
    expect(rows.slice(0, 2).map((row) => row.status)).toEqual(['done', 'done']);
    expect(rows[2]).toMatchObject({ name: 'snapshot', status: 'running' });
    expect(rows.slice(3).every((row) => row.status === 'waiting')).toBe(true);
    // Nothing invents a guard the plan does not arm.
    expect(rows.some((row) => row.name === 'arm guard')).toBe(false);
  });

  it('includes the dead-man switch when the plan arms one', () => {
    const rows = stepper(result('applying', ['connect', true]), { guard: true });
    expect(rows.some((row) => row.name === 'arm guard')).toBe(true);
    expect(rows.some((row) => row.name === 'disarm guard')).toBe(true);
  });

  it('turns to rolling back once a step has failed', () => {
    const rows = stepper(result('applying', ['connect', true], ['apply', false]), {});
    expect(rows[1]).toMatchObject({ name: 'apply', status: 'failed' });
    expect(rows[2]).toMatchObject({ name: 'rollback', status: 'running' });
    expect(rows).toHaveLength(3);
  });

  it('announces no rollback where nothing was sent, where one has reported, or where none follows', () => {
    const added = (...entries: [string, boolean][]) =>
      stepper(result('applying', ...entries), { guard: true })
        .slice(entries.length)
        .map((row) => row.name);
    expect(added(['connect', false])).toEqual([]);
    expect(added(['connect', true], ['drift check', false])).toEqual([]);
    expect(added(['backup', true], ['record', false])).toEqual([]);
    expect(added(['apply', true], ['verify', false], ['rollback', true])).toEqual([]);
    // A switch that will not be cancelled takes the change away again: nothing is saved then.
    expect(added(['verify', true], ['disarm guard', false])).toEqual([]);
    expect(added(['apply', false], ['reconnect', false], ['guard', true])).toEqual([]);
    // This one stops nothing: the change goes on without it.
    expect(added(['drift check', true], ['snapshot', false])[0]).toBe('backup');
  });

  it('announces nothing more of a device that is left as it is, while it is looked at once more', () => {
    const before: [string, boolean][] = [['connect', true], ['drift check', true], ['backup', true]];
    for (const after of [
      [['apply', false]],
      [['apply', true], ['verify', false]],
      [['apply', false], ['way back', false]],
      [['apply', false], ['way back', false], ['guard', true]],
    ] as [string, boolean][][]) {
      const steps = [...before, ...after];
      const rows = stepper(result('applying', ...steps), { guard: true, noWayBack: true });
      expect(rows.map((row) => row.name)).toEqual(steps.map(([name]) => name));
    }
    // The engine's word is enough where the plan says nothing of it.
    const told = stepper(result('applying', ...before, ['verify', false], ['way back', false]), {});
    expect(told.at(-1)).toMatchObject({ name: 'way back', status: 'failed' });
    // As long as nothing has failed it goes on like any other.
    const rows = stepper(result('applying', ...before), { noWayBack: true });
    expect(rows.find((row) => row.status === 'running')?.name).toBe('apply');
  });

  it('does not promise to save a change that does not save itself', () => {
    const rows = stepper(result('applying', ['apply', true]), { save: false });
    expect(rows.map((row) => row.name)).toEqual(['apply', 'verify', 'final backup']);
  });

  it('never shows as still to come what lies before the last step reported', () => {
    // The log of a job keeps its beginning and its end, so a slow device among many can lose its first lines.
    const rows = stepper(result('applying', ['backup', true]), {});
    expect(rows.map((row) => `${row.name}:${row.status}`)).toEqual([
      'backup:done',
      'apply:running',
      'verify:waiting',
      'save:waiting',
      'final backup:waiting',
    ]);
  });

  it('goes on to the change when the snapshot before it could not read everything', () => {
    const rows = stepper(
      result('applying', ['connect', true], ['snapshot', false], ['backup', true]),
      { guard: true },
    );
    expect(rows.some((row) => row.name === 'rollback')).toBe(false);
    expect(rows.find((row) => row.status === 'running')?.name).not.toBe('rollback');
  });

  it('shows only what happened once the device has stopped', () => {
    const rows = stepper(result('applied', ['connect', true], ['apply', true], ['verify', true]), {});
    expect(rows.map((row) => row.name)).toEqual(['connect', 'apply', 'verify']);
    expect(rows.every((row) => row.status === 'done')).toBe(true);
  });

  it('has nothing to show for a device that has not started', () => {
    expect(stepper(undefined, {}).every((row) => row.status !== 'done')).toBe(true);
  });
});

describe('the states of a change', () => {
  it('knows which are finished', () => {
    expect(isFinished('applied')).toBe(true);
    expect(isFinished('partially_applied')).toBe(true);
    expect(isFinished('applying')).toBe(false);
    expect(isFinished('planned')).toBe(false);
  });

  it('only approves a planned change, as the engine does', () => {
    expect(canApprove('planned')).toBe(true);
    expect(canApprove('draft')).toBe(false);
    expect(canApprove('approved')).toBe(false);
    expect(canApprove('applied')).toBe(false);
  });

  it('does not offer to plan again what was actually applied', () => {
    expect(canPlan('failed')).toBe(true);
    expect(canPlan('rolled_back')).toBe(true);
    expect(canPlan('applied')).toBe(false);
    expect(canPlan('partially_applied')).toBe(false);
    expect(canPlan('applying')).toBe(false);
  });

  it('pairs each state with a tone that is paired with a word on screen', () => {
    expect(stateTone('applied')).toBe('ok');
    expect(stateTone('failed')).toBe('crit');
    expect(stateTone('planned')).toBe('warn');
  });
});

describe('stateSentence', () => {
  const ended = (state: Change['state'], ...results: TargetResult[]) =>
    stateSentence({
      state,
      targets: results.map((result, index) => ({
        device_id: `d${index}`,
        intent: { type: 'lines', lines: ['x'] },
        result,
      })),
    });

  it('says that nothing was left changed only where that is known', () => {
    const drifted = result('failed', ['drift check', false]);
    expect(ended('failed', drifted)).toBe(STATE_SENTENCE.failed);
    for (const left of [
      result('guard_fired', ['apply', false]),
      result('rollback_failed', ['apply', true], ['rollback', false]),
      result('failed', ['apply', false]),
    ]) {
      expect(ended('failed', drifted, left)).toContain('may still be on a device');
    }
  });

  it('says of a change that could not be saved that something is left to do', () => {
    const saved = {
      ...result('applied', ['save', true]),
      verification: [{ name: 'configuration', ok: true, detail: '', not_run: false }],
    };
    expect(ended('applied', saved)).toBe(STATE_SENTENCE.applied);
    expect(ended('applied', saved, { ...saved, error: 'it could not be saved' })).toContain(
      'something is left for you to do',
    );
  });
});

describe('sendingWords', () => {
  it('says that commands were sent only where the device answered them', () => {
    const sent = [{ command: 'x', output: '', elapsed_ms: 1 }];
    expect(sendingWords(undefined).title).toBe('What will be sent');
    expect(sendingWords(result('pending')).title).toBe('What will be sent');
    // The engine writes the lines and their answers down when it is done with the device.
    expect(sendingWords(result('applying', ['apply', true])).title).toBe('What is sent');
    expect(sendingWords(result('applying', ['apply', true]), true).title).toBe('What is sent');
    // Nor does either promise a roll back where nothing is worked out for the device.
    for (const state of ['pending', 'applying'] as const) {
      expect(sendingWords(result(state), true).caption).not.toMatch(/configuration mode|rolled back/);
    }
    expect(sendingWords({ ...result('applied', ['apply', true]), sent }).title).toBe(
      'What was sent',
    );
    expect(sendingWords(result('failed', ['drift check', false]))).toEqual({
      title: 'What was to be sent',
      caption: 'None of it was sent to the device.',
    });
    expect(sendingWords(result('guard_fired', ['apply', false])).caption).toContain(
      'how much of this it took is not known',
    );
  });
});

describe('describeOutcome', () => {
  const applied = (error?: string): Change => ({
    id: 'c',
    title: 't',
    description: '',
    origin: 'user',
    state: 'applied',
    targets: [
      {
        device_id: 'd0',
        intent: { type: 'lines', lines: ['x'] },
        result: { ...result('applied', ['save', error === undefined]), error },
      },
    ],
    options: {},
    created_at: 0,
    updated_at: 0,
    created_by: 'user',
  });

  it('does not call a change that could not be saved plainly done', () => {
    expect(describeOutcome(applied())).toEqual({
      title: 'Applied and verified on 1 device',
      tone: 'ok',
    });
    expect(describeOutcome(applied('it could not be saved'))).toMatchObject({
      tone: 'warn',
      detail: 'it could not be saved',
    });
  });
});

describe('rollbackCandidates', () => {
  const change = (...results: (TargetResult | undefined)[]): Change => ({
    id: 'c',
    title: 't',
    description: '',
    origin: 'user',
    state: 'applied',
    targets: results.map((entry, index) => ({
      device_id: `d${index}`,
      intent: { type: 'lines', lines: ['x'] },
      result: entry,
    })),
    options: {},
    created_at: 0,
    updated_at: 0,
    created_by: 'user',
  });

  it('only offers devices that were applied and have a backup of before', () => {
    const applied = { ...result('applied', ['apply', true]), before_version_id: 7 };
    const noBackup = result('applied', ['apply', true]);
    const rolled = { ...result('rolled_back', ['rollback', true]), before_version_id: 8 };
    expect(rollbackCandidates(change(applied, noBackup, rolled, undefined))).toEqual(['d0']);
  });

  it('offers what the engine offers: a failed rollback and a dead-man switch left to fire too', () => {
    const failed = { ...result('rollback_failed', ['rollback', false]), before_version_id: 7 };
    const fired = { ...result('guard_fired', ['guard', true]), before_version_id: 8 };
    const skipped = { ...result('skipped'), before_version_id: 9 };
    expect(rollbackCandidates(change(failed, fired, skipped))).toEqual(['d0', 'd1']);
  });

  it('offers a device that failed once sending had begun, and not one that failed before', () => {
    const cutOff = { ...result('failed', ['apply', false]), before_version_id: 7 };
    const drifted = { ...result('failed', ['drift check', false]), before_version_id: 8 };
    expect(rollbackCandidates(change(cutOff, drifted))).toEqual(['d0']);
  });

  it('offers nothing on an undo, which the engine does not undo in turn', () => {
    const applied = { ...result('applied', ['apply', true]), before_version_id: 7 };
    expect(rollbackCandidates(change(applied))).toEqual(['d0']);
    expect(rollbackCandidates({ ...change(applied), undoes: 'orig' })).toEqual([]);
  });
});

describe('the link between a change and its undo', () => {
  const base: Change = {
    id: 'orig',
    title: 'Describe the uplink',
    description: '',
    origin: 'user',
    state: 'applied',
    targets: [],
    options: {},
    created_at: 0,
    updated_at: 0,
    created_by: 'user',
  };
  const undo: Change = {
    ...base,
    id: 'undo',
    title: 'Undo: Describe the uplink',
    origin: 'restore',
    state: 'planned',
    undoes: 'orig',
  };

  it('reads the other change, and tells a deleted one from one that could not be read', () => {
    expect(linkedFrom(undefined, null)).toEqual({ status: 'loading' });
    expect(linkedFrom(undefined, { code: 'not_found', message: 'no such change' })).toEqual({
      status: 'missing',
    });
    expect(linkedFrom(undefined, { code: 'internal', message: 'disk full' })).toEqual({
      status: 'unreadable',
      message: 'disk full',
    });
    expect(linkedFrom(base, null)).toEqual({ status: 'found', change: base });
  });

  it('says on an undo that nothing has been sent and that it is approved like any change', () => {
    const notice = undoNotices(undo, { status: 'found', change: base }, { status: 'loading' });
    expect(notice).toHaveLength(1);
    expect(notice[0]).toMatchObject({ role: 'undo', id: 'orig', linkText: 'Describe the uplink' });
    expect(notice[0]?.sentence).toContain('Nothing has been sent');
    expect(notice[0]?.sentence).toContain('approve');
    for (const state of ['draft', 'approved'] as const) {
      const [shown] = undoNotices({ ...undo, state }, { status: 'found', change: base }, { status: 'loading' });
      expect(shown?.sentence).toContain('Nothing has been sent');
    }
    const [applied] = undoNotices({ ...undo, state: 'applied' }, { status: 'found', change: base }, { status: 'loading' });
    expect(applied?.sentence).not.toContain('Nothing has been sent');
    // Applied, it says how to have the change back: not by undoing the undo.
    expect(applied?.sentence).toContain('plan it again');
  });

  it('still names the link on an undo whose original is gone, and says so', () => {
    const [notice] = undoNotices(undo, { status: 'missing' }, { status: 'loading' });
    expect(notice?.linkText).toBeUndefined();
    expect(notice?.headline).toContain('deleted');
  });

  it('on the original, points at an undo that is waiting, and says what became of a finished one', () => {
    const original: Change = { ...base, undone_by: 'undo' };
    const [waiting] = undoNotices(original, { status: 'loading' }, { status: 'found', change: undo });
    expect(waiting).toMatchObject({ role: 'original', id: 'undo', tone: 'info' });
    expect(waiting?.sentence).toContain('nothing has been sent');
    const [done] = undoNotices(
      { ...original, state: 'rolled_back' },
      { status: 'loading' },
      { status: 'found', change: { ...undo, state: 'applied' } },
    );
    expect(done?.headline).toContain('Undone');
    const [stopped] = undoNotices(original, { status: 'loading' }, {
      status: 'found',
      change: { ...undo, state: 'cancelled' },
    });
    expect(stopped?.headline).toContain('did not go through');
    // Nothing to say before the undo has been read, nor about one deleted since.
    expect(undoNotices(original, { status: 'loading' }, { status: 'loading' })).toEqual([]);
    expect(undoNotices(original, { status: 'loading' }, { status: 'missing' })).toEqual([]);
    expect(undoNotices(base, { status: 'loading' }, { status: 'loading' })).toEqual([]);
  });

  it('does not offer a second undo while one is waiting', () => {
    expect(openUndo({ status: 'found', change: undo })).toBe(true);
    expect(openUndo({ status: 'found', change: { ...undo, state: 'cancelled' } })).toBe(false);
    expect(openUndo({ status: 'missing' })).toBe(false);
    // Until the undo has been read, the button waits too.
    expect(openUndo({ status: 'loading' })).toBe(true);
  });
});

describe('why a planning came to nothing', () => {
  const PLAN = { plan_hash: 'a1' } as Plan;
  const target = (plan?: Plan) => ({ device_id: 'a', intent: { type: 'lines', lines: [] }, plan }) as Change['targets'][number];
  const failed = (error: string) => ({ kind: 'changes.plan', state: 'failed', error }) as const;

  it('is the job’s own reason, without a count that says nothing for one device', () => {
    const job = failed('1 of 1 devices could not be planned: an armed revert was left behind');
    expect(planRefusal({ targets: [target()] }, job)).toBe('an armed revert was left behind');
  });

  it('keeps the count where there are more devices than the one it names', () => {
    const job = failed('1 of 2 devices could not be planned: CORE-1 did not answer');
    expect(planRefusal({ targets: [target(PLAN), target()] }, job)).toBe(job.error);
  });

  it('is not told of a change that has its plans, nor by a job that did not fail or did not plan', () => {
    const job = failed('1 of 1 devices could not be planned: no answer');
    expect(planRefusal({ targets: [target(PLAN)] }, job)).toBeUndefined();
    expect(planRefusal({ targets: [target()] }, undefined)).toBeUndefined();
    expect(planRefusal({ targets: [target()] }, { ...job, state: 'running' })).toBeUndefined();
    expect(planRefusal({ targets: [target()] }, { ...job, kind: 'changes.apply' })).toBeUndefined();
  });
});

describe('predictedLines', () => {
  it('reads the predicted side out of the engine’s diff, gaps marked', () => {
    const plan = {
      diff: {
        lines: [
          { tag: ' ', text: 'hostname sw1' },
          { tag: '-', text: 'no ip routing' },
          { tag: '+', text: 'ip routing' },
          { tag: '@', text: '…' },
        ],
        added: 1,
        removed: 1,
      },
    } as Plan;
    expect(predictedLines(plan)).toEqual(['hostname sw1', 'ip routing', '…']);
  });
});

describe('words', () => {
  it('turns a protected-resource rule into something an approver can act on', () => {
    expect(hitKindLabel('access_vty')).toBe('Login lines');
    expect(hitKindLabel('trunk_allowed_replace')).toContain('replaced');
    // A rule this build has no word for is still shown, not swallowed.
    expect(hitKindLabel('some_new_rule')).toBe('some new rule');
  });

  it('names a diff line for a screen reader', () => {
    expect(diffTagLabel({ tag: '+', text: 'x' })).toBe('added');
    expect(diffTagLabel({ tag: '-', text: 'x' })).toBe('removed');
    expect(diffTagLabel({ tag: ' ', text: 'x' })).toBe('unchanged');
  });
});

describe('what the page says a change did', () => {
  const plan = (more: Partial<Plan> = {}): Plan => ({
    commands: ['/ip dns set servers=10.0.0.1'],
    rollback: [],
    diff: { lines: [], added: 0, removed: 0 },
    risk: { level: 'high', reasons: [] },
    protected_hits: [],
    warnings: [],
    base_version_id: 1,
    base_sha256: 'b',
    predicted_sha256: '',
    no_way_back: 'Type the lines you want.',
    plan_hash: 'p',
    planned_at: 0,
    profile: 'mikrotik_routeros',
    maturity: 'verified',
    ...more,
  });
  const change = (state: Change['state'], ...results: TargetResult[]): Change => ({
    id: 'c',
    title: 't',
    description: '',
    origin: 'user',
    state,
    targets: results.map((entry, index) => ({
      device_id: `d${index}`,
      intent: { type: 'lines', lines: ['x'] },
      plan: plan(),
      result: entry,
    })),
    options: {},
    created_at: 0,
    updated_at: 0,
    created_by: 'user',
  });
  const checked = (not_run: boolean): TargetResult => ({
    ...result('applied', ['apply', true]),
    verification: [{ name: 'configuration', ok: true, detail: '', not_run }],
  });
  const same = { lines: [], added: 0, removed: 0 };

  it('calls a change verified only where the configuration was held against something', () => {
    expect(stateSentence(change('applied', checked(false)))).toContain('verified');
    for (const open of [change('applied', checked(true)), change('applied', checked(false), checked(true))]) {
      expect(stateSentence(open)).not.toContain('verified');
      expect(stateSentence(open)).toContain('what is different is shown');
      expect(describeOutcome(open).title).not.toContain('verified');
    }
    // The check was switched off: nothing was looked at.
    expect(stateSentence(change('applied', result('applied', ['apply', true])))).toContain('not checked');
    expect(describeOutcome(change('applied', checked(false))).title).toContain('verified');
  });

  it('never says nothing was left above a device that kept something, or may have', () => {
    const kept = result('left_as_is', ['apply', false], ['way back', false]);
    const gone = result('failed', ['connect', true], ['apply', false]);
    for (const open of [
      change('partially_applied', kept),
      change('failed', gone),
      change('failed', result('failed', ['connect', false]), result('rollback_failed')),
      change('failed', result('guard_fired')),
    ]) {
      expect(stateSentence(open)).not.toContain('nothing of it was left');
      expect(stateSentence(open)).toMatch(/still (be )?on/);
    }
    expect(stateSentence(change('partially_applied', kept))).toContain('nothing was sent to undo it');
    expect(describeOutcome(change('partially_applied', kept))).toMatchObject({
      title: 'Did not go through: 1 device keeps what was accepted',
      tone: 'crit',
    });
    expect(targetStateTone('left_as_is')).toBe('crit');
  });

  it('says nothing was left where nothing was sent, or where the device was read and is the same', () => {
    const refused = { ...result('failed', ['apply', false]), difference: same };
    expect(stateSentence(change('failed', result('failed', ['drift check', false])))).toContain('nothing of it was left');
    expect(stateSentence(change('failed', refused))).toContain('nothing of it was left');
    expect(
      stateSentence(change('failed', { ...refused, difference: { lines: [], added: 1, removed: 0 } })),
    ).not.toContain('nothing of it was left');
  });

  it('does not call an undo that was itself taken back "undone"', () => {
    const back = change('rolled_back', result('rolled_back', ['rollback', true]));
    expect(stateSentence(back)).toMatch(/^Undone/);
    expect(stateSentence({ ...back, undoes: 'orig' })).toContain('This undo did not go through');
  });

  it('promises and offers no way back where nothing is worked out', () => {
    const applied = { ...checked(true), before_version_id: 7 };
    expect(rollbackCandidates(change('applied', applied))).toEqual([]);
    expect(ifItFails(change('applying', applied))).toContain('keeps what it took');
    const rows = stepper(result('applying', ['apply', false]), { noWayBack: true });
    expect(rows.map((row) => row.name)).toEqual(['apply']);
  });

  it('counts a missing dead-man switch apart from the protected resources', () => {
    const hit = (kind: string) => ({ kind, subject: 'r1', command: '', why: '' });
    const both = plan({ protected_hits: [hit('access_user'), hit('no_dead_man_switch')] });
    expect(touchedHits(both).map((entry) => entry.kind)).toEqual(['access_user']);
    expect(withoutSwitch(both)).toBe(true);
    expect(withoutSwitch(plan())).toBe(false);
  });
});
