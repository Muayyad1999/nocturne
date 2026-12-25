import { describe as group, expect, it } from 'vitest';
import type { DeviceRow } from '@/api/types/core';
import { consequences, describe, editProblems, namesOf, NOTHING, paramsOf } from './bulk';
import { COMMUNITY, deviceRow, login } from './fixtures';

const CAMPUS = login('Campus', COMMUNITY);
const PLAIN = login('Plain');
const names = (rows: readonly DeviceRow[]) => rows.map((row) => row.name);
const words = (edits: Partial<typeof NOTHING>) =>
  describe({ ...NOTHING, ...edits }, (id) => id, (id) => (id === 'campus' ? 'Campus' : id));

group('what a bulk edit says it will do', () => {
  it('says how the devices will be monitored, in the words of the form', () => {
    expect(
      words({ monitor_snmp: true, snmp_credential_id: 'campus', snmp_port: '1161', interval_s: '300' }),
    ).toEqual([
      'switch SNMP on',
      'ask over SNMP with “Campus”',
      'ask on SNMP port 1161',
      'ask every 5m',
    ]);
    expect(words({ snmp_credential_id: '', snmp_port: '' })).toEqual([
      'ask over SNMP with the credential each device logs in with',
      'ask on the usual SNMP port, 161',
    ]);
  });

  it('sends only what was ticked', () => {
    expect(paramsOf(['a'], NOTHING)).toEqual({ ids: ['a'] });
    expect(
      paramsOf(['a', 'b'], {
        ...NOTHING,
        monitor_snmp: false,
        snmp_credential_id: '',
        snmp_port: '',
        interval_s: '60',
      }),
    ).toEqual({ ids: ['a', 'b'], monitor_snmp: false, snmp_credential_id: '', snmp_port: 0, interval_s: 60 });
  });

  it('holds back a number that is none, and only one that was ticked', () => {
    expect(editProblems(NOTHING)).toEqual({});
    expect(Object.keys(editProblems({ ...NOTHING, snmp_port: '70000', interval_s: '' }))).toEqual([
      'snmp_port',
      'interval_s',
    ]);
  });
});

group('what a bulk edit leads to', () => {
  const only = deviceRow({ name: 'onv-1', transport: 'none' });
  const ssh = deviceRow({ name: 'core', credential_id: 'campus' });
  const plain = deviceRow({ name: 'edge', credential_id: 'plain' });
  const lab = deviceRow({ name: 'AS1', transport: 'sim', lab: { lab_id: 'l', node: 'AS1' } });
  const all = [only, ssh, plain, lab];
  const logins = [CAMPUS, PLAIN];

  it('names the devices that would be switched on with nothing to ask them with', () => {
    const { unreadable, simulated } = consequences(all, { ...NOTHING, monitor_snmp: true }, logins);
    expect(names(unreadable)).toEqual(['onv-1', 'edge']);
    expect(names(simulated)).toEqual(['AS1']);
    const given = { ...NOTHING, monitor_snmp: true, snmp_credential_id: 'campus' };
    expect(consequences(all, given, logins).unreadable).toEqual([]);
  });

  it('sees that another credential takes the community away', () => {
    const read = { ...ssh, monitor: { ...ssh.monitor, snmp: true } };
    expect(names(consequences([read], { ...NOTHING, credential_id: 'plain' }, logins).unreadable)).toEqual([
      'core',
    ]);
  });

  it('does not count what was so before', () => {
    const broken = { ...only, monitor: { ...only.monitor, snmp: true } };
    expect(consequences([broken], { ...NOTHING, site: 'HQ' }, logins).unreadable).toEqual([]);
  });

  it('keeps a long list of names short', () => {
    expect(namesOf([only])).toBe('onv-1');
    expect(namesOf([only, ssh])).toBe('onv-1 and core');
    expect(namesOf(all)).toBe('onv-1, core, edge and 1 more');
  });
});
