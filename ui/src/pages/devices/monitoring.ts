/**
 * What a device is monitored with, worked out with no React in it: which
 * login SNMP really asks with, what is still missing, and what "Check it
 * works" has to try.
 *
 * The rules are the engine's, so that the form never shows something else than
 * what will happen: a login chosen for SNMP goes before the one of the command
 * line, the port is 161 unless said otherwise, and SNMP is sent straight to an
 * address, never to a name.
 */

import type { Credential, CredentialInput, DeviceRow, Transport } from '@/api/types/core';
import { parseIp } from '@/lib/net';

/** Where an agent listens unless somebody moved it. */
export const SNMP_PORT = 161;
/** Seconds between two polls, unless said otherwise and at the ends. */
export const INTERVAL_S = 60;
export const MIN_INTERVAL_S = 5;
export const MAX_INTERVAL_S = 86_400;

/** The part of the device form this is about: strings, as the controls hold them. */
export interface Monitored {
  transport: Transport;
  address: string;
  /** The login of the command line. */
  credential_id: string;
  jump_device_id: string;
  monitor_enabled: boolean;
  monitor_icmp: boolean;
  monitor_snmp: boolean;
  /** A login of its own for SNMP; `''` for none. */
  snmp_credential_id: string;
  snmp_port: string;
  interval_s: string;
}

/**
 * Whether there is nobody to ask: a device that is only monitored may have no
 * address, as a switch without management has none. The engine keeps one on
 * the list and watches it in no way, whatever is switched on for it.
 */
export function hasNobody({ transport, address }: Pick<Monitored, 'transport' | 'address'>): boolean {
  return transport === 'none' && address.trim() === '';
}

/** Whether it will be asked anything by itself. */
export function isWatched(form: Monitored): boolean {
  return form.monitor_enabled && !hasNobody(form);
}

// ------------------------------------------------------------- the login

/** Whether a login holds something to ask a device with over SNMP. */
export function holdsSnmp(login: Credential): boolean {
  return login.snmp.version === 'v3' ? login.snmp.user !== '' : login.snmp.has_community;
}

/** How a login speaks SNMP, for the right-hand side of a list. */
export function snmpWords(login: Credential): string {
  if (login.snmp.version === 'v3') return `version 3, user ${login.snmp.user}`;
  return login.snmp.version === 'v1' ? 'version 1' : 'version 2c';
}

/**
 * The login SNMP asks with: an id, `''` for "the same as above", or null when
 * there is none.
 *
 * A device that is only monitored has nothing above it. One that had a command
 * line once may still carry the login of it, and the engine falls back to
 * that, so it is what the form has to show.
 */
export function snmpChoice(form: Monitored, logins: readonly Credential[]): string | null {
  if (form.snmp_credential_id !== '') return form.snmp_credential_id;
  if (form.transport !== 'none') return '';
  const left = logins.find((login) => login.id === form.credential_id);
  return left && holdsSnmp(left) ? left.id : null;
}

/** The login behind {@link snmpChoice}, when it is one SNMP can be asked with. */
export function snmpLogin(form: Monitored, logins: readonly Credential[]): Credential | null {
  const choice = snmpChoice(form, logins);
  const id = choice === '' ? form.credential_id : choice;
  const login = logins.find((candidate) => candidate.id === id);
  return login && holdsSnmp(login) ? login : null;
}

/** What keeps SNMP from being asked, said where the login is chosen. */
export function loginProblem(form: Monitored, logins: readonly Credential[]): string | null {
  if (!form.monitor_snmp || snmpLogin(form, logins)) return null;
  const choice = snmpChoice(form, logins);
  if (choice === null) {
    return 'There is no login to ask it with. Choose one or make a new one, or switch SNMP off.';
  }
  const id = choice === '' ? form.credential_id : choice;
  if (id === '') {
    return 'No login is chosen above either. Choose one for SNMP, or make a new one.';
  }
  const login = logins.find((candidate) => candidate.id === id);
  return login
    ? `“${login.name}” holds no SNMP community. Choose another login for SNMP, or make a new one.`
    : 'That login no longer exists. Choose another, or make a new one.';
}

export interface LoginOption {
  value: string;
  label: string;
  description?: string;
  disabled?: boolean;
}

/**
 * The logins offered for SNMP: the one of the command line first when it can
 * be used, then every other one that holds a community or a version 3 user.
 */
