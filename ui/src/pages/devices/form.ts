/**
 * What the device form holds and what it sends, with no React in it.
 *
 * Everything is a string or a switch, because that is what the controls hold;
 * {@link toInput} turns it into what `devices.create` and `devices.update`
 * take. {@link merge} is why a form can stay open for an hour: devices are
 * read again every few seconds, and what a person has typed must not be put
 * back by it.
 */

import type { Credential, DeviceInput, DeviceRow } from '@/api/types/core';
import {
  hasInterval,
  hasNobody,
  INTERVAL_S,
  intervalProblem,
  isWatched,
  loginProblem,
  MAX_INTERVAL_S,
  MIN_INTERVAL_S,
  monitoredOf,
  portProblem,
  snmpChoice,
  wholeNumber,
  type Monitored,
} from './monitoring';

export interface DeviceForm extends Monitored {
  name: string;
  port: string;
  profile: string;
  site: string;
  role: string;
  tags: string[];
  notes: string;
  protected: boolean;
}

export const BLANK: DeviceForm = {
  name: '',
  address: '',
  transport: 'ssh',
  port: '',
  profile: '',
  credential_id: '',
  jump_device_id: '',
  site: '',
  role: '',
  tags: [],
  notes: '',
  monitor_enabled: true,
  monitor_icmp: true,
  monitor_snmp: false,
  snmp_credential_id: '',
  snmp_port: '',
  interval_s: String(INTERVAL_S),
  protected: false,
};

export function fromDevice(device: DeviceRow): DeviceForm {
  return {
    ...monitoredOf(device),
    name: device.name,
    port: device.port == null ? '' : String(device.port),
    profile: device.profile,
    site: device.site,
    role: device.role,
    tags: device.tags,
    notes: device.notes,
    protected: device.protected,
  };
}

/** `0` is how a port is cleared, and what an empty field means. */
function port(text: string): number {
  return text.trim() === '' ? 0 : Number(text);
}

/**
 * The number in a field, or null when it is empty. Only a field that is
 * switched off can hold something else by now; then what was stored stays.
 */
function setting(text: string, min: number, max: number, stored?: number | null): number | null {
  return text.trim() === '' ? null : (wholeNumber(text, min, max) ?? stored ?? null);
}

/**
 * What is sent to the engine.
 *
 * `logins` is null while they are not known; then the login a device is
 * monitored with goes back as it came. Otherwise a device that is only
 * monitored gets the login the form shows for it by its own name.
 *
 * What belonged to a command line is taken off a device that loses it here. A
 * device that was only monitored before keeps what it has of it: somebody else
 * gave it to a device they knew has no command line, a camera's login for
 * example, and giving it another site must not cost it that.
 */
export function toInput(
  form: DeviceForm,
  stored: DeviceRow | null,
  logins: readonly Credential[] | null,
): DeviceInput {
  const monitorOnly = form.transport === 'none';
  const before = stored?.monitor;
  const settled = monitorOnly && logins !== null;
  const already = stored?.transport === 'none' ? stored : null;
  const snmpLogin =
    settled && form.monitor_snmp
      ? (snmpChoice(form, logins) ?? form.snmp_credential_id)
      : form.snmp_credential_id;
  return {
    name: form.name.trim(),
    address: form.address.trim(),
    transport: form.transport,
    port: monitorOnly ? (already?.port ?? 0) : port(form.port),
    profile: form.profile,
    credential_id: settled ? (keptLogin(form, stored, logins)?.id ?? '') : form.credential_id,
    jump_device_id: settled ? (already?.jump_device_id ?? '') : form.jump_device_id,
    site: form.site.trim(),
    role: form.role.trim(),
    tags: form.tags,
    notes: form.notes,
    protected: form.protected,
    monitor: {
      // Whatever else is kept about how it is monitored stays as it is.
      ...before,
      enabled: form.monitor_enabled,
      icmp: form.monitor_icmp,
      snmp: form.monitor_snmp,
      snmp_credential_id: snmpLogin === '' ? null : snmpLogin,
      snmp_port: setting(form.snmp_port, 1, 65_535, before?.snmp_port),
      interval_s:
        setting(form.interval_s, MIN_INTERVAL_S, MAX_INTERVAL_S, before?.interval_s) ?? INTERVAL_S,
    },
  };
}

/**
 * The login that stays with a device that is only monitored and has no field
 * for one. The form says it, because it keeps the login from being deleted.
 */
