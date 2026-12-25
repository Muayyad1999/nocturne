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

  it('is left as the engine wrote it, once it did', () => {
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

  it('is what the change itself holds, where the engine writes each step there', () => {
    const stored = change();
    stored.targets[0]!.result = { ...PENDING, state: 'applying' };
    expect(underway(stored, { data: undefined, error: new Error('gone') })).toEqual({ status: 'known' });
  });

  it('is that nobody drives it any more, once its job has failed under it', () => {
    const closed = job([], { state: 'failed', error: 'Nocturne was closed while this was running' });
    expect(underway(change(), { data: closed, error: null })).toEqual({
      status: 'interrupted',
      why: 'Nocturne was closed while this was running',
    });
    // The job is read a moment before the change that it marked: that is no interruption.
    expect(underway(change(), { data: job([], { state: 'succeeded' }), error: null })).toEqual({ status: 'known' });
    expect(underway(change(), { data: job([], { state: 'cancelled' }), error: null })).toEqual({ status: 'known' });
  });
});
