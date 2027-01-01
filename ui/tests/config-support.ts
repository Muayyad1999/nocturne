/**
 * What the browser tests of the Configuration screen share: a server of their
 * own, labs with simulated switches in it, and the three ways a configuration
 * gets its next version — somebody types at the console, a change of ours is
 * applied, a backup is taken.
 *
 * Nothing is stubbed. A lab node is an inventory device with `transport: sim`,
 * so a backup opens a real session and stores what the device printed.
 */

import { execFile } from 'node:child_process';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { expect } from '@playwright/test';
import { startBackend, type Backend } from './support/backend';
import type { Rpc } from './support/seed';

const run = promisify(execFile);
const UI_DIR = resolve(fileURLToPath(new URL('..', import.meta.url)));

export interface Stage {
  backend: Backend;
  stop: () => Promise<void>;
}

/** The running lab, so each test can stop the one before it (only eight may run). */
let running: string | null = null;

/** The interface as it is now, served by an engine on an empty data directory. */
export async function startStage(): Promise<Stage> {
  // Built outside `ui/dist`: the server crate embeds that directory, so
  // writing to it would make cargo rebuild the whole binary first.
  const uiDir = await mkdtemp(join(tmpdir(), 'nocturne-ui-'));
  await run('pnpm', ['exec', 'vite', 'build', '--outDir', uiDir, '--emptyOutDir'], {
    cwd: UI_DIR,
    timeout: 240_000,
  });
  const backend = await startBackend({ uiDir });
  // One process runs several files of tests, each with an engine of its own:
  // this one has never heard of the lab the file before left running.
  running = null;
  return {
    backend,
    stop: async () => {
      await backend.stop();
      await rm(uiDir, { recursive: true, force: true });
    },
  };
}

export interface Lab {
  id: string;
  /** Inventory ids by node name. */
  devices: Record<string, string>;
}

/** A lab with simulated IOS switches, started, and the inventory ids of its nodes. */
export async function startLab(rpc: Rpc, name: string, nodes: string[]): Promise<Lab> {
  if (running) await rpc('labs.stop', { id: running });
  const lab = await rpc<{ id: string }>('labs.create', { name });
  for (const node of nodes) {
    await rpc('labs.node.add', { lab_id: lab.id, model: 'switch', name: node });
  }
  await rpc('labs.start', { id: lab.id });
  running = lab.id;

  const devices = await rpc<{ id: string; name: string }[]>('devices.list', {});
  const ids: Record<string, string> = {};
  for (const node of nodes) {
    const found = devices.find((device) => device.name === `${name}/${node}`);
    if (!found) throw new Error(`the lab did not produce a device for ${node}`);
    ids[node] = found.id;
  }
  return { id: lab.id, devices: ids };
}

async function jobDone(rpc: Rpc, id: string): Promise<void> {
  await expect
    .poll(async () => (await rpc<{ state: string }>('jobs.get', { id })).state, { timeout: 60_000 })
    .not.toBe('running');
}

/** Backs the devices up through the API, for tests that start from "captured". */
export async function backUp(rpc: Rpc, deviceIds: string[]): Promise<void> {
  const started = await rpc<{ job_id: string }>('config.backup', { device_ids: deviceIds });
  await jobDone(rpc, started.job_id);
}

/** Replaces a lab node's configuration at its own console, and reboots it onto it. */
export async function atTheConsole(rpc: Rpc, lab: string, node: string, startup: string): Promise<void> {
  const result = await rpc<{ rejected: { line: string; error: string }[] }>('labs.node.config_set', {
    lab_id: lab,
    node,
    startup,
  });
  expect(result.rejected, 'the simulator rejected a line of the configuration').toEqual([]);
}

/**
 * Types at a device's console, as somebody bypassing Nocturne does: line by
 * line, each one answered before the next. Without a `write memory` among the
 * lines what they change is lost at the next restart.
 */
export async function typeAt(rpc: Rpc, deviceId: string, commands: string[]): Promise<void> {
  const session = await rpc<{ id: string }>('terminal.open', {
    device_id: deviceId,
    cols: 120,
    rows: 30,
    log: false,
  });
  const screen = async () => {
    const { scrollback } = await rpc<{ scrollback: string }>('terminal.attach', { session_id: session.id });
    return Buffer.from(scrollback, 'base64').toString();
  };
  /** Waits for the next prompt. A message of the device's own may follow it. */
  const answered = async (before: string) => {
    await expect
      .poll(async () => /\n\S+[>#] ?(\r?\n|$)/.test((await screen()).slice(before.length)))
      .toBe(true);
    return screen();
  };
  let shown = await answered('');
  for (const command of ['enable', ...commands]) {
    await rpc('terminal.input', { session_id: session.id, data: `${command}\r` });
    shown = await answered(shown);
  }
  await rpc('terminal.close', { session_id: session.id });
}

/** Plans, approves and applies a change of ours, and waits until it is over. */
export async function applyChange(
  rpc: Rpc,
  title: string,
  deviceId: string,
  lines: string[],
): Promise<string> {
  const created = await rpc<{ change: { id: string } }>('changes.create', {
    title,
    targets: [{ device_id: deviceId, intent: { type: 'lines', lines } }],
    plan: true,
  });
  const id = created.change.id;
  const get = () =>
    rpc<{ state: string; targets: { plan: { plan_hash: string } | null }[] }>('changes.get', { id });
  await expect.poll(async () => (await get()).state, { timeout: 60_000 }).toBe('planned');
  const hash = (await get()).targets[0]?.plan?.plan_hash;
  await rpc('changes.approve', { id, plan_hashes: [hash] });
  await rpc('changes.apply', { id });
  await expect.poll(async () => (await get()).state, { timeout: 90_000 }).toBe('applied');
  return id;
}

/**
 * A switch configuration with two descriptions, a user password and an SNMP
 * community in it: changes a diff can show and secrets redaction must hide.
 * No `enable secret`, because setting one locks Nocturne's own credential
 * out of privileged mode and the next backup then fails — which is correct
 * of it, and not what these tests are about.
 */
export const CONFIGURED = `!
version 15.2
no service password-encryption
!
hostname SW1
!
username netops privilege 15 password 0 sup3rsecret
no aaa new-model
!
snmp-server community public RO
!
spanning-tree mode pvst
!
interface FastEthernet0/1
 description uplink to dist-1
!
interface FastEthernet0/2
 description reception desk
!
interface Vlan1
 no ip address
 shutdown
!
line con 0
line vty 0 4
 login
!
end
`;
