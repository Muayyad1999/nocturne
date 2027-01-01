// @vitest-environment happy-dom
/**
 * The device form as somebody uses it who has a switch that can only be
 * watched: what is asked for, what is sent, and what is said when something is
 * missing. The engine is replaced by a small one that keeps what it is given;
 * the real one is driven in Chromium by `tests/device-login.spec.ts`.
 */

import { QueryClientProvider, type QueryClient } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import { createQueryClient } from '@/api/queryClient';
import type {
  ConnectionTest,
  Credential,
  CredentialInput,
  DeviceInput,
  DeviceRow,
} from '@/api/types/core';
import { ConfirmHost } from '@/design/Dialog';
import { useVaultGate } from '@/app/VaultGate/gate';
import { DeviceDrawer, type DeviceDrawerProps } from './DeviceDrawer';
import { COMMUNITY, deviceRow, login } from './fixtures';
import { button, choose, field, flip, group, key, press, said, settle, type } from './testing';

type Params = Record<string, unknown>;

const backend = vi.hoisted(() => ({
  rpc: vi.fn<(method: string, params?: unknown) => Promise<unknown>>(),
}));

vi.mock('@/api/client', () => ({
  rpc: backend.rpc,
  subscribe: () => () => undefined,
}));

/** What the small engine holds and answers. */
let logins: Credential[];
let answers: Record<string, (params: Params) => unknown>;

const TESTED: ConnectionTest = {
  ok: true,
  elapsed_ms: 14,
  profile_detected: false,
  warnings: [],
  snmp: {
    ok: true,
    sys_name: 'block-c',
    sys_descr: 'Cisco IOS Software, C2960X Software',
    detection: { profile_id: 'cisco_ios', method: 'snmp', evidence: 'Cisco IOS Software' },
    warnings: [],
    elapsed_ms: 14,
  },
};

let queryClient: QueryClient;
let root: Root | null = null;
let host: HTMLElement | null = null;
const onClose = vi.fn();

async function show(props: Partial<DeviceDrawerProps> = {}): Promise<void> {
  act(() =>
    root?.render(
      <QueryClientProvider client={queryClient}>
        <MemoryRouter>
          <DeviceDrawer open device={null} devices={[]} onClose={onClose} {...props} />
          <ConfirmHost />
        </MemoryRouter>
      </QueryClientProvider>,
    ),
  );
  await settle();
}

const sent = (method: string) =>
  backend.rpc.mock.calls.filter(([name]) => name === method).map(([, params]) => params as Params);

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  logins = [];
  onClose.mockReset();
  answers = {
    'app.methods': () => ['devices.test', 'probe.ping'],
    'credentials.list': () => logins,
    'profiles.list': () => ({ profiles: [{ id: 'cisco_ios', name: 'Cisco IOS' }], problems: [] }),
    'credentials.create': (params) => {
      const input = params as CredentialInput;
      const made = login(input.name ?? '', {
        version: input.snmp_version ?? '',
        has_community: Boolean(input.snmp_community),
      });
      logins = [...logins, made];
      return made;
    },
    'devices.create': (params) => {
      const { monitor, ...input } = params as DeviceInput;
      return deviceRow({ ...input, id: 'new', port: null, monitor: monitor as DeviceRow['monitor'] });
    },
    'devices.update': (params) => {
      const { monitor, ...input } = params as unknown as DeviceInput & { id: string };
      return deviceRow({ ...input, port: null, monitor: monitor as DeviceRow['monitor'], updated_at: 2 });
    },
    'devices.test': () => TESTED,
  };
  backend.rpc.mockReset();
  backend.rpc.mockImplementation(async (method, params) => {
    const answer = answers[method];
    if (!answer) throw new RpcError('unknown_method', `no such method: ${method}`);
    return answer((params ?? {}) as Params);
  });
  queryClient = createQueryClient();
  host = document.createElement('div');
  host.id = 'root';
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root?.unmount());
  host?.remove();
  root = null;
  host = null;
  queryClient.clear();
});

const SNMP = 'Interface counters and health over SNMP';

/** The box a login for the command line is typed in: it has a name of its own. */
function nameless(): ParentNode {
  const box = field('User name').closest('[class*="inline"]')?.parentElement;
  if (!box) throw new Error('no login is being typed');
  return box;
}

