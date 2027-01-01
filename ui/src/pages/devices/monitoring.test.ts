import { describe, expect, it } from 'vitest';
import { BLANK, type DeviceForm } from './form';
import { COMMUNITY, deviceRow, login, USER } from './fixtures';
import {
  checkOf,
  checkOfDevice,
  draftInput,
  draftOf,
  draftProblem,
  draftTouched,
  freeName,
  hostOf,
  intervalProblem,
  loginProblem,
  newDraft,
  ownName,
  portProblem,
  snmpChoice,
  snmpLogin,
  snmpLoginOptions,
  wayProblem,
} from './monitoring';

const CAMPUS = login('Campus', COMMUNITY);
const PLAIN = login('Plain');
const SECURE = login('Secure', USER);

function form(over: Partial<DeviceForm>): DeviceForm {
  return { ...BLANK, address: '10.0.0.1', monitor_snmp: true, ...over };
}

describe('the login SNMP asks with', () => {
  it('is the one of the command line when that holds a community, and is offered first', () => {
    const over = form({ credential_id: 'campus' });
    expect(snmpLogin(over, [SECURE, CAMPUS])?.name).toBe('Campus');
    expect(snmpLoginOptions(over, [SECURE, CAMPUS])).toEqual([
      { value: '', label: 'The same as above', description: 'Campus, version 2c' },
      { value: 'secure', label: 'Secure', description: 'version 3, user nocturne' },
    ]);
    expect(loginProblem(over, [SECURE, CAMPUS])).toBeNull();
  });

  it('cannot be the one of the command line when that holds none, and the reason stands beside it', () => {
    const over = form({ credential_id: 'plain' });
    expect(snmpLogin(over, [PLAIN, SECURE])).toBeNull();
    const [first, last] = snmpLoginOptions(over, [PLAIN, SECURE]);
    expect(first?.label).toBe('Secure');
    expect(last).toEqual({
      value: '',
      label: 'The same as above',
      description: 'Plain holds no SNMP community',
      disabled: true,
    });
    expect(loginProblem(over, [PLAIN, SECURE])).toContain('“Plain” holds no SNMP community');
  });

  it('is asked for when a device is only monitored: nothing stands above it', () => {
    const over = form({ transport: 'none' });
    expect(snmpChoice(over, [CAMPUS, PLAIN])).toBeNull();
    expect(loginProblem(over, [CAMPUS, PLAIN])).toContain('Choose one or make a new one');
    expect(snmpLoginOptions(over, [CAMPUS, PLAIN]).map((option) => option.label)).toEqual(['Campus']);
  });

  it('is shown when the engine would fall back to one left over from a command line', () => {
    const over = form({ transport: 'none', credential_id: 'campus' });
    expect(snmpChoice(over, [CAMPUS])).toBe('campus');
    expect(loginProblem(over, [CAMPUS])).toBeNull();
    // One without a community is not what anything is asked with.
    expect(snmpChoice(form({ transport: 'none', credential_id: 'plain' }), [PLAIN])).toBeNull();
  });

  it('goes before the one of the command line when it was chosen', () => {
    const over = form({ credential_id: 'campus', snmp_credential_id: 'secure' });
    expect(snmpLogin(over, [CAMPUS, SECURE])?.name).toBe('Secure');
    // The one above stays in the list once, not twice.
    expect(snmpLoginOptions(over, [CAMPUS, SECURE]).map((option) => option.value)).toEqual(['', 'secure']);
  });

  it('is missed when it was deleted, or lost its community', () => {
    expect(loginProblem(form({ snmp_credential_id: 'gone' }), [CAMPUS])).toContain('no longer exists');
    expect(loginProblem(form({ snmp_credential_id: 'plain' }), [PLAIN])).toContain('“Plain” holds no');
  });

  it('is not asked about while SNMP is off', () => {
    expect(loginProblem(form({ transport: 'none', monitor_snmp: false }), [])).toBeNull();
  });
});

describe('what is typed beside it', () => {
  it('takes the ports and intervals the engine takes, and nothing for the usual ones', () => {
    for (const fine of ['', '1', '161', ' 1161 ', '65535']) expect(portProblem(fine), fine).toBeNull();
    for (const wrong of ['0', '65536', '16l', '-1', '1.5']) expect(portProblem(wrong), wrong).not.toBeNull();
    for (const fine of ['', '5', '60', '86400']) expect(intervalProblem(fine), fine).toBeNull();
    for (const wrong of ['4', '86401', '1m']) expect(intervalProblem(wrong), wrong).not.toBeNull();
  });

  it('says that SNMP needs an address where a login would do with a name', () => {
    expect(wayProblem(form({ address: 'sw1.campus.example' }))).toContain(
      '“sw1.campus.example” is not one',
    );
    for (const fine of ['10.0.0.1', '10.0.0.1:1161', '2001:db8::1', '[2001:db8::1]:161', '']) {
      expect(wayProblem(form({ address: fine })), fine).toBeNull();
    }
    expect(wayProblem(form({ address: 'sw1', monitor_snmp: false }))).toBeNull();
    // Nobody can write an address where the name of a serial port has to stand.
    const serial = wayProblem(form({ transport: 'serial', address: 'COM3' }));
    expect(serial).toContain('its serial port');
    expect(serial).not.toContain('Write the IP address');
  });

  it('says that SNMP does not go through the jump host the login goes through', () => {
    const behind = form({ jump_device_id: 'gate' });
    expect(wayProblem(behind)).toContain('straight to 10.0.0.1');
    expect(wayProblem({ ...behind, monitor_snmp: false })).toBeNull();
    // One that is only monitored has nobody log in to it, through anything.
    expect(wayProblem({ ...behind, transport: 'none' })).toBeNull();
  });

  it('pings the host and not its port', () => {
    expect(hostOf('10.0.0.1:2222')).toBe('10.0.0.1');
    expect(hostOf('[2001:db8::1]:161')).toBe('2001:db8::1');
    expect(hostOf(' 2001:db8::1 ')).toBe('2001:db8::1');
    expect(hostOf('sw1.example')).toBe('sw1.example');
  });
});

