/** Rows for the tests of this folder, as the engine answers them. */

import type { Credential, DeviceRow, SnmpAccess } from '@/api/types/core';

export function deviceRow(over: Partial<DeviceRow> = {}): DeviceRow {
  return {
    id: over.name ?? 'sw1',
    name: 'sw1',
    address: '10.0.0.1',
    profile: '',
    transport: 'ssh',
    site: '',
    role: '',
    tags: [],
    notes: '',
    monitor: { enabled: true, icmp: true, snmp: false, interval_s: 60 },
    protected: false,
    created_at: 0,
    updated_at: 1,
    state: { device_id: over.name ?? 'sw1' },
    ...over,
  };
}

const NO_SNMP: SnmpAccess = {
  version: '',
  has_community: false,
  user: '',
  auth_protocol: '',
  has_auth_password: false,
  priv_protocol: '',
  has_priv_password: false,
};

/** A login called `name`, whose id is its name in small letters. */
export function login(name: string, snmp: Partial<SnmpAccess> = {}): Credential {
  return {
    id: name.toLowerCase(),
    name,
    username: 'admin',
    has_password: true,
    has_enable_secret: false,
    has_private_key: false,
    has_passphrase: false,
    snmp: { ...NO_SNMP, ...snmp },
    notes: '',
    created_at: 0,
    updated_at: 0,
  };
}

export const COMMUNITY: Partial<SnmpAccess> = { version: 'v2c', has_community: true };
export const USER: Partial<SnmpAccess> = {
  version: 'v3',
  user: 'nocturne',
  auth_protocol: 'sha256',
  has_auth_password: true,
  priv_protocol: 'aes128',
  has_priv_password: true,
};
