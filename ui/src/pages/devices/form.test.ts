import { describe, expect, it } from 'vitest';
import { COMMUNITY, deviceRow, login } from './fixtures';
import { BLANK, fromDevice, keptLogin, merge, problemsOf, sameForm, toInput, unreadable } from './form';

const CAMPUS = login('Campus', COMMUNITY);
const PLAIN = login('Plain');
const SNMP_ON = { enabled: true, icmp: true, snmp: true, interval_s: 60 };

describe('what is sent for a device', () => {
  it('keeps the login, port and interval it is monitored with', () => {
    const stored = deviceRow({
      transport: 'none',
      monitor: { ...SNMP_ON, snmp_credential_id: 'campus', snmp_port: 1161, interval_s: 300 },
    });
    expect(toInput(fromDevice(stored), stored, [CAMPUS]).monitor).toEqual({
      enabled: true,
      icmp: true,
      snmp: true,
      snmp_credential_id: 'campus',
      snmp_port: 1161,
      interval_s: 300,
    });
  });

  it('keeps what else is known about how it is monitored', () => {
    const stored = deviceRow({ monitor: { ...SNMP_ON, later: 'kept' } as never });
    expect(toInput(fromDevice(stored), stored, [])?.monitor).toMatchObject({ later: 'kept' });
  });

  it('names the login SNMP uses, and takes off the one nobody logs in with any more', () => {
    const stored = deviceRow({
      credential_id: 'campus',
      jump_device_id: 'jump',
      port: 22,
      monitor: SNMP_ON,
    });
    const monitorOnly = { ...fromDevice(stored), transport: 'none' as const };
    const sent = toInput(monitorOnly, stored, [CAMPUS]);
    expect(sent).toMatchObject({ transport: 'none', credential_id: '', jump_device_id: '', port: 0 });
    expect(sent.monitor?.snmp_credential_id).toBe('campus');
  });

  it('leaves a device that had no command line before what it was given: a camera keeps its login', () => {
    const stored = deviceRow({
      transport: 'none',
      credential_id: 'plain',
      jump_device_id: 'jump',
      port: 554,
    });
    const form = { ...fromDevice(stored), site: 'Annex' };
    expect(toInput(form, stored, [PLAIN])).toMatchObject({
      site: 'Annex',
      credential_id: 'plain',
      jump_device_id: 'jump',
      port: 554,
    });
    expect(keptLogin(form, stored, [PLAIN])).toBe(PLAIN);
    // A login that is gone is refused by the engine, and there is no field to say it at.
    expect(toInput(form, stored, [CAMPUS]).credential_id).toBe('');
  });

  it('sends back what it was given while the logins are not known', () => {
    const stored = deviceRow({ transport: 'none', credential_id: 'campus', monitor: SNMP_ON });
    const sent = toInput(fromDevice(stored), stored, null);
    expect(sent.credential_id).toBe('campus');
    expect(sent.monitor?.snmp_credential_id).toBeNull();
  });

  it('takes an empty port for the usual one and an empty interval for a minute', () => {
    const sent = toInput({ ...BLANK, address: '10.0.0.1', interval_s: '', snmp_port: ' ' }, null, []);
    expect(sent.port).toBe(0);
    expect(sent.monitor).toMatchObject({ snmp_port: null, interval_s: 60 });
  });

  it.each([
    ['no number', { interval_s: '1m', snmp_port: '16l' }],
    ['a number no device can have', { interval_s: '2', snmp_port: '70000' }],
  ])('leaves out %s in a field that is switched off', (_, fields) => {
    // It keeps nobody from saving there, and the engine would not take it.
    const typed = { address: '10.0.0.1', monitor_enabled: false, ...fields };
    expect(problemsOf({ ...BLANK, ...typed }, null, [])).toEqual({});
    expect(toInput({ ...BLANK, ...typed }, null, []).monitor).toMatchObject({
      snmp_port: null,
      interval_s: 60,
    });
    const stored = deviceRow({ monitor: { ...SNMP_ON, snmp_port: 1161, interval_s: 300 } });
    expect(toInput({ ...fromDevice(stored), ...typed }, stored, []).monitor).toMatchObject({
      snmp_port: 1161,
      interval_s: 300,
    });
  });
});

