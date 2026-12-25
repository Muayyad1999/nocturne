/**
 * The way back in, against a real engine (`docs/dev/spec-way-back-in.md`).
 *
 * Two dead ends a person could walk into with nothing but the interface, and
 * could not walk out of again:
 *
 *  1. Set a master password, restart Nocturne: the vault is locked, and no
 *     screen unlocked it. Settings offered only "Change master password",
 *     which the engine refused because the vault was locked.
 *  2. Replace a device: its SSH host key is another one, Nocturne refuses it
 *     and says to trust it under Settings → Security → Known hosts, where
 *     there was nothing to trust it with.
 *
 * Both are walked here as a person walks them, and each ends with the person
 * back at work.
 */

import { execFile } from 'node:child_process';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { expect, test } from '@playwright/test';
import { openApp } from './support/app';
import { startBackend, type Backend } from './support/backend';
import { rpcFor, type Rpc } from './support/seed';

const run = promisify(execFile);
const UI_DIR = resolve(fileURLToPath(new URL('..', import.meta.url)));
const MASTER = 'correct horse battery';

test.describe.configure({ mode: 'serial', timeout: 300_000 });

let backend: Backend;
let uiDir: string;
let dataDir: string;

test.beforeAll(async () => {
  test.setTimeout(300_000);
  uiDir = await mkdtemp(join(tmpdir(), 'nocturne-ui-'));
  dataDir = await mkdtemp(join(tmpdir(), 'nocturne-way-back-'));
  await run('pnpm', ['exec', 'vite', 'build', '--outDir', uiDir, '--emptyOutDir'], {
    cwd: UI_DIR,
    timeout: 180_000,
  });
  backend = await startBackend({ uiDir, dataDir });
});

test.afterAll(async () => {
  await backend?.stop();
  for (const directory of [uiDir, dataDir]) {
    if (directory) await rm(directory, { recursive: true, force: true });
  }
});

/** Stops the engine and starts it again on the same data, as a restart does. */
async function restart(): Promise<void> {
  await backend.stop();
  backend = await startBackend({ uiDir, dataDir });
}

/**
 * A device that is a real SSH server: a lab router's console on a real port.
 * Serving it again on the same port gives it a new host key, which is what
 * replacing a device, or making its keys again, looks like from here.
 */
async function sshDevice(rpc: Rpc, name: string): Promise<{ id: string; replace: () => Promise<void> }> {
  const lab = await rpc<{ id: string }>('labs.create', { name: `${name} bench` });
  await rpc('labs.node.add', { lab_id: lab.id, model: 'router', name: 'R1' });
  const expose = (port: number) =>
    rpc<{ id: string; address: string }>('labs.expose', {
      lab_id: lab.id,
      node: 'R1',
      protocol: 'ssh',
      port,
    });
  let exposed = await expose(0);
  const port = Number(exposed.address.split(':').pop());
  const credential = await rpc<{ id: string }>('credentials.create', {
    name: `${name} login`,
    username: 'netops',
    password: 'not-a-real-password',
  });
  const device = await rpc<{ id: string }>('devices.create', {
    name,
    address: '127.0.0.1',
    port,
    transport: 'ssh',
    profile: 'cisco_ios',
    credential_id: credential.id,
  });
  return {
    id: device.id,
    async replace() {
      await rpc('labs.unexpose', { id: exposed.id });
      exposed = await expose(port);
    },
  };
}

test('a locked vault is unlocked from any page', async ({ page, request }) => {
  // The password is set where a person sets it.
  await openApp(page, '/settings/security', { backend });
  await page.getByRole('button', { name: 'Set a master password' }).click();
  const set = page.getByRole('dialog', { name: 'Set a master password' });
  await set.getByRole('textbox', { name: 'New master password' }).fill(MASTER);
  await set.getByRole('textbox', { name: 'Repeat it' }).fill(MASTER);
  await set.getByRole('button', { name: 'Save' }).click();
  await expect(page.getByText('Unlocked', { exact: true })).toBeVisible();

  await restart();
  const rpc = rpcFor(request, backend);
  expect(await rpc<{ state: string }>('vault.state')).toMatchObject({ state: 'locked' });

  // Any page asks, and the right answer is all it takes.
  await openApp(page, '/devices', { backend });
  const gate = page.getByRole('dialog', { name: 'Unlock Nocturne' });
  await expect(gate).toBeVisible();
  await gate.getByRole('textbox', { name: 'Master password' }).fill(MASTER);
  await gate.getByRole('button', { name: 'Unlock' }).click();
  await expect(gate).toBeHidden();
  expect(await rpc<{ state: string }>('vault.state')).toMatchObject({ state: 'unlocked' });

  await rpc('vault.set_password', { current: MASTER, new: '' });
});

test('a changed key is refused until it is trusted by name', async ({ page, request }) => {
  const rpc = rpcFor(request, backend);
  const device = await sshDevice(rpc, 'EDGE-1');
  const reach = () =>
    rpc<{ ok: boolean; error?: { code: string; message: string } }>('devices.test', { id: device.id });
  expect(await reach()).toMatchObject({ ok: true });

  await device.replace();
  expect(await reach()).toMatchObject({ ok: false, error: { code: 'host_key' } });

  // Where the refusal says to go, there is something to do there.
  await openApp(page, '/settings/security', { backend });
  await expect(page.getByText('EDGE-1')).toBeVisible();
  await page.getByRole('button', { name: 'Look at it…' }).click();
  const question = page.getByRole('dialog', { name: /EDGE-1/ });
  await question.getByRole('textbox').fill('EDGE-1');
  await question.getByRole('button', { name: 'Trust the new key' }).click();
  await expect(question).toBeHidden();
  expect(await reach()).toMatchObject({ ok: true });
});
