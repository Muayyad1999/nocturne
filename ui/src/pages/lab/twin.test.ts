import { describe, expect, it } from 'vitest';
import type { TwinCopy, TwinForecast, TwinNode } from '@/api/types/lab';
import {
  TWIN_STEPS,
  emptyAfter,
  emptyBefore,
  isTrueCopy,
  isWhole,
  linesWords,
  prospectWords,
  signInWords,
  stoppedWords,
  tableTone,
  tableWords,
  twinSteps,
} from './twin';

describe('the steps of a twin', () => {
  it('fill in one after the other, with how far the one under way is', () => {
    const steps = twinSteps({
      state: 'running',
      done: 4,
      message: 'Logging in to the copies and reading them: 2 of 5',
    });
    expect(steps.map((step) => step.state)).toEqual([
      'done',
      'done',
      'done',
      'done',
      'now',
      'waiting',
      'waiting',
    ]);
    expect(steps[4]?.detail).toBe('2 of 5');
  });

  it('show where a job that failed or was stopped ended', () => {
    const steps = twinSteps({ state: 'failed', done: 0, message: 'Reading the devices: 1 of 1' });
    expect(steps[0]?.state).toBe('stopped');
    expect(steps.slice(1).every((step) => step.state === 'waiting')).toBe(true);
  });

  it('say whether a stopped job has left a lab behind', () => {
    expect(stoppedWords({ done: TWIN_STEPS.indexOf('Building the lab') })).toContain('No lab was made');
    expect(stoppedWords({ done: TWIN_STEPS.indexOf('Starting the lab') })).toContain('stays in the list');
  });
});

describe('how true a copy is', () => {
  const copy: TwinCopy = {
    node: 'SW1',
    device_id: 'd2',
    problems: [],
    tables: [
      { kind: 'vlans', command: 'show vlan brief', known: true, same: 14, explained: 0, different: 0 },
    ],
  };
  const node: TwinNode = {
    device_id: 'd1',
    device: 'SW1',
    node: 'SW1',
    model: 'switch-l3',
    model_label: 'Layer-3 switch',
    config_source: 'running',
    config_at: 1,
    read_at: 1,
    config_lines: 207,
    accepted: 207,
    rejected: [],
    missing: [],
    interfaces_mapped: [],
    interfaces_unmapped: [],
    copy,
  };

  it('is not decided by the lines alone', () => {
    expect(linesWords(node)).toBe('207 of 207 lines');
    expect(isWhole(node)).toBe(true);
    expect(isWhole({ ...node, missing: ['VLAN 998 without its name'] })).toBe(false);
    expect(isTrueCopy(node)).toBe(true);
    expect(isTrueCopy({ ...node, copy: null })).toBe(false);
    expect(isTrueCopy({ ...node, copy: { ...copy, opened: 'Login invalid' } })).toBe(false);
    const different = copy.tables.map((table) => ({ ...table, different: 1 }));
    expect(isTrueCopy({ ...node, copy: { ...copy, tables: different } })).toBe(false);
    // What nobody could read or compare is not known to be the same.
    expect(isTrueCopy({ ...node, copy: { ...copy, problems: ['routes: timed out'] } })).toBe(false);
    const unread = copy.tables.map((table) => ({ ...table, known: false }));
    expect(isTrueCopy({ ...node, copy: { ...copy, tables: unread } })).toBe(false);
  });

  it('is told table by table, without calling an unknown one equal', () => {
    const [table] = copy.tables;
    if (!table) throw new Error('a table');
    expect(tableWords(table)).toBe('the same, all 14 rows');
    expect(tableWords({ ...table, same: 12, explained: 2 })).toBe(
      'the same, but for 2 rows the lab explains',
    );
    expect(tableWords({ ...table, same: 12, different: 2 })).toBe('2 of 14 rows differ');
    expect(tableWords({ ...table, same: 2, different: 1 })).toBe('1 of 3 rows differs');
    expect(tableWords({ ...table, same: 0 })).toBe('empty on both');
    expect(tableWords({ ...table, known: false })).toBe('not read from both');
    expect(tableTone({ ...table, known: false })).toBe('idle');
    expect(tableTone({ ...table, different: 1 })).toBe('warn');
  });
});

describe('before the press', () => {
  const of = (device: string, more: Partial<TwinForecast> = {}): TwinForecast => ({
    device_id: device,
    device,
    os: 'IOS',
    copy: 'working',
    signs_in: true,
    reason: null,
    ...more,
  });
  const mikrotik = (name: string) => of(name, { os: 'RouterOS', copy: 'empty' });

  it('each device says what its copy will be', () => {
    expect(prospectWords(of('a'))).toBe('a working copy');
    expect(prospectWords(of('a', { os: 'NX-OS', copy: 'partly' }))).toBe(
      'a copy of what the simulator understands of NX-OS, which is not all of it',
    );
    expect(prospectWords(mikrotik('a'))).toBe(
      'an empty device of that name: the simulator does not speak RouterOS',
    );
    expect(prospectWords(of('a', { os: null, copy: 'unknown' }))).toContain('its type is not set');
    expect(prospectWords(of('a', { copy: 'nothing', reason: 'it is only monitored' }))).toBe(
      'no copy: it is only monitored',
    );
  });

  it('it is said how many real devices are signed in to', () => {
    expect(signInWords([of('a'), of('b')])).toBe(
      'This signs in to 2 real devices, to read and back up what is not known yet.',
    );
    expect(signInWords([of('a'), of('b', { signs_in: false })])).toBe(
      'This signs in to 1 real device, to read and back up what is not known yet. 1 more was read and backed up before.',
    );
    expect(signInWords([of('b', { signs_in: false })])).toContain('no real device');
    // One that is not copied at all was not "read before".
    expect(signInWords([of('c', { signs_in: false, copy: 'nothing' })])).toBe('');
  });

  it('a lab of mostly empty devices is not called a twin, before and after', () => {
    expect(emptyBefore([of('a'), mikrotik('b')])).toBe('');
    expect(emptyBefore([of('a'), mikrotik('b'), mikrotik('c')])).toBe(
      'This will not be a twin of that network: 2 of 3 copies will have nothing of their device’s configuration but the name.',
    );
    // A device without a copy is not one of the copies.
    expect(emptyBefore([of('a', { copy: 'nothing' }), mikrotik('b')])).toContain('1 of 1 copy');
    expect(emptyBefore([])).toBe('');

    expect(emptyAfter([{ accepted: 12 }, { accepted: 0 }])).toBe('');
    expect(emptyAfter([{ accepted: 0 }])).toBe(
      'This is not a twin of that network: 1 of 1 copy has nothing of its device’s configuration.',
    );
  });
});