describe('a device that is only monitored', () => {
  it('can be given a community where SNMP is switched on, and it is kept with the device', async () => {
    await show();
    await type('Connection', 'none');
    await type('Address', '10.0.4.2');
    await flip(SNMP);
    // There is no login that could be chosen, so one is asked for at once.
    await type('Community', 'campusread');
    await type('SNMP port', '1161');
    // Not "Save this login" first: what was typed must not be lost.
    await press('Add device');

    expect(sent('credentials.create')).toEqual([
      { name: 'SNMP', snmp_version: 'v2c', snmp_community: 'campusread' },
    ]);
    const [added] = sent('devices.create') as DeviceInput[];
    expect(added).toMatchObject({ transport: 'none', address: '10.0.4.2', credential_id: '' });
    expect(added?.monitor).toMatchObject({
      snmp: true,
      snmp_credential_id: 'snmp',
      snmp_port: 1161,
      interval_s: 60,
    });
    expect(onClose).toHaveBeenCalled();
  });

  it('is not saved with SNMP switched on and nothing to ask it with', async () => {
    logins = [login('Campus', COMMUNITY)];
    await show();
    await type('Connection', 'none');
    await type('Address', '10.0.4.2');
    await flip(SNMP);
    expect(field('SNMP login').getAttribute('aria-invalid')).toBeNull();
    await press('Add device');

    expect(sent('devices.create')).toEqual([]);
    expect(onClose).not.toHaveBeenCalled();
    expect(said(field('SNMP login'))).toContain('Choose one or make a new one');
    expect(document.activeElement).toBe(field('SNMP login'));
  });

  it('says what is missing in the login that is being typed', async () => {
    await show();
    await type('Connection', 'none');
    await type('Address', '10.0.4.2');
    await flip(SNMP);
    await press('Add device');
    expect(sent('credentials.create')).toEqual([]);
    expect(said(field('Community'))).toContain('Type the community');
    expect(document.activeElement).toBe(field('Community'));
  });

  it('is asked with a login that is chosen, and the box for a new one can be left again', async () => {
    logins = [login('Campus', COMMUNITY), login('Plain')];
    await show();
    await type('Connection', 'none');
    await type('Address', '10.0.4.2');
    await flip(SNMP);

    await press('New SNMP login…');
    // The button is gone: the focus is where the work goes on.
    expect(document.activeElement).toBe(field('Community'));
    await key('Escape');
    // Escape leaves the box and not the form with everything typed in it.
    expect(onClose).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(field('SNMP login'));
    expect(field('Address').value).toBe('10.0.4.2');

    // Only what holds something to ask with is offered.
    await expect(choose('SNMP login', 'Plain')).rejects.toThrow('has no option');
    await choose('SNMP login', 'Campus');
    await press('Add device');
    expect(sent('credentials.create')).toEqual([]);
    expect((sent('devices.create') as DeviceInput[])[0]?.monitor?.snmp_credential_id).toBe('campus');
  });

  it('has the login that was just made chosen for it, by Enter as well', async () => {
    logins = [login('Campus', COMMUNITY)];
    await show();
    await type('Connection', 'none');
    await type('Address', '10.0.4.2');
    await flip(SNMP);
    await press('New SNMP login…');
    await type('Name', 'Annex', group('New SNMP login'));
    await type('Community', 'annexread');
    act(() => field('Community').focus());
    await key('Enter');
    expect(sent('credentials.create')).toHaveLength(1);
    expect(field('SNMP login').value).toBe('Annex');
    expect(document.activeElement).toBe(field('SNMP login'));
  });

  it('does not make a login twice when the device is refused after it', async () => {
    answers['devices.create'] = () => {
      throw new RpcError('conflict', 'a device called `PoE-SW-05` already exists');
    };
    await show();
    await type('Name', 'PoE-SW-05');
    await type('Connection', 'none');
    await type('Address', '10.0.4.2');
    await flip(SNMP);
    await type('Community', 'campusread');
    await press('Add device');
    expect(said(field('Name'))).toContain('already exists');
    expect(document.activeElement).toBe(field('Name'));

    // It is in the vault and chosen here, so only the device is left to add.
    expect(field('SNMP login').value).toBe('SNMP');
    await press('Add device');
    expect(sent('credentials.create')).toHaveLength(1);
    expect(sent('devices.create')).toHaveLength(2);
  });

  it('is told from the start what Nocturne will do with it', async () => {
    await show();
    expect(document.body.textContent).toContain('connects to it as soon as it is saved');
    await type('Connection', 'none');
    await type('Address', '10.0.4.2');
    expect(document.body.textContent).toContain('never logs in to it');
    // Nobody is promised a watch that nothing is switched on for.
    await flip('Reachability by ping');
    expect(document.body.textContent).toContain('nothing will be known about it');
    expect(document.body.textContent).not.toContain('starts watching it');
    await flip('Monitor this device');
    expect(document.body.textContent).toContain('reads it only when you ask');
  });

  it('has no second port and no login above, which nothing would use', async () => {
    await show();
    expect(field('Port')).toBeDefined();
    await type('Connection', 'none');
    expect(() => field('Port')).toThrow();
    expect(() => field('Credential')).toThrow();
  });
});

