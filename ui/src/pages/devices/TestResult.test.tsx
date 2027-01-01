// @vitest-environment happy-dom
/**
 * "Test connection" is where a user decides whether to trust Nocturne with
 * their network, so what it prints is worth a test of its own — including the
 * case this build's engine cannot produce on a machine with no device to
 * reach: a connection that *worked*, but only with legacy SSH algorithms.
 */

import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ConnectionTest } from '@/api/types/core';
import { useHostKeyQuestions } from '@/app/HostKeyDialog/asked';
import { hostKeyId } from '@/app/HostKeyDialog/words';
import { useVaultGate } from '@/app/VaultGate/gate';
import { TestResult, type TestResultProps } from './TestResult';

let root: Root | null = null;
let host: HTMLElement | null = null;

function render(result: ConnectionTest, props: Partial<TestResultProps> = {}): string {
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  act(() => {
    root?.render(<TestResult result={result} profileName={(id) => `Named ${id}`} {...props} />);
  });
  return host.textContent ?? '';
}

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
});

afterEach(() => {
  act(() => root?.unmount());
  host?.remove();
  root = null;
  host = null;
});

const OK: ConnectionTest = {
  ok: true,
  elapsed_ms: 1_234,
  hostname: 'CORE-SW1',
  profile: 'cisco_ios',
  profile_detected: true,
  warnings: [],
  info: {
    kind: 'ssh',
    peer: '10.0.0.1:22',
    legacy_crypto: false,
    via: [],
    kex: 'curve25519-sha256',
    cipher: 'aes256-gcm@openssh.com',
    host_key_algorithm: 'ssh-ed25519',
    host_key_fingerprint: 'SHA256:abc',
  },
  detection: { profile_id: 'cisco_ios', method: 'banner', evidence: 'Cisco IOS Software' },
};

describe('a successful test', () => {
  it('says what answered, what it is, and how it was worked out', () => {
    const text = render(OK);
    expect(text).toContain('Connected and logged in');
    expect(text).toContain('CORE-SW1');
    expect(text).toContain('Named cisco_ios (detected)');
    expect(text).toContain('10.0.0.1:22');
    expect(text).toContain('SHA256:abc');
    expect(text).toContain('login banner');
  });

  it('shows a warning even though the connection worked', () => {
    const text = render({
      ...OK,
      info: { ...OK.info!, legacy_crypto: true },
      warnings: [
        'Connected with legacy SSH algorithms that modern clients refuse; the device’s SSH configuration or software should be updated.',
      ],
    });
    expect(text).toContain('Connected and logged in');
    expect(text).toContain('legacy SSH algorithms');
  });
});

describe('a failed test', () => {
  it('names the stage it stopped at and what to look at', () => {
    const text = render({
      ok: false,
      failed_at: 'login',
      error: { code: 'auth', message: 'core-sw1: authentication failed.' },
      elapsed_ms: 820,
      profile_detected: false,
      warnings: [],
    });
    expect(text).toContain('Could not connect');
    expect(text).toContain('authentication failed');
    expect(text).toContain('check the credential');
    // The stages are listed, with the failed one marked.
    expect(host?.querySelector('[data-state="failed"]')?.textContent).toContain('Log in');
    expect(host?.querySelector('[data-state="done"]')?.textContent).toContain('Reach the device');
  });

  it('does not invent facts it was not given', () => {
    const text = render({
      ok: false,
      failed_at: 'connect',
      error: { code: 'unreachable', message: '192.0.2.1: no route to host.' },
      elapsed_ms: 10_000,
      profile_detected: false,
      warnings: [],
    });
    expect(text).not.toContain('Device type');
    expect(text).not.toContain('Calls itself');
    expect(text).toContain('check the address and port');
  });
});