describe('a form that is open while the device changes', () => {
  it('takes the news in the fields nobody typed in, and leaves the others alone', () => {
    const before = fromDevice(deviceRow({ site: 'HQ', role: 'access', tags: ['l2'] }));
    const typed = { ...before, site: 'Block C' };
    const now = fromDevice(deviceRow({ site: 'Annex', role: 'core', tags: ['l2', 'poe'] }));
    expect(merge(typed, before, now)).toEqual({ ...now, site: 'Block C' });
  });

  it('knows whether anything is left to save', () => {
    const stored = fromDevice(deviceRow({ tags: ['l2'] }));
    expect(sameForm(stored, { ...stored, tags: ['l2'] })).toBe(true);
    expect(sameForm(stored, { ...stored, tags: ['l3'] })).toBe(false);
    expect(sameForm(stored, { ...stored, interval_s: '61' })).toBe(false);
  });
});

describe('what keeps a form from being saved', () => {
  const only = { ...BLANK, transport: 'none' as const, address: '10.0.0.9' };

  it('is SNMP switched on with nothing to ask it with', () => {
    const problems = problemsOf({ ...only, monitor_snmp: true }, null, [PLAIN]);
    expect(Object.keys(problems)).toEqual(['monitor.snmp_credential_id']);
    expect(
      problemsOf({ ...only, monitor_snmp: true, snmp_credential_id: 'campus' }, null, [CAMPUS]),
    ).toEqual({});
  });

  it('is not what was wrong before: such a device can still get another site', () => {
    const stored = deviceRow({ transport: 'none', monitor: SNMP_ON });
    expect(unreadable(stored, [PLAIN])).toBe(true);
    expect(problemsOf({ ...fromDevice(stored), site: 'Annex' }, stored, [PLAIN])).toEqual({});
  });

  it('is nothing about SNMP while the logins are not known, or nothing is monitored', () => {
    expect(problemsOf({ ...only, monitor_snmp: true }, null, null)).toEqual({});
    expect(problemsOf({ ...only, monitor_snmp: true, monitor_enabled: false }, null, [])).toEqual({});
  });

  it('is a number that is none, at its own field', () => {
    const wrong = {
      ...BLANK,
      address: '10.0.0.1',
      port: '22a',
      credential_id: 'campus',
      monitor_snmp: true,
      snmp_port: '0',
      interval_s: '1',
    };
    expect(Object.keys(problemsOf(wrong, null, [CAMPUS])).sort()).toEqual([
      'monitor.interval_s',
      'monitor.snmp_port',
      'port',
    ]);
    // A serial console has a speed, not a TCP port.
    expect(
      problemsOf({ ...BLANK, transport: 'serial', address: 'COM3', port: '115200' }, null, []),
    ).toEqual({});
  });

  it('is a missing address, but not of a simulated device', () => {
    expect(problemsOf(BLANK, null, []).address).toBeDefined();
    const simulated = deviceRow({ transport: 'sim', address: '', lab: { lab_id: 'l', node: 'AS1' } });
    expect(problemsOf(fromDevice(simulated), simulated, [])).toEqual({});
  });

  it('is nothing in a field that is not there to be put right', () => {
    // A simulated device with SNMP on: it is not asked for a login, so the lack
    // of one cannot be held against it.
    const simulated = deviceRow({
      transport: 'sim',
      lab: { lab_id: 'l', node: 'AS1' },
      monitor: SNMP_ON,
    });
    expect(problemsOf(fromDevice(simulated), simulated, [])).toEqual({});
    // "Ask every" goes with the last thing that is asked regularly.
    const typed = { ...BLANK, address: '10.0.0.1', interval_s: '1m' };
    expect(Object.keys(problemsOf(typed, null, []))).toEqual(['monitor.interval_s']);
    expect(problemsOf({ ...typed, monitor_icmp: false }, null, [])).toEqual({});
  });
});