export function keptLogin(
  form: DeviceForm,
  stored: DeviceRow | null,
  logins: readonly Credential[],
): Credential | null {
  if (form.transport !== 'none' || stored?.transport !== 'none') return null;
  return logins.find(({ id }) => id === form.credential_id) ?? null;
}

function same(a: DeviceForm[keyof DeviceForm], b: DeviceForm[keyof DeviceForm]): boolean {
  if (Array.isArray(a) && Array.isArray(b)) {
    return a.length === b.length && a.every((value, index) => value === b[index]);
  }
  return a === b;
}

const KEYS = Object.keys(BLANK) as (keyof DeviceForm)[];

/** Whether the form still says what it was filled with. */
export function sameForm(a: DeviceForm, b: DeviceForm): boolean {
  return KEYS.every((key) => same(a[key], b[key]));
}

/**
 * The form after the device was changed somewhere else — another window, a
 * bulk edit, the assistant. What was typed here stays; everything that was not
 * touched takes the new value, so that saving does not put the old one back.
 */
export function merge(form: DeviceForm, before: DeviceForm, now: DeviceForm): DeviceForm {
  const next: Record<string, unknown> = {};
  for (const key of KEYS) next[key] = same(form[key], before[key]) ? now[key] : form[key];
  return next as unknown as DeviceForm;
}

// ------------------------------------------------------ what keeps it back

/** The control a problem is said at, by the engine's name for the parameter. */
export type FormField =
  | 'name'
  | 'address'
  | 'port'
  | 'credential_id'
  | 'jump_device_id'
  | 'monitor.snmp_credential_id'
  | 'monitor.snmp_port'
  | 'monitor.interval_s';

export type Problems = Partial<Record<FormField, string>>;

/**
 * Whether the control a problem is said at can be used: it is there, and it is
 * not switched off. What is wrong in any other keeps nobody from saving, who
 * could neither see it nor put it right.
 */
export function usable(field: FormField, form: DeviceForm, simulated: boolean): boolean {
  switch (field) {
    case 'name':
    case 'address':
      return true;
    case 'port':
    case 'credential_id':
    case 'jump_device_id':
      return form.transport !== 'none';
    case 'monitor.snmp_credential_id':
    case 'monitor.snmp_port':
      return isWatched(form) && form.monitor_snmp && !simulated;
    case 'monitor.interval_s':
      return isWatched(form) && hasInterval(form);
  }
}

/**
 * What has to be put right before the form can be saved.
 *
 * `stored` is the device as it is, because one that already could not be read
 * over SNMP must not keep anybody from changing its site: only saving that
 * would *make* it so is stopped.
 */
export function problemsOf(
  form: DeviceForm,
  stored: DeviceRow | null,
  logins: readonly Credential[] | null,
): Problems {
  const problems: Problems = {};
  const simulated = stored?.lab != null;
  if (hasNobody(form)) {
    // Every other device without a name is listed under its address.
    if (form.name.trim() === '') problems.name = 'Give it a name: it has no address to be listed under.';
  } else if (form.address.trim() === '' && !simulated) {
    problems.address =
      form.transport === 'serial'
        ? 'Type the name of the serial port, such as COM3.'
        : 'Type the address of the device.';
  }
  if (form.transport === 'serial') {
    if (form.port.trim() !== '' && wholeNumber(form.port, 50, 4_000_000) === null) {
      problems.port = 'A speed is a number, such as 9600 or 115200.';
    }
  } else {
    problems.port = portProblem(form.port) ?? undefined;
  }
  problems['monitor.snmp_port'] = portProblem(form.snmp_port) ?? undefined;
  if (logins && !unreadable(stored, logins)) {
    problems['monitor.snmp_credential_id'] = loginProblem(form, logins) ?? undefined;
  }
  problems['monitor.interval_s'] = intervalProblem(form.interval_s) ?? undefined;

  for (const field of Object.keys(problems) as FormField[]) {
    if (!problems[field] || !usable(field, form, simulated)) delete problems[field];
  }
  return problems;
}

/** Whether a stored device is to be read over SNMP and has nothing to be asked with. */
export function unreadable(stored: DeviceRow | null, logins: readonly Credential[]): boolean {
  if (!stored || stored.lab) return false;
  const monitored = monitoredOf(stored);
  return isWatched(monitored) && loginProblem(monitored, logins) !== null;
}