export function snmpLoginOptions(form: Monitored, logins: readonly Credential[]): LoginOption[] {
  const named = logins
    .filter(holdsSnmp)
    .map((login) => ({ value: login.id, label: login.name, description: snmpWords(login) }));
  if (form.transport === 'none') return named;

  const above = logins.find((login) => login.id === form.credential_id);
  // Once, not twice: under its own name only when it was chosen by that name.
  const others = named.filter(
    (option) => option.value !== above?.id || option.value === form.snmp_credential_id,
  );
  const same = { value: '', label: 'The same as above' };
  if (above && holdsSnmp(above)) {
    return [{ ...same, description: `${above.name}, ${snmpWords(above)}` }, ...others];
  }
  return [
    ...others,
    {
      ...same,
      description: above ? `${above.name} holds no SNMP community` : 'no login is chosen above',
      disabled: true,
    },
  ];
}

// ----------------------------------------------------------- the numbers

/** The whole number a field holds, or null when it holds none within the limits. */
export function wholeNumber(text: string, min: number, max: number): number | null {
  const trimmed = text.trim();
  if (!/^\d+$/.test(trimmed)) return null;
  const number = Number(trimmed);
  return number >= min && number <= max ? number : null;
}

export function portProblem(text: string): string | null {
  if (text.trim() === '' || wholeNumber(text, 1, 65_535) !== null) return null;
  return 'A port is a number from 1 to 65535.';
}

/** Whether "Ask every" is about anything: the ping and SNMP share it. */
export function hasInterval(form: Monitored): boolean {
  return form.monitor_icmp || form.monitor_snmp;
}

export function intervalProblem(text: string): string | null {
  if (text.trim() === '' || wholeNumber(text, MIN_INTERVAL_S, MAX_INTERVAL_S) !== null) return null;
  return `From ${MIN_INTERVAL_S} seconds to ${MAX_INTERVAL_S}, which is a day.`;
}

// ----------------------------------------------------------- the address

/** The host of an address that may carry a port: `10.0.0.1:2222`, `[2001:db8::1]:161`. */
export function hostOf(text: string): string {
  const trimmed = text.trim();
  const withPort = /^(?:\[([^\]]+)\]|([^:[\]]+)):\d{1,5}$/.exec(trimmed);
  return withPort?.[1] ?? withPort?.[2] ?? trimmed;
}

/** Whether the engine can send SNMP to this: an address, perhaps with a port. */
export function isAddress(text: string): boolean {
  return parseIp(hostOf(text)) !== null;
}

/**
 * Said of a device SNMP does not get to the way the login does: it is sent to
 * an address and never to a name, and through no jump host.
 */
export function wayProblem(form: Monitored): string | null {
  const address = form.address.trim();
  if (!form.monitor_snmp || address === '') return null;
  if (!isAddress(address)) {
    return form.transport === 'serial'
      ? 'SNMP is sent to an IP address, and this device is known by its serial port, so nothing can be read over it.'
      : `SNMP is sent to an IP address, and “${address}” is not one, so nothing can be read over it. Write the IP address of the device instead.`;
  }
  if (form.transport !== 'none' && form.jump_device_id !== '') {
    return `SNMP does not go through the jump host. It is sent straight to ${hostOf(address)}, so Nocturne has to be able to reach that address itself.`;
  }
  return null;
}

/**
 * What a device calls itself, when that is worth offering as its name: nobody
 * has given it one yet, and it is listed under its address.
 */
export function ownName(
  device: { name: string; address: string },
  sysName: string | null | undefined,
): string | null {
  const own = sysName?.trim() ?? '';
  const name = device.name.trim();
  const unnamed = ['', device.address.trim(), hostOf(device.address)].includes(name);
  return own !== '' && own !== name && unnamed ? own : null;
}

// ------------------------------------------------------ what can be tried

/** What "Check it works" does for a device as the form has it. */
export type Check =
  /** Log in to it, ask it over SNMP, or both. */
  | { by: 'test'; login: boolean; snmp: boolean }
  | { by: 'ping' }
  /** Nothing is switched on, so there is nothing to try. */
  | { by: 'nothing' };

export function checkOf(form: Monitored, simulated: boolean): Check {
  if (hasNobody(form)) return { by: 'nothing' };
  const login = simulated || form.transport !== 'none';
  // A simulated device has no agent, and the engine does not ask for one.
  const snmp = form.monitor_snmp && !simulated;
  if (login || snmp) return { by: 'test', login, snmp };
  return form.monitor_enabled && form.monitor_icmp ? { by: 'ping' } : { by: 'nothing' };
}

/** The same for a device as it is stored. */
export function checkOfDevice(device: DeviceRow): Check {
  return checkOf(monitoredOf(device), device.lab != null);
}

export function monitoredOf(device: DeviceRow): Monitored {
  return {
    transport: device.transport,
    address: device.address,
    credential_id: device.credential_id ?? '',
    jump_device_id: device.jump_device_id ?? '',
    monitor_enabled: device.monitor.enabled,
    monitor_icmp: device.monitor.icmp,
    monitor_snmp: device.monitor.snmp,
    snmp_credential_id: device.monitor.snmp_credential_id ?? '',
    snmp_port: device.monitor.snmp_port == null ? '' : String(device.monitor.snmp_port),
    interval_s: String(device.monitor.interval_s),
  };
}

