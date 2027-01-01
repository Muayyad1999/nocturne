import { describe, expect, it } from 'vitest';
import type { ChangeView, TargetResult } from '@/api/types/changes';
import type { Job, JobLine } from '@/api/types/core';
import { underway, withSteps } from './live';

const R1 = 'tgkc5hqovhfg67ld';
const R2 = 'aaaaaaaaaaaaaaaa';
const NAMES = new Map([
  [R1, 'Live/R1'],
  [R2, 'HQ: core — 2'],
]);

/** Recorded from a `nocturne-server` that applied two lines to a lab router and pinged an address nobody has. */
const RECORDED: JobLine[] = [
  ['info', 'Live/R1: connect — logged in to `R1`'],
  ['info', 'Live/R1: drift check — the running configuration is still the one the plan was computed against'],
  ['info', 'Live/R1: snapshot — read what this change will be checked against (neighbours, interfaces)'],
  ['info', 'Live/R1: backup — kept the running configuration as version 1'],
  ['info', 'Live/R1: apply — 3 commands accepted'],
  ['error', 'Live/R1: verify — ping 10.9.0.77: 0% of the packets came back'],
].map(([level = '', message = ''], index) => ({ ts: 1_000 + index, level, message, device_id: R1 }));

/** What the engine writes for every device when it begins. */
const PENDING: TargetResult = {
  state: 'pending',
  started_at: 0,
  steps: [],
  sent: [],
  verification: [],
  transcript: '',
};

function change(over: Partial<ChangeView> = {}): ChangeView {
  return {
    id: 'c1',
    state: 'applying',
    job_id: 'j1',
    targets: [
      { device_id: R1, intent: { type: 'lines', lines: [] }, result: PENDING },
      { device_id: R2, intent: { type: 'lines', lines: [] }, result: PENDING },
    ],
    ...over,
  } as ChangeView;
}

function job(log: JobLine[], over: Partial<Job> = {}): Job {
  return { id: 'j1', kind: 'changes.apply', state: 'running', log, log_dropped: 0, ...over } as Job;
}

const resultOf = (seen: ChangeView, device = R1) =>
  seen.targets.find((target) => target.device_id === device)?.result ?? undefined;

describe('a device that is being worked on', () => {
  it('has the steps the engine has reported so far, though the change holds none yet', () => {
    const result = resultOf(withSteps(change(), job(RECORDED), NAMES));
    expect(result?.state).toBe('applying');
    expect(result?.started_at).toBe(1_000);
    expect(result?.steps.map((step) => [step.name, step.ok, step.at])).toEqual([
      ['connect', true, 1_000],
      ['drift check', true, 1_001],
      ['snapshot', true, 1_002],
      ['backup', true, 1_003],
      ['apply', true, 1_004],
      ['verify', false, 1_005],
    ]);
    expect(result?.steps[0]?.detail).toBe('logged in to `R1`');
    expect(result?.steps[5]?.detail).toBe('ping 10.9.0.77: 0% of the packets came back');
  });

  it('leaves the others waiting, which nothing was reported of', () => {
    const seen = withSteps(change(), job(RECORDED), NAMES);
    expect(resultOf(seen, R2)).toBe(PENDING);
  });

  it('is told from its own lines, whatever its name is and whatever the answers hold', () => {
    const log = [
      ...RECORDED,
      { ts: 2_000, level: 'info', message: 'HQ: core — 2: reach_test — two reads: gone — as expected\nTOWER-B', device_id: R2 },
      { ts: 2_001, level: 'info', message: 'A line about the job, and about no device: backup — none' },
    ];
    expect(resultOf(withSteps(change(), job(log), NAMES), R2)?.steps).toEqual([
      { name: 'reach_test', ok: true, detail: 'two reads: gone — as expected\nTOWER-B', at: 2_000 },
    ]);
    // Until the inventory is read the name is not known, and most names need no knowing.
    expect(resultOf(withSteps(change(), job(log), new Map()))?.steps).toHaveLength(6);
  });

  it('goes on from the steps the engine wrote down before it changed the device', () => {
    // `applying` with the steps up to the backup: what is left to go by if Nocturne is closed in the middle.
    const stored = change();
    const steps = RECORDED.slice(0, 4).map(({ message }, index) => {
      const [name = '', detail = ''] = message.replace('Live/R1: ', '').split(' — ');
      return { name, ok: true, detail, at: 900 + index };
    });
    stored.targets[0]!.result = { ...PENDING, state: 'applying', started_at: 890, before_version_id: 1, steps };
    const result = resultOf(withSteps(stored, job(RECORDED), NAMES));
    expect(result?.steps.map((step) => step.name)).toEqual(
      ['connect', 'drift check', 'snapshot', 'backup', 'apply', 'verify'],
    );
    expect(result).toMatchObject({ state: 'applying', started_at: 890, before_version_id: 1 });
    // A job that did much keeps the beginning and the end of its log; what was written down is not lost with the rest.
    const cut = resultOf(withSteps(stored, job(RECORDED.slice(4)), NAMES));
    expect(cut?.steps).toEqual(result?.steps);
    // A step that is taken again and says the same has happened twice.
    const again = job([...RECORDED, { ...RECORDED[3]!, ts: 2_000 }]);
    expect(resultOf(withSteps(stored, again, NAMES))?.steps.map((step) => step.name).at(-1)).toBe('backup');
  });

  it('is left as the engine wrote it, once it is done with', () => {
    const own: TargetResult = { ...PENDING, state: 'applied', steps: [{ name: 'connect', ok: true, detail: '', at: 1 }] };
    const stored = change();
    stored.targets[0]!.result = own;
    expect(resultOf(withSteps(stored, job(RECORDED), NAMES))).toBe(own);
  });

  it('is not told from the log of another job, nor in a change that is not being applied', () => {
    const waiting = change();
    expect(withSteps(waiting, job(RECORDED, { id: 'j0' }), NAMES)).toBe(waiting);
    expect(withSteps(waiting, undefined, NAMES)).toBe(waiting);
    const over = change({ state: 'failed' });
    expect(withSteps(over, job(RECORDED), NAMES)).toBe(over);
  });
});