describe('what SNMP answers', () => {
  const ANSWERED: ConnectionTest = {
    ok: true,
    elapsed_ms: 14,
    profile_detected: false,
    warnings: [],
    snmp: {
      ok: true,
      sys_name: 'AS1',
      sys_descr: 'ONV-H3108PLS-I Managed Industrial PoE Switch',
      warnings: [],
      elapsed_ms: 14,
    },
  };
  const boxes = () => host?.querySelectorAll('[data-tone]').length;

  it('is the whole answer of a device that is only monitored: its name, and nothing about a login', () => {
    const text = render(ANSWERED, { login: false });
    expect(text).toContain('SNMP answers: it calls itself AS1');
    expect(text).toContain('14');
    expect(text).toContain('ONV-H3108PLS-I Managed Industrial PoE Switch');
    expect(text).not.toContain('Connected and logged in');
    expect(boxes()).toBe(1);
  });

  it('stands beside the login and is not hidden by one that failed', () => {
    const text = render({
      ...ANSWERED,
      ok: false,
      failed_at: 'login',
      error: { code: 'auth', message: 'core-sw1: authentication failed.' },
    });
    expect(text).toContain('Could not connect');
    expect(text).toContain('SNMP answers: it calls itself AS1');
    expect(boxes()).toBe(2);
    // One region to be read out, not one for each.
    expect(host?.querySelectorAll('[role="status"]')).toHaveLength(1);
  });

  it('calls silence silence, and says where to look', () => {
    const text = render(
      {
        ok: false,
        failed_at: 'snmp',
        elapsed_ms: 6000,
        profile_detected: false,
        warnings: [],
        snmp: {
          ok: false,
          warnings: [],
          elapsed_ms: 6000,
          error: { code: 'timeout', message: '`AS1` does not answer SNMP at 10.0.0.1:161' },
        },
      },
      { login: false },
    );
    expect(text).toContain('SNMP does not answer');
    expect(text).toContain('which community or user may read?');
    expect(text).not.toContain('Could not connect');
    // The name the engine quoted is drawn as one, without its punctuation.
    expect(host?.querySelector('code')?.textContent).toBe('AS1');
    expect(text).not.toContain('`');
  });

  it('blames the device for refusing a login only when the device did', () => {
    const failed = (error: { message: string; details?: unknown }): ConnectionTest => ({
      ok: false,
      failed_at: 'snmp',
      elapsed_ms: 0,
      profile_detected: false,
      warnings: [],
      snmp: {
        ok: false,
        warnings: [],
        elapsed_ms: 0,
        error: { code: 'unauthorized', ...error },
      },
    });
    const refused = render(
      failed({
        message: '`AS1` answers SNMP and refuses the login `v3`: unknown user',
        details: { field: 'monitor.snmp_credential_id' },
      }),
      { login: false },
    );
    expect(refused).toContain('SNMP refuses this login');
    act(() => root?.unmount());

    // The same code, and nothing was asked.
    const locked = render(
      failed({ message: 'the credential vault is locked; enter the master password to continue' }),
      { login: false },
    );
    expect(locked).toContain('SNMP cannot be asked');
    expect(locked).toContain('the credential vault is locked');
    expect(locked).not.toContain('refuses');
  });

  it('is given its time, and there is none where nothing was asked', () => {
    const after = (elapsed_ms: number) =>
      render({ ...ANSWERED, snmp: { ...ANSWERED.snmp!, elapsed_ms } }, { login: false });
    expect(after(14)).toContain('14\u00a0ms');
    act(() => root?.unmount());
    // A switch on the same table, not one that was never asked.
    expect(after(0)).toContain('under 1\u00a0ms');
    act(() => root?.unmount());

    const locked = { code: 'unauthorized' as const, message: 'the credential vault is locked' };
    expect(
      render(
        { ...ANSWERED, ok: false, snmp: { ok: false, warnings: [], elapsed_ms: 0, error: locked } },
        { login: false },
      ),
    ).not.toContain('\u00a0ms');
  });

  it('is not called fine when the login may read nothing but the name', () => {
    render(
      { ...ANSWERED, snmp: { ...ANSWERED.snmp!, warnings: ['shows this login none of its ports'] } },
      { login: false },
    );
    expect(host?.querySelector('[data-tone]')?.getAttribute('data-tone')).toBe('warn');
    expect(host?.textContent).toContain('none of its ports');
  });

  it('does not make up a name for a device that has none', () => {
    const text = render(
      { ...ANSWERED, snmp: { ok: true, warnings: [], elapsed_ms: 3 } },
      { login: false },
    );
    expect(text).toContain('The device has no name of its own');
  });

  it('offers the type it was recognised as only where that is news', () => {
    const recognised: ConnectionTest = {
      ...ANSWERED,
      snmp: {
        ...ANSWERED.snmp!,
        detection: { profile_id: 'cisco_ios', method: 'snmp', evidence: 'Cisco IOS' },
      },
    };
    const use = vi.fn();
    render(recognised, { login: false, profile: '', onUseProfile: use });
    act(() => host?.querySelector('button')?.click());
    expect(use).toHaveBeenCalledWith('cisco_ios');
    act(() => root?.unmount());

    // Chosen already: it says so and offers nothing.
    expect(render(recognised, { login: false, profile: 'cisco_ios', onUseProfile: use })).toContain(
      'the device type chosen for it',
    );
    expect(host?.querySelector('button')).toBeNull();
    act(() => root?.unmount());

    // Another one was chosen: both are named, or nobody sees why it is offered.
    expect(render(recognised, { login: false, profile: 'mikrotik_routeros', onUseProfile: use })).toContain(
      'it is that of Named cisco_ios, and not of Named mikrotik_routeros, which is chosen for it',
    );
    expect(host?.querySelector('button')?.textContent).toBe('Use this device type');
  });

  it('is put beside what the login found, and a contradiction between the two is said', () => {
    const snmp = (profile_id: string): ConnectionTest => ({
      ...OK,
      snmp: { ...ANSWERED.snmp!, detection: { profile_id, method: 'snmp', evidence: 'its description' } },
    });
    const use = vi.fn();
    expect(render(snmp('cisco_ios'), { onUseProfile: use })).not.toContain('description of');
    act(() => root?.unmount());
    const text = render(snmp('mikrotik_routeros'), { onUseProfile: use });
    expect(text).toContain('the description of Named mikrotik_routeros, and the login was to Named cisco_ios');
    expect(host?.querySelector('button'), 'which of the two is right is not known here').toBeNull();
  });

  it('offers the name it gives itself', () => {
    const use = vi.fn();
    const text = render(ANSWERED, { login: false, onUseName: use });
    expect(text).toContain('It is listed under its address here.');
    act(() => host?.querySelector('button')?.click());
    expect(use).toHaveBeenCalledWith('AS1');
  });

  it('says that there is nothing to test when nothing was asked', () => {
    const text = render(
      {
        ok: false,
        elapsed_ms: 0,
        profile_detected: false,
        warnings: [],
        error: { code: 'invalid', message: '`sw1` is monitor-only and SNMP is not switched on for it' },
      },
      { login: false },
    );
    expect(text).toContain('There is nothing to test');
    expect(text).not.toContain('Could not connect');
  });
});