// ------------------------------------------------- a login typed in place

export type SnmpVersion = 'v1' | 'v2c' | 'v3';

/** The SNMP side of a login while it is being typed, new or changed. */
export interface SnmpDraft {
  /** The login being changed, or null for a new one. */
  of: Credential | null;
  name: string;
  version: SnmpVersion;
  community: string;
  user: string;
  auth_protocol: string;
  auth_password: string;
  priv_protocol: string;
  priv_password: string;
}

/** `base`, or `base 2`, `base 3`… when a login is called that already. */
export function freeName(base: string, logins: readonly Credential[]): string {
  const taken = new Set(logins.map((login) => login.name.toLowerCase()));
  if (!taken.has(base.toLowerCase())) return base;
  let number = 2;
  while (taken.has(`${base} ${number}`.toLowerCase())) number += 1;
  return `${base} ${number}`;
}

/**
 * A new login, named after what it is for and not after the device: one
 * community usually opens every switch of a building.
 */
export function newDraft(logins: readonly Credential[]): SnmpDraft {
  return {
    of: null,
    name: freeName('SNMP', logins),
    version: 'v2c',
    community: '',
    user: '',
    auth_protocol: 'sha1',
    auth_password: '',
    priv_protocol: 'aes128',
    priv_password: '',
  };
}

/** The same fields over a login that exists. Its secrets are not shown and stay unless typed. */
export function draftOf(login: Credential): SnmpDraft {
  const { snmp } = login;
  return {
    of: login,
    name: login.name,
    version: snmp.version === 'v1' || snmp.version === 'v3' ? snmp.version : 'v2c',
    community: '',
    user: snmp.user,
    auth_protocol: snmp.auth_protocol,
    auth_password: '',
    priv_protocol: snmp.priv_protocol,
    priv_password: '',
  };
}

/** Whether anything was typed that would be lost if the box were closed. */
export function draftTouched(draft: SnmpDraft): boolean {
  if (draft.community !== '' || draft.auth_password !== '' || draft.priv_password !== '') return true;
  const before = draft.of ? draftOf(draft.of) : null;
  if (!before) return draft.user !== '';
  return (
    draft.version !== before.version ||
    draft.user !== before.user ||
    draft.auth_protocol !== before.auth_protocol ||
    draft.priv_protocol !== before.priv_protocol
  );
}

export interface DraftProblem {
  field: 'name' | 'community' | 'user' | 'auth_password' | 'priv_password';
  message: string;
}

/** The first thing missing from a login being typed. */
export function draftProblem(draft: SnmpDraft): DraftProblem | null {
  const has = draft.of?.snmp;
  if (draft.name.trim() === '') return { field: 'name', message: 'Give the login a name.' };
  if (draft.version !== 'v3') {
    return draft.community !== '' || has?.has_community
      ? null
      : { field: 'community', message: 'Type the community the device answers to.' };
  }
  if (draft.user.trim() === '') {
    return { field: 'user', message: 'Type the name of the user on the device.' };
  }
  if (draft.auth_protocol === '') return null;
  if (draft.auth_password === '' && !has?.has_auth_password) {
    return {
      field: 'auth_password',
      message: 'Type the passphrase, or choose “None” for the method.',
    };
  }
  if (draft.priv_protocol !== '' && draft.priv_password === '' && !has?.has_priv_password) {
    return {
      field: 'priv_password',
      message: 'Type the passphrase, or choose “None” for the method.',
    };
  }
  return null;
}

/** What is sent to keep it. A secret that was not typed is left out: absent means unchanged. */
export function draftInput(draft: SnmpDraft): CredentialInput {
  const name = draft.of ? {} : { name: draft.name.trim() };
  if (draft.version !== 'v3') {
    return {
      ...name,
      snmp_version: draft.version,
      ...(draft.community === '' ? {} : { snmp_community: draft.community }),
    };
  }
  const authenticated = draft.auth_protocol !== '';
  return {
    ...name,
    snmp_version: 'v3',
    snmp_user: draft.user.trim(),
    snmp_auth_protocol: draft.auth_protocol,
    // Privacy without authentication does not exist in SNMP.
    snmp_priv_protocol: authenticated ? draft.priv_protocol : '',
    ...(authenticated && draft.auth_password !== ''
      ? { snmp_auth_password: draft.auth_password }
      : {}),
    ...(authenticated && draft.priv_protocol !== '' && draft.priv_password !== ''
      ? { snmp_priv_password: draft.priv_password }
      : {}),
  };
}