describe('what is known of a change that is being applied', () => {
  it('is nothing until the job has been read, and then all it has reported', () => {
    expect(underway(change(), { data: undefined, error: null })).toEqual({ status: 'reading' });
    expect(underway(change(), { data: job([]), error: null })).toEqual({ status: 'known' });
    expect(underway(change(), { data: undefined, error: new Error('there is no job `j1`') })).toEqual({
      status: 'unreadable',
      why: 'there is no job `j1`',
    });
  });

  it('is not read from a job the change does not name, nor waited for where it names none', () => {
    expect(underway(change(), { data: job(RECORDED, { id: 'j0' }), error: null })).toEqual({ status: 'reading' });
    expect(underway(Object.assign(change(), { job_id: null }), { data: undefined, error: null })).toEqual({
      status: 'unreadable',
      why: 'this change names no job',
    });
  });

  it('is everything once the change has ended, however its job did', () => {
    const over = change({ state: 'failed' });
    expect(underway(over, { data: job([], { state: 'failed' }), error: null })).toEqual({ status: 'known' });
    expect(underway(over, { data: undefined, error: new Error('gone') })).toEqual({ status: 'known' });
  });

  it('is not what the change itself holds: that ends where the device begins to be changed', () => {
    const stored = change();
    stored.targets[0]!.result = { ...PENDING, state: 'applying' };
    expect(underway(stored, { data: undefined, error: new Error('gone') })).toEqual({
      status: 'unreadable',
      why: 'gone',
    });
  });

  it('is that nobody drives it any more, once its job has failed under it', () => {
    const closed = job([], { state: 'failed', error: 'Nocturne was closed while this was running' });
    expect(underway(change(), { data: closed, error: null })).toEqual({
      status: 'interrupted',
      why: 'Nocturne was closed while this was running',
    });
  });

  it('is that nobody drives it any more, where its job was stopped and left it as it was', () => {
    // What closing Nocturne in the ordinary way makes of the job: every one is cancelled, and a radio change stays `applying`.
    for (const state of ['cancelled', 'succeeded'] as const) {
      const ended = { data: job([], { state }), error: null };
      // The job is read a moment before the change that it marked: that is no interruption yet.
      expect(underway(change(), ended)).toEqual({ status: 'reading' });
      expect(underway(change(), ended, 'another job')).toEqual({ status: 'reading' });
      expect(underway(change(), ended, 'j1')).toEqual({
        status: 'interrupted',
        why: 'the job that was applying it ended before it was done',
      });
      expect(underway(change({ state: 'rolled_back' }), ended, 'j1')).toEqual({ status: 'known' });
    }
  });
});