describe('what a device calls itself', () => {
  it('is offered as its name when it is listed by its address, and only then', () => {
    expect(ownName({ name: '', address: '10.0.0.1' }, 'PoE-SW-05')).toBe('PoE-SW-05');
    expect(ownName({ name: '10.0.0.1', address: '10.0.0.1' }, 'PoE-SW-05')).toBe('PoE-SW-05');
    expect(ownName({ name: '10.0.0.1', address: '10.0.0.1:2222' }, 'PoE-SW-05')).toBe('PoE-SW-05');
    // Somebody called it something else on purpose.
    expect(ownName({ name: 'Annex', address: '10.0.0.1' }, 'PoE-SW-05')).toBeNull();
    expect(ownName({ name: '', address: '10.0.0.1' }, '  ')).toBeNull();
    expect(ownName({ name: '', address: '10.0.0.1' }, null)).toBeNull();
    // Called that already, by its address.
    expect(ownName({ name: '10.0.0.1', address: '10.0.0.1' }, '10.0.0.1')).toBeNull();
  });
});

describe('what “Check it works” tries', () => {
  it('asks everything that is switched on', () => {
    expect(checkOf(form({ monitor_snmp: false }), false)).toEqual({ by: 'test', login: true, snmp: false });
    expect(checkOf(form({}), false)).toEqual({ by: 'test', login: true, snmp: true });
    expect(checkOf(form({ transport: 'none' }), false)).toEqual({ by: 'test', login: false, snmp: true });
  });

  it('pings a device that is only watched for being there', () => {
    expect(checkOf(form({ transport: 'none', monitor_snmp: false }), false)).toEqual({ by: 'ping' });
  });

  it('has nothing to try when nothing is switched on', () => {
    const off = form({ transport: 'none', monitor_snmp: false, monitor_icmp: false });
    expect(checkOf(off, false)).toEqual({ by: 'nothing' });
    expect(checkOf({ ...off, monitor_icmp: true, monitor_enabled: false }, false)).toEqual({ by: 'nothing' });
  });

  it('never promises SNMP of a simulated device', () => {
    const simulated = deviceRow({
      transport: 'sim',
      lab: { lab_id: 'l', node: 'AS1' },
      monitor: { enabled: true, icmp: true, snmp: true, interval_s: 60 },
    });
    expect(checkOfDevice(simulated)).toEqual({ by: 'test', login: true, snmp: false });
  });
});

describe('a login typed in place', () => {
  it('has a name already, one that is free', () => {
    expect(newDraft([]).name).toBe('SNMP');
    expect(newDraft([login('snmp'), login('SNMP 2')]).name).toBe('SNMP 3');
    expect(freeName('Campus', [CAMPUS])).toBe('Campus 2');
  });

  it('says which field is missing, one at a time', () => {
    const fresh = newDraft([]);
    expect(draftProblem(fresh)?.field).toBe('community');
    expect(draftProblem({ ...fresh, community: 'campusread' })).toBeNull();
    expect(draftProblem({ ...fresh, community: 'campusread', name: ' ' })?.field).toBe('name');

    const third = { ...fresh, version: 'v3' as const };
    expect(draftProblem(third)?.field).toBe('user');
    expect(draftProblem({ ...third, user: 'nocturne' })?.field).toBe('auth_password');
    const half = { ...third, user: 'nocturne', auth_password: 'long-enough' };
    expect(draftProblem(half)?.field).toBe('priv_password');
    expect(draftProblem({ ...half, priv_protocol: '' })).toBeNull();
    expect(draftProblem({ ...third, user: 'nocturne', auth_protocol: '' })).toBeNull();
  });

  it('sends nothing it was not told: an empty secret stays as it is stored', () => {
    const changed = draftOf(CAMPUS);
    expect(draftProblem(changed)).toBeNull();
    expect(draftInput(changed)).toEqual({ snmp_version: 'v2c' });
    expect(draftInput({ ...changed, community: 'other' })).toEqual({
      snmp_version: 'v2c',
      snmp_community: 'other',
    });
  });

  it('leaves privacy out where there is no authentication, which SNMP does not have', () => {
    const open = { ...draftOf(SECURE), auth_protocol: '', priv_password: 'typed-before' };
    expect(draftInput(open)).toEqual({
      snmp_version: 'v3',
      snmp_user: 'nocturne',
      snmp_auth_protocol: '',
      snmp_priv_protocol: '',
    });
  });

  it('knows when closing it would lose something', () => {
    const fresh = newDraft([]);
    expect(draftTouched(fresh)).toBe(false);
    // Another version is not worth a question; a secret is.
    expect(draftTouched({ ...fresh, version: 'v3' })).toBe(false);
    expect(draftTouched({ ...fresh, community: 'c' })).toBe(true);
    expect(draftTouched({ ...fresh, version: 'v3', user: 'n' })).toBe(true);
    expect(draftTouched(draftOf(SECURE))).toBe(false);
    expect(draftTouched({ ...draftOf(SECURE), auth_protocol: 'sha512' })).toBe(true);
  });
});
