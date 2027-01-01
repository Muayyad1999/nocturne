/**
 * Signing in to a camera, as a person does it, against a real engine and a
 * small camera of our own (`support/camera.ts`). The screen may not cost
 * anybody a locked camera, so what is checked is not only what it says: the
 * camera counts.
 */

import { execFile } from 'node:child_process';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { expect, test, type Locator, type Page } from '@playwright/test';
import { openApp, watchConsole } from './support/app';
import { startBackend, type Backend } from './support/backend';
import { CAMERA_LOGIN, startCamera, type Camera } from './support/camera';
import { rpcFor, type Rpc } from './support/seed';

const run = promisify(execFile);
const UI_DIR = resolve(fileURLToPath(new URL('..', import.meta.url)));

test.describe.configure({ mode: 'serial', timeout: 300_000 });
test.use({ actionTimeout: 30_000 });

let backend: Backend;
let uiDir: string;
const cameras: Camera[] = [];

test.beforeAll(async () => {
  test.setTimeout(300_000);
  uiDir = await mkdtemp(join(tmpdir(), 'nocturne-ui-'));
  await run('pnpm', ['exec', 'vite', 'build', '--outDir', uiDir, '--emptyOutDir'], {
    cwd: UI_DIR,
    timeout: 180_000,
    // On Windows pnpm is a script, and a script needs a shell.
    shell: process.platform === 'win32',
  });
  backend = await startBackend({ uiDir });
});

test.afterAll(async () => {
  for (const camera of cameras) await camera.close();
  await backend?.stop();
  if (uiDir) await rm(uiDir, { recursive: true, force: true });
});

/** A camera in the inventory, with its right login in the vault. */
async function camera(rpc: Rpc, name: string, ways?: Parameters<typeof startCamera>[0]): Promise<Camera> {
  const made = await startCamera(ways);
  cameras.push(made);
  const { id } = await rpc<{ id: string }>('credentials.create', { name: `${name} login`, ...CAMERA_LOGIN });
  await rpc('devices.create', { name, address: '127.0.0.1', transport: 'none', profile: 'uniview_camera', credential_id: id });
  return made;
}

const logins = (page: Page) => page.getByRole('table', { name: 'Logins at cameras and recorders' });
const certificates = (page: Page) => page.getByRole('table', { name: 'Certificates of devices' });
const drawerOf = (page: Page, name: string) => page.getByRole('dialog', { name: `Login at ${name}` });

async function look(page: Page, name: string, port: number): Promise<void> {
  await logins(page).getByRole('button', { name: `Look at it… ${name}` }).click();
  const drawer = drawerOf(page, name);
  await drawer.getByText('Where and how').click();
  await drawer.getByRole('textbox', { name: 'Port' }).fill(String(port));
}

test('a first login, a wrong one, and no third one before the lock', async ({ page, request }) => {
  const console = watchConsole(page);
  const gate = await camera(rpcFor(request, backend), 'Gate');
  await openApp(page, '/settings/security', { backend });
  await expect(logins(page).getByText('Not tried yet')).toBeVisible();

  await look(page, 'Gate', gate.port);
  const drawer = drawerOf(page, 'Gate');
  expect(gate.signed()).toBe(0);
  await drawer.getByRole('button', { name: 'Try it' }).click();
  await expect(drawer.getByText('The login works')).toBeVisible();
  await expect(drawer.getByText('Its certificate is remembered from now on')).toBeVisible();
  expect([gate.signed(), gate.wrong()]).toEqual([1, 0]);

  // Somebody believes the password was changed. One wrong try may be made
  // beside a login that works; the next that is safe is kept for that one.
  await type(drawer, 'perhaps this');
  await expect(drawer.getByText('The login was refused')).toBeVisible();
  await type(drawer, 'or this one');
  await expect(drawer.getByText('The login was not sent')).toBeVisible();
  expect(gate.wrong()).toBe(1);

  await drawer.getByRole('button', { name: 'Close' }).click();
  await expect(logins(page).getByText('1 of 3 assumed').first()).toBeVisible();
  expect(console.messages).toEqual([]);
});