describe('a device that is logged in to', () => {
  it('uses the community of its own login without being asked for another', async () => {
    logins = [login('Campus', COMMUNITY)];
    const device = deviceRow({ credential_id: 'campus' });
    await show({ device, devices: [device] });
    await flip(SNMP);
    expect(field('SNMP login').value).toBe('The same as above');
    await press('Save changes');
    const [change] = sent('devices.update') as DeviceInput[];
    expect(change?.credential_id).toBe('campus');
    expect(change?.monitor).toMatchObject({ snmp: true, snmp_credential_id: null });
  });

  it('is tested with the login that is being typed, which is kept first', async () => {
    logins = [login('Old')];
    const device = deviceRow({ credential_id: 'old' });
    await show({ device, devices: [device] });
    expect(button('Test connection')).toBeDefined();
    await press('New credential');
    await type('User name', 'admin');
    await type('Password', 'right');

    // The old login would answer for the new one, and nobody would know.
    await press('Save and test connection');
    expect(sent('devices.test')).toEqual([]);
    const name = field('Name', nameless());
    expect(said(name)).toBe('Give the login a name.');
    expect(document.activeElement).toBe(name);

    await type('Name', 'Campus', nameless());
    await press('Save and test connection');
    expect(sent('credentials.create')).toEqual([
      { name: 'Campus', username: 'admin', password: 'right' },
    ]);
    expect((sent('devices.update') as DeviceInput[])[0]?.credential_id).toBe('campus');
    expect(sent('devices.test')).toEqual([{ id: 'sw1' }]);
  });

  it('keeps the SNMP login it has when something else is edited', async () => {
    logins = [login('Plain'), login('Campus', COMMUNITY)];
    const device = deviceRow({
      credential_id: 'plain',
      monitor: {
        enabled: true,
        icmp: true,
        snmp: true,
        snmp_credential_id: 'campus',
        snmp_port: 1161,
        interval_s: 300,
      },
    });
    await show({ device, devices: [device] });
    expect(field('SNMP login').value).toBe('Campus');
    await type('Site', 'Annex');
    await press('Save changes');
    const [change] = sent('devices.update') as DeviceInput[];
    expect(change).toMatchObject({ site: 'Annex', credential_id: 'plain', monitor: device.monitor });
  });
});