describe('a failure that is put right from here', () => {
  const failed = (error: ConnectionTest['error']): ConnectionTest => ({
    ok: false,
    failed_at: 'connect',
    error,
    elapsed_ms: 40,
    profile_detected: false,
    warnings: [],
  });
  const press = (label: string) => {
    const button = [...(host?.querySelectorAll('button') ?? [])].find((each) => each.textContent === label);
    expect(button, label).toBeDefined();
    act(() => button?.click());
  };

  it('leads to the question about a host key that was refused, at the address that showed it', () => {
    // Not the device's own address: its jump host's key was refused.
    const jump = { host: 'jump.example', port: 2222 };
    const text = render(failed({ code: 'host_key', message: 'the key has changed', details: jump }));
    expect(text).toContain('The device answered');
    expect(text).not.toContain('check the address and port');
    expect(host?.querySelector('[data-state="done"]')?.textContent).toContain('Reach the device');
    press('Look at the key…');
    expect(useHostKeyQuestions.getState().asked).toEqual([hostKeyId(jump)]);
  });

  it('says that nothing was tried behind a locked vault, and asks for the password', () => {
    useVaultGate.setState({ carriedOn: 1 });
    const text = render(
      failed({ code: 'unauthorized', message: 'the credential vault is locked', details: { reason: 'vault_locked' } }),
    );
    expect(text).toContain('The device was not tried');
    expect(host?.querySelector('[data-state="failed"]'), 'no stage of it failed').toBeNull();
    press('Unlock the vault…');
    expect(useVaultGate.getState().carriedOn, 'the question is open again').toBeNull();
  });

  it('leads to the password for SNMP as well, and once when both wait for it', () => {
    const locked = {
      code: 'unauthorized' as const,
      message: 'the credential vault is locked',
      details: { reason: 'vault_locked' },
    };
    const snmp = { ok: false, warnings: [], elapsed_ms: 0, error: locked };
    const ways = () =>
      [...(host?.querySelectorAll('button') ?? [])].filter((each) => each.textContent === 'Unlock the vault…');

    render({ ...failed(locked), snmp });
    expect(ways()).toHaveLength(1);
    expect(host?.textContent, 'nothing was tried, so nothing took a time').not.toMatch(/\d\s?ms/);
    act(() => root?.unmount());

    useVaultGate.setState({ carriedOn: 1 });
    const text = render({ ...failed(locked), failed_at: 'snmp', snmp }, { login: false });
    expect(text).toContain('SNMP cannot be asked');
    expect(ways()).toHaveLength(1);
    press('Unlock the vault…');
    expect(useVaultGate.getState().carriedOn, 'the question is open again').toBeNull();
  });

  it('does not send somebody to the address when nothing was sent to it', () => {
    const text = render(
      failed({
        code: 'unauthorized',
        message: '`SW-7` has no credential with a user name',
        details: { field: 'credential_id' },
      }),
    );
    expect(text).toContain('The device was not tried. If it only has a web page');
    expect(text).toContain('“Monitor only”');
    expect(text).not.toContain('check the address and port');
    expect(text, 'and nothing took a time').not.toMatch(/\d\s?ms/);
    act(() => root?.unmount());

    const camera = render(failed({ code: 'invalid', message: '`CAM-1` is a camera, which has no command line' }));
    expect(camera).toContain('The device was not tried.');
    expect(camera).not.toContain('check the address and port');
  });

  it.each([
    ['the jump host without a login', 'unauthorized', { field: 'jump_device_id' }],
    ['a simulated device whose lab is gone', 'not_found', undefined],
    ['a device that is busy with something else', 'unavailable', undefined],
  ])('says of %s that the device was not tried, and nothing else', (_, code, details) => {
    const text = render(failed({ code, message: 'nothing was sent', details }));
    expect(text).toContain('The device was not tried.');
    expect(text).not.toContain('check the address and port');
    expect(text, 'the device is not what lacks a login').not.toContain('Monitor only');
  });

  it('still sends somebody to the address when it was the network that said no', () => {
    for (const code of ['refused', 'connect_timeout', 'unreachable', 'resolve']) {
      expect(render(failed({ code, message: 'no' })), code).toContain('check the address and port');
      act(() => root?.unmount());
    }
  });

  it('does not send somebody to the address when the device refused the login', () => {
    const text = render(failed({ code: 'auth', message: '10.0.0.1 refused the login for admin' }));
    expect(text).toContain('check the credential');
    expect(text).not.toContain('check the address and port');
    expect(host?.querySelector('[data-state="failed"]')?.textContent).toContain('Log in');
  });
});