/** A login for one try, typed and sent off with Enter. */
async function type(drawer: Locator, password: string): Promise<void> {
  await drawer.getByLabel('Login', { exact: true }).selectOption({ label: 'Another one, typed here and kept nowhere' });
  await drawer.getByRole('textbox', { name: 'User name' }).fill(CAMERA_LOGIN.username);
  const field = drawer.getByLabel(/^Password/);
  await field.fill(password);
  await field.press('Enter');
}

test('another certificate is asked about before anything is sent', async ({ page, request }) => {
  const console = watchConsole(page);
  const yard = await camera(rpcFor(request, backend), 'Yard');
  await openApp(page, '/settings/security', { backend });
  await look(page, 'Yard', yard.port);
  const drawer = drawerOf(page, 'Yard');
  await drawer.getByRole('button', { name: 'Try it' }).click();
  await expect(drawer.getByText('The login works')).toBeVisible();

  await yard.resets();
  await drawer.getByRole('button', { name: 'Try it' }).click();
  const question = page.getByRole('dialog', { name: 'Yard shows another certificate than before' });
  await expect(question).toBeVisible();
  await expect(question.getByRole('button', { name: 'Keep refusing' })).toBeFocused();
  expect(yard.signed()).toBe(1);
  await page.keyboard.press('Enter');
  await expect(question).toBeHidden();
  await drawer.getByRole('button', { name: 'Close' }).click();

  const row = certificates(page).getByRole('row').filter({ hasText: 'Yard' });
  await expect(row.getByText('Another one')).toBeVisible();
  await row.getByRole('button', { name: 'Look at the certificate… Yard' }).click();
  await question.getByRole('textbox', { name: 'Type Yard to trust it' }).fill('yard');
  await question.getByRole('button', { name: 'Trust the new certificate' }).click();
  await expect(question).toBeHidden();
  await expect(row.getByText('The same')).toBeVisible();

  await logins(page).getByRole('button', { name: 'Look at it… Yard' }).click();
  await drawer.getByRole('button', { name: 'Try it' }).click();
  await expect(drawer.getByText('The login works')).toBeVisible();
  expect([yard.signed(), yard.wrong()]).toEqual([2, 0]);
  expect(console.messages).toEqual([]);
});

test('a camera that speaks HTTP only is asked over it when somebody says so', async ({ page, request }) => {
  const barn = await camera(rpcFor(request, backend), 'Barn', { tls: false });
  await openApp(page, '/settings/security', { backend });
  await look(page, 'Barn', barn.port);
  const drawer = drawerOf(page, 'Barn');
  await drawer.getByRole('button', { name: 'Try it' }).click();
  await expect(drawer.getByText('does not answer over HTTPS')).toBeVisible();
  expect(barn.signed()).toBe(0);
  await drawer.getByRole('button', { name: `Ask over HTTP at port ${barn.port}` }).click();
  await expect(drawer.getByText('The login works')).toBeVisible();
  await expect(drawer.getByText(`HTTP in clear, port ${barn.port}`).first()).toBeVisible();
});

// The last one: what was tried at an address counts for every device at it that
// nothing tells apart yet, and all of these are at one.
test('two wrong ones are as many as may be tried where nobody knows after how many it locks', async ({ page, request }) => {
  const shed = await camera(rpcFor(request, backend), 'Shed');
  await openApp(page, '/settings/security', { backend });
  await look(page, 'Shed', shed.port);
  const drawer = drawerOf(page, 'Shed');
  await type(drawer, 'perhaps this');
  await expect(drawer.getByText('The login was refused')).toBeVisible();
  await type(drawer, 'or this one');
  await expect(drawer.getByText('One more wrong try could lock this login for everybody.')).toBeVisible();
  await expect(drawer.getByRole('button', { name: 'Try it' })).toBeDisabled();
  await type(drawer, 'and a third');
  await page.waitForTimeout(500);
  expect(shed.wrong()).toBe(2);
});