describe('an open form', () => {
  it('says which device is listed at the address already, and never that it is its own', async () => {
    const known = deviceRow({ id: 'known', name: 'PoE-SW-05', address: '10.1.0.5' });
    await show({ devices: [known, deviceRow({ id: 'practice', name: 'R1', address: '10.1.0.9', lab: { lab_id: 'l', node: 'R1' } })] });
    await type('Address', ' 10.1.0.5 ');
    expect(document.body.textContent).toContain('“PoE-SW-05” is listed at this address already.');
    expect([...document.querySelectorAll('a')].find((link) => link.textContent === 'Look at it')?.getAttribute('href')).toBe(
      '/devices/known',
    );
    // One of a lab is in no one's way, and neither is the next address.
    await type('Address', '10.1.0.9');
    expect(document.body.textContent).not.toContain('at this address already');
    act(() => root?.unmount());

    root = createRoot(host as HTMLElement);
    await show({ device: known, devices: [known] });
    expect(document.body.textContent).not.toContain('at this address already');
  });

  it('is not put back by a poll, and takes what was changed elsewhere in the rest', async () => {
    const device = deviceRow({ site: 'HQ', role: 'access' });
    await show({ device, devices: [device] });
    await type('Site', 'Annex');

    // The same device a poll later: another object, the same settings.
    const polled = { ...device, state: { ...device.state, reachable: true, last_checked: 5 } };
    await show({ device: polled, devices: [polled] });
    expect(field('Site').value).toBe('Annex');

    const elsewhere = { ...polled, site: 'Cellar', role: 'core', updated_at: 9 };
    await show({ device: elsewhere, devices: [elsewhere] });
    expect(field('Site').value).toBe('Annex');
    expect(field('Role').value).toBe('core');
  });

  it('says a refusal at the field it is about', async () => {
    logins = [login('Campus', COMMUNITY)];
    answers['devices.update'] = () => {
      throw new RpcError('invalid', 'the selected SNMP login no longer exists', {
        field: 'monitor.snmp_credential_id',
      });
    };
    const device = deviceRow({
      transport: 'none',
      monitor: { enabled: true, icmp: true, snmp: true, snmp_credential_id: 'campus', interval_s: 60 },
    });
    await show({ device, devices: [device] });
    await type('Site', 'Annex');
    await press('Save changes');
    expect(said(field('SNMP login'))).toBe('the selected SNMP login no longer exists');
    expect(document.querySelector('[role="alert"]')).toBeNull();
    expect(onClose).not.toHaveBeenCalled();
  });

  it('keeps the login of a device that is only monitored, says so, and takes it off when asked', async () => {
    logins = [login('Campus', COMMUNITY)];
    const device = deviceRow({
      transport: 'none',
      credential_id: 'campus',
      monitor: { enabled: true, icmp: true, snmp: true, interval_s: 60 },
    });
    await show({ device, devices: [device] });
    expect(document.body.textContent).toContain('The login “Campus” is kept with it.');
    await type('Site', 'Annex');
    await press('Save changes');
    expect(sent('devices.update')[0]).toMatchObject({ site: 'Annex', credential_id: 'campus' });

    await press('Take it off');
    expect(document.body.textContent).not.toContain('is kept with it');
    await press('Save changes');
    // SNMP was asked with it, and still is.
    expect(sent('devices.update')[1]).toMatchObject({
      credential_id: '',
      monitor: { snmp: true, snmp_credential_id: 'campus' },
    });
  });

  it('asks SNMP with the login that was taken off, when that is what it was asked with', async () => {
    logins = [login('Campus', COMMUNITY)];
    const device = deviceRow({
      transport: 'none',
      credential_id: 'campus',
      monitor: { enabled: true, icmp: true, snmp: true, interval_s: 60 },
    });
    await show({ device, devices: [device] });
    await press('Take it off');
    expect(field('SNMP login').value).toBe('Campus');
    await press('Save changes');
    expect(sent('devices.update')[0]).toMatchObject({
      credential_id: '',
      monitor: { snmp: true, snmp_credential_id: 'campus' },
    });
  });

  it('asks whether a login stays that was made for a device which is then not added', async () => {
    answers['credentials.delete'] = ({ id }) => {
      logins = logins.filter((kept) => kept.id !== id);
      return null;
    };
    await show();
    await type('Address', '10.0.4.2');
    await flip(SNMP);
    await type('Community', 'campusread');
    await press('Save this login');
    await press('Cancel');
    expect(onClose, 'the question comes first').not.toHaveBeenCalled();
    expect(document.body.textContent).toContain('Keep the login “SNMP”?');
    await press('Take out of the vault');
    expect(sent('credentials.delete')).toEqual([{ id: 'snmp' }]);
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('leaves the login in the vault when that is the answer, and the one for the command line as well', async () => {
    await show();
    await press('New credential');
    await type('Name', 'Campus', nameless());
    await type('Password', 'secret');
    await press('Save credential');
    await press('Cancel');
    expect(document.body.textContent).toContain('Keep the login “Campus”?');
    await press('Keep it');
    expect(sent('credentials.delete')).toEqual([]);
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('asks nothing about a login that a device uses, or that was there before', async () => {
    logins = [login('Campus', COMMUNITY)];
    await show();
    await press('Cancel');
    expect(onClose).toHaveBeenCalledTimes(1);

    await type('Address', '10.0.4.2');
    await type('Connection', 'none');
    await flip(SNMP);
    await press('New SNMP login…');
    await type('Community', 'campusread');
    await press('Save this login');
    await press('Add device');
    expect(onClose).toHaveBeenCalledTimes(2);
    expect(document.body.textContent).not.toContain('Keep the login');
  });

  it('asks nothing about a login while the device that will use it is being saved', async () => {
    answers['devices.create'] = () => new Promise(() => {});
    await show();
    await type('Address', '10.0.4.2');
    await type('Connection', 'none');
    await flip(SNMP);
    await type('Community', 'campusread');
    await press('Save this login');
    await press('Add device');
    await key('Escape');
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(document.body.textContent).not.toContain('Keep the login');
  });

  it('asks nothing about a login that another device took meanwhile', async () => {
    await show();
    await type('Address', '10.0.4.2');
    await flip(SNMP);
    await type('Community', 'campusread');
    await press('Save this login');
    await show({ devices: [deviceRow({ monitor: { enabled: true, icmp: true, snmp: true, snmp_credential_id: 'snmp', interval_s: 60 } })] });
    await press('Cancel');
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('of a switch without management needs a name and no address, and promises no watch', async () => {
    await show();
    await type('Connection', 'none');
    expect(document.body.textContent).toContain('it is on the list, and not watched');
    expect(field('Monitor this device').checked).toBe(false);
    expect(field('Monitor this device').disabled).toBe(true);
    await press('Add device');
    expect(said(field('Name'))).toContain('Give it a name');
    expect(said(field('Address'))).not.toContain('Type the address');
    expect(sent('devices.create')).toEqual([]);

    await type('Name', 'ATTIC-B');
    expect(document.body.textContent).toContain('It has no address, so there is nobody to ask.');
    await press('Add device');
    expect(sent('devices.create')[0]).toMatchObject({ name: 'ATTIC-B', address: '', transport: 'none' });
    expect(onClose).toHaveBeenCalled();
  });

  it('still needs an address where somebody logs in', async () => {
    await show();
    await type('Name', 'core-1');
    await press('Add device');
    expect(said(field('Address'))).toContain('Type the address');
    expect(sent('devices.create')).toEqual([]);
  });

  it('offers to watch a device that is given an address, which nobody could before', async () => {
    const device = deviceRow({
      name: 'ATTIC-B',
      address: '',
      transport: 'none',
      monitor: { enabled: false, icmp: true, snmp: false, interval_s: 60 },
    });
    await show({ device, devices: [device], at: 'monitoring' });
    expect(document.activeElement, 'it starts with somewhere to ask').toBe(field('Address'));
    await type('Address', '10.0.4.9');
    await press('Watch it from now on');
    await press('Save changes');
    expect(sent('devices.update')[0]).toMatchObject({ address: '10.0.4.9', monitor: { enabled: true } });
  });

  it('can have its vault unlocked without being left, which would lose what was typed in it', async () => {
    answers['credentials.create'] = () => {
      throw new RpcError('unauthorized', 'the credential vault is locked', { reason: 'vault_locked' });
    };
    await show();
    await type('Address', '10.0.4.2');
    await flip(SNMP);
    await type('Community', 'campusread');
    await press('Save this login');
    useVaultGate.setState({ carriedOn: 1 });
    await press('Unlock the vault…');
    expect(useVaultGate.getState().carriedOn, 'the question is asked again').toBeNull();
    expect(field('Community').value).toBe('campusread');
    await press('Cancel');

    // The login of the command line, which has the lock for a reason and not its name.
    await press('New credential');
    await type('Name', 'Campus', nameless());
    await type('Password', 'secret');
    await press('Save credential');
    expect(said(field('Name', nameless()))).not.toContain('locked');
    useVaultGate.setState({ carriedOn: 1 });
    await press('Unlock the vault…');
    expect(useVaultGate.getState().carriedOn).toBeNull();

    // Started anew, it is not held against the next one.
    await press('Cancel');
    await press('New credential');
    expect(document.body.textContent).not.toContain('vault is locked');
  });

  it('says how many other devices a login that is changed here belongs to', async () => {
    logins = [login('Campus', COMMUNITY)];
    const snmp = (over: object) => ({ enabled: true, icmp: true, snmp: true, interval_s: 60, ...over });
    const device = deviceRow({ transport: 'none', monitor: snmp({ snmp_credential_id: 'campus' }) });
    await show({
      device,
      devices: [
        device,
        deviceRow({ id: 'own', monitor: snmp({ snmp_credential_id: 'campus' }) }),
        // Asked with the login of its command line, which is the same one.
        deviceRow({ id: 'shared', credential_id: 'campus', monitor: snmp({}) }),
        deviceRow({ id: 'other', credential_id: 'campus', monitor: snmp({ snmp_credential_id: 'plain' }) }),
        deviceRow({ id: 'off', credential_id: 'campus', monitor: snmp({ snmp: false }) }),
      ],
    });
    await press('Change “Campus”…');
    expect(document.body.textContent).toContain('2 other devices use this login');
  });

  it('says a refusal at the end when the field it is about is not there', async () => {
    // Whoever may not read the logins cannot take one off this way either.
    answers['credentials.list'] = () => {
      throw new RpcError('unauthorized', 'the logins are not for you');
    };
    answers['devices.update'] = () => {
      throw new RpcError('invalid', 'the selected credential no longer exists', {
        field: 'credential_id',
      });
    };
    const device = deviceRow({ transport: 'none', credential_id: 'gone' });
    await show({ device, devices: [device] });
    await type('Site', 'Annex');
    await press('Save changes');
    expect(document.querySelector('[role="alert"]')?.textContent).toBe(
      'the selected credential no longer exists',
    );
    expect(onClose).not.toHaveBeenCalled();
  });

  it('of a simulated device can be saved whatever is switched on in it', async () => {
    const device = deviceRow({
      name: 'AS1',
      transport: 'sim',
      lab: { lab_id: 'l', node: 'AS1' },
      monitor: { enabled: true, icmp: true, snmp: true, interval_s: 60 },
    });
    await show({ device, devices: [device] });
    await type('Site', 'Lab');
    await press('Save changes');
    expect(sent('devices.update')[0]).toMatchObject({ site: 'Lab', monitor: { snmp: true } });
    expect(onClose).toHaveBeenCalled();
  });

  it('opened for how a device is monitored starts at the login that is missing', async () => {
    logins = [login('Campus', COMMUNITY)];
    const device = deviceRow({
      transport: 'none',
      monitor: { enabled: true, icmp: true, snmp: true, interval_s: 60 },
    });
    await show({ device, devices: [device], at: 'monitoring' });
    expect(document.activeElement).toBe(field('SNMP login'));
    // Somebody was sent here by "SNMP cannot be read": it says why at once.
    expect(said(field('SNMP login'))).toContain('There is no login to ask it with');
  });

  it('opened at the same place for a device that is not monitored starts at the switch that is off', async () => {
    logins = [login('Campus', COMMUNITY)];
    const device = deviceRow({
      transport: 'none',
      monitor: { enabled: false, icmp: true, snmp: true, interval_s: 60 },
    });
    await show({ device, devices: [device], at: 'monitoring' });
    // The login cannot be chosen yet, and what cannot be used takes no focus.
    expect(field('SNMP login').disabled).toBe(true);
    expect(document.activeElement).toBe(field('Monitor this device'));
  });
});

/** What stood in each part of the form at the moment it was scrolled to. */
function watchWhatIsBroughtIntoSight(): string[] {
  const stoodThere: string[] = [];
  vi.spyOn(Element.prototype, 'scrollIntoView').mockImplementation(function (this: Element) {
    stoodThere.push(this.textContent ?? '');
  });
  return stoodThere;
}

describe('“Check it works”', () => {
  const monitored = deviceRow({
    transport: 'none',
    monitor: { enabled: true, icmp: true, snmp: true, snmp_credential_id: 'campus', interval_s: 60 },
  });

  it('asks SNMP of a device that is only monitored, and offers the type it was recognised as', async () => {
    logins = [login('Campus', COMMUNITY)];
    await show({ device: monitored, devices: [monitored] });
    await press('Test SNMP');
    expect(sent('devices.test')).toEqual([{ id: 'sw1' }]);
    const answer = document.querySelector('[role="status"]')?.textContent ?? '';
    expect(answer).toContain('SNMP answers: it calls itself block-c');
    expect(answer).not.toContain('Log in');

    await press('Use this device type');
    expect(field('Device type').value).toBe('Cisco IOS');
    await press('Save changes');
    expect(sent('devices.update')[0]).toMatchObject({ profile: 'cisco_ios' });
  });

  it('brings the whole answer into sight, and not only the shorter box that waits for it', async () => {
    logins = [login('Campus', COMMUNITY)];
    await show({ device: monitored, devices: [monitored] });
    const stoodThere = watchWhatIsBroughtIntoSight();
    await press('Test SNMP');
    expect(stoodThere.at(0)).toBe('');
    expect(stoodThere.at(-1)).toContain('SNMP answers: it calls itself block-c');
  });

  it('offers the name the device gives itself in place of its address', async () => {
    logins = [login('Campus', COMMUNITY)];
    const unnamed = { ...monitored, name: monitored.address };
    await show({ device: unnamed, devices: [unnamed] });
    await press('Test SNMP');
    await press('Call it “block-c”');
    expect(field('Name').value).toBe('block-c');
    // Taken: it is not offered twice.
    expect(() => button('Call it “block-c”')).toThrow();
    await press('Save changes');
    expect(sent('devices.update')[0]).toMatchObject({ name: 'block-c' });
  });

  it('says that it saves first when something was changed', async () => {
    logins = [login('Campus', COMMUNITY)];
    await show({ device: monitored, devices: [monitored] });
    await type('SNMP port', '1161');
    await press('Save and test SNMP');
    expect(sent('devices.update')).toHaveLength(1);
    expect(sent('devices.test')).toHaveLength(1);
    // Saved now: the next press only tests.
    expect(button('Test SNMP')).toBeDefined();
  });

  it('pings a device that is only watched for being there, before it is saved', async () => {
    answers['probe.ping'] = () => ({ job_id: 'j1', run_id: 'r1' });
    answers['jobs.get'] = () => ({
      id: 'j1',
      state: 'succeeded',
      result: { address: '10.0.4.9', sent: 3, received: 3, avg_ms: 0.42 },
    });
    await show();
    await type('Connection', 'none');
    await type('Address', '10.0.4.9');
    await press('Ping it');
    expect(sent('probe.ping')).toEqual([{ host: '10.0.4.9', count: 3 }]);
    expect(document.querySelector('[role="status"]')?.textContent).toBe('It answers: 3 of 3, 0.4 ms');
    expect(sent('devices.create')).toEqual([]);
  });

  it('offers a ping when SNMP is silent, to tell a dead switch from a wrong community', async () => {
    logins = [login('Campus', COMMUNITY)];
    answers['devices.test'] = (): ConnectionTest => ({
      ok: false,
      failed_at: 'snmp',
      elapsed_ms: 6000,
      profile_detected: false,
      warnings: [],
      snmp: {
        ok: false,
        warnings: [],
        elapsed_ms: 6000,
        error: { code: 'timeout', message: '`sw1` does not answer SNMP at 10.0.0.1:161' },
      },
    });
    let ended = false;
    answers['probe.ping'] = () => ({ job_id: 'j1', run_id: 'r1' });
    answers['jobs.get'] = () => ({
      id: 'j1',
      state: ended ? 'succeeded' : 'running',
      result: ended ? { address: '10.0.0.1', sent: 3, received: 0, avg_ms: null } : null,
    });
    await show({ device: monitored, devices: [monitored] });
    await press('Test SNMP');
    expect(document.body.textContent).toContain('SNMP does not answer');
    const stoodThere = watchWhatIsBroughtIntoSight();
    await press('Ping it');
    expect(document.body.textContent).not.toContain('No answer to 3 pings');
    ended = true;
    await act(() => queryClient.invalidateQueries());
    await settle();
    expect(document.body.textContent).toContain('No answer to 3 pings');
    // It stands below the answer it was asked after, where the form has ended:
    // both that something is happening and what came of it have to be seen.
    expect(stoodThere).toHaveLength(2);
    expect(stoodThere[1]).toContain('No answer to 3 pings');
  });
});
