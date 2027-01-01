/**
 * What a bulk edit will do, worked out before it does it: the phrases the
 * dialog says, the parameters it sends, and which of the devices would end up
 * switched on for SNMP with nothing to ask them with.
 */

import type { Credential, DeviceBulkUpdateParams, DeviceRow } from '@/api/types/core';
import { formatDuration } from '@/lib/format';
import {
  hasNobody,
  intervalProblem,
  isWatched,
  loginProblem,
  monitoredOf,
  portProblem,
  SNMP_PORT,
  type Monitored,
} from './monitoring';

/** `null` means "leave this field as it is on every device". */
export interface Edits {
  site: string | null;
  role: string | null;
  profile: string | null;
  credential_id: string | null;
  monitor_enabled: boolean | null;
  monitor_snmp: boolean | null;
  /** `''` for the login of each device's own connection. */
  snmp_credential_id: string | null;
  snmp_port: string | null;
  interval_s: string | null;
  protected: boolean | null;
  add_tags: string[];
  remove_tags: string[];
}

export const NOTHING: Edits = {
  site: null,
  role: null,
  profile: null,
  credential_id: null,
  monitor_enabled: null,
  monitor_snmp: null,
  snmp_credential_id: null,
  snmp_port: null,
  interval_s: null,
  protected: null,
  add_tags: [],
  remove_tags: [],
};

/** One phrase per change, so the user reads what they are about to do. */
export function describe(
  edits: Edits,
  profileName: (id: string) => string,
  credentialName: (id: string) => string,
): string[] {
  const lines: string[] = [];
  if (edits.site !== null) lines.push(edits.site === '' ? 'clear the site' : `set the site to “${edits.site}”`);
  if (edits.role !== null) lines.push(edits.role === '' ? 'clear the role' : `set the role to “${edits.role}”`);
  if (edits.profile !== null) {
    lines.push(
      edits.profile === ''
        ? 'detect the device type again on the next connection'
        : `set the device type to ${profileName(edits.profile)}`,
    );
  }
  if (edits.credential_id !== null) {
    lines.push(
      edits.credential_id === ''
        ? 'remove the credential'
        : `use the credential “${credentialName(edits.credential_id)}”`,
    );
  }
  if (edits.monitor_enabled !== null) {
    lines.push(edits.monitor_enabled ? 'turn on monitoring' : 'turn off monitoring');
  }
  if (edits.monitor_snmp !== null) {
    lines.push(edits.monitor_snmp ? 'switch on SNMP' : 'switch off SNMP');
  }
  if (edits.snmp_credential_id !== null) {
    lines.push(
      edits.snmp_credential_id === ''
        ? 'ask over SNMP with the credential each device logs in with'
        : `ask over SNMP with “${credentialName(edits.snmp_credential_id)}”`,
    );
  }
  if (edits.snmp_port !== null) {
    lines.push(
      edits.snmp_port.trim() === ''
        ? `ask on the usual SNMP port, ${SNMP_PORT}`
        : `ask on SNMP port ${edits.snmp_port.trim()}`,
    );
  }
  if (edits.interval_s !== null && edits.interval_s.trim() !== '' && !intervalProblem(edits.interval_s)) {
    lines.push(`ask every ${formatDuration(Number(edits.interval_s) * 1000)}`);
  }
  if (edits.protected !== null) {
    lines.push(edits.protected ? 'mark them protected' : 'remove their protection');
  }
  if (edits.add_tags.length > 0) lines.push(`add the tags ${edits.add_tags.join(', ')}`);
  if (edits.remove_tags.length > 0) lines.push(`remove the tags ${edits.remove_tags.join(', ')}`);
  return lines;
}

/** What keeps the edit from being applied, by the field it is said at. */
export function editProblems(edits: Edits): { snmp_port?: string; interval_s?: string } {
  const port = edits.snmp_port === null ? null : portProblem(edits.snmp_port);
  const interval =
    edits.interval_s === null
      ? null
      : edits.interval_s.trim() === ''
        ? 'Type how many seconds, from 5 to a day.'
        : intervalProblem(edits.interval_s);
  return { ...(port ? { snmp_port: port } : {}), ...(interval ? { interval_s: interval } : {}) };
}

/** Only what was ticked: a field that is not there is left alone on every device. */
export function paramsOf(ids: readonly string[], edits: Edits): DeviceBulkUpdateParams {
  const params: DeviceBulkUpdateParams = { ids: [...ids] };
  if (edits.site !== null) params.site = edits.site;
  if (edits.role !== null) params.role = edits.role;
  if (edits.profile !== null) params.profile = edits.profile;
  if (edits.credential_id !== null) params.credential_id = edits.credential_id;
  if (edits.monitor_enabled !== null) params.monitor_enabled = edits.monitor_enabled;
  if (edits.monitor_snmp !== null) params.monitor_snmp = edits.monitor_snmp;
  if (edits.snmp_credential_id !== null) params.snmp_credential_id = edits.snmp_credential_id;
  if (edits.snmp_port !== null) params.snmp_port = Number(edits.snmp_port.trim() || 0);
  if (edits.interval_s !== null) params.interval_s = Number(edits.interval_s);
  if (edits.protected !== null) params.protected = edits.protected;
  if (edits.add_tags.length > 0) params.add_tags = edits.add_tags;
  if (edits.remove_tags.length > 0) params.remove_tags = edits.remove_tags;
  return params;
}

function isAboutSnmp(edits: Edits): boolean {
  return edits.monitor_snmp !== null || edits.snmp_credential_id !== null || edits.snmp_port !== null;
}

/** The devices as they would be after the edit, as far as SNMP is concerned. */
function after(device: DeviceRow, edits: Edits): Monitored {
  const now = monitoredOf(device);
  return {
    ...now,
    credential_id: edits.credential_id ?? now.credential_id,
    monitor_enabled: edits.monitor_enabled ?? now.monitor_enabled,
    monitor_snmp: edits.monitor_snmp ?? now.monitor_snmp,
    snmp_credential_id: edits.snmp_credential_id ?? now.snmp_credential_id,
  };
}

function lacksLogin(monitored: Monitored, logins: readonly Credential[]): boolean {
  return isWatched(monitored) && loginProblem(monitored, logins) !== null;
}

export interface Consequences {
  /** Simulated devices, which have no SNMP and keep the settings they have. */
  simulated: DeviceRow[];
  /** Devices the edit would leave switched on for SNMP with nothing to ask with. */
  unreadable: DeviceRow[];
  /** Devices without an address, which stay unwatched whatever is switched on. */
  nobody: DeviceRow[];
}

export function consequences(
  devices: readonly DeviceRow[],
  edits: Edits,
  logins: readonly Credential[],
): Consequences {
  const real = devices.filter((device) => device.lab == null);
  return {
    simulated: isAboutSnmp(edits) ? devices.filter((device) => device.lab != null) : [],
    nobody: edits.monitor_enabled ? real.filter(hasNobody) : [],
    unreadable: real.filter(
      (device) =>
        lacksLogin(after(device, edits), logins) && !lacksLogin(monitoredOf(device), logins),
    ),
  };
}

/** `A, B and 3 more`: enough to go and look, short enough to read. */
export function namesOf(devices: readonly DeviceRow[], most = 3): string {
  const names = devices.slice(0, most).map((device) => device.name);
  const rest = devices.length - names.length;
  if (rest > 0) return `${names.join(', ')} and ${rest} more`;
  const last = names.pop();
  return names.length > 0 ? `${names.join(', ')} and ${last}` : (last ?? '');
}
