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
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { expect, test, type Page } from '@playwright/test';
import { goTo, openApp, watchConsole } from './support/app';
import { startBackend, type Backend } from './support/backend';
import { rpcFor } from './support/seed';
import { sshDevice } from './support/ssh';

const run = promisify(execFile);
const UI_DIR = resolve(fileURLToPath(new URL('..', import.meta.url)));
const MASTER = 'correct horse battery';
const OUTAGE = 'Core switch unreachable';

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

/** Stops the engine and starts it again on the same data and the same port, as a restart does. */
async function restart(): Promise<void> {
  const port = Number(new URL(backend.url).port);
  await backend.stop();
  backend = await startBackend({ uiDir, dataDir, port });
}

/** Somebody who is told things: the receiving end of a webhook channel, on this machine. */
async function receiver(): Promise<{ url: string; told: () => string[]; close: () => Promise<void> }> {
  const told: string[] = [];
  const server = createServer((request, response) => {
    const chunks: Buffer[] = [];
    request.on('data', (chunk: Buffer) => chunks.push(chunk));
    request.on('end', () => {
      const body = JSON.parse(Buffer.concat(chunks).toString('utf8')) as { alert?: { title?: string } };
      told.push(body.alert?.title ?? '');
      response.end();
    });
  });
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
  const { port } = server.address() as AddressInfo;
  return {
    url: `http://127.0.0.1:${port}/hook`,
    told: () => told,
    close: () => new Promise((done) => server.close(() => done())),
  };
}

const gateOf = (page: Page) => page.getByRole('dialog', { name: 'Unlock Nocturne' });
const bandOf = (page: Page) => page.getByRole('status').filter({ hasText: 'The vault is locked:' });

test('a locked vault is unlocked from any page, and what waited goes on by itself', async ({ page, context, request }) => {
  const console = watchConsole(page);
  let rpc = rpcFor(request, backend);
  const nightShift = await receiver();
  await rpc('credentials.create', { name: 'Campus', username: 'netops', password: 'not-a-real-password' });
  await rpc('notify.channels.save', {
    name: 'Night shift',
    kind: 'webhook',
    url: nightShift.url,
    own_network: true,
    enabled: true,
  });

  // The password is set where a person sets it.
  await openApp(page, '/settings/security', { backend });
  await page.getByRole('button', { name: 'Set a master password' }).click();
  const set = page.getByRole('dialog', { name: 'Set a master password' });
  await set.getByRole('textbox', { name: 'New master password' }).fill(MASTER);
  await set.getByRole('textbox', { name: 'Repeat it' }).fill(MASTER);
  await set.getByRole('button', { name: 'Save' }).click();
  await expect(page.getByText('Unlocked', { exact: true })).toBeVisible();
  expect(console.messages, backend.log()).toEqual([]);

  await restart();
  rpc = rpcFor(request, backend);
  expect(await rpc<{ state: string }>('vault.state')).toMatchObject({ state: 'locked' });
  // Something breaks before anybody has come to unlock it.
  await rpc('alerts.raise', { severity: 'critical', title: OUTAGE, dedup_key: 'e2e:core' });

  // The page that was left open asks as soon as it has found the engine again…
  const gate = gateOf(page);
  await expect(gate).toBeVisible({ timeout: 30_000 });
  // (What it asked for while there was none is an error in its console, rightly.)
  const complaints = console.messages.length;
  // …and so does any page, on every screen, and says what stands still until then.
  await goTo(page, '/devices');
  const other = await context.newPage();
  await openApp(other, '/monitoring', { backend });
  await expect(gateOf(other)).toBeVisible();
  await expect(gate).toContainText('devices cannot be logged in to');
  await expect(gate).toContainText('1 notification channel sends nothing (1 notice waits)');
  await expect(gate.getByRole('alert')).toContainText(`Critical alert: ${OUTAGE}`);
  const field = gate.getByRole('textbox', { name: 'Master password' });
  await expect(field).toBeFocused();

  // The wrong one says so and stays, with what was typed.
  await field.fill('correct horse batter');
  await field.press('Enter');
  await expect(gate.getByText('That is not the master password.')).toBeVisible();
  await expect(field).toHaveValue('correct horse batter');
  await expect(field).toBeFocused();
  expect(nightShift.told()).not.toContain(OUTAGE);

  // The right answer is all it takes, for every screen and for what waited.
  await field.fill(MASTER);
  await gate.getByRole('button', { name: 'Unlock', exact: true }).click();
  await expect(gate).toBeHidden();
  await expect(gateOf(other)).toBeHidden();
  await expect(bandOf(other)).toBeHidden();
  expect(await rpc<{ state: string }>('vault.state')).toMatchObject({ state: 'unlocked' });
  await expect.poll(nightShift.told, { timeout: 20_000 }).toContain(OUTAGE);

  // What was typed, right or wrong, is written down nowhere.
  const everything = JSON.stringify(await rpc('audit.list', { limit: 200 })) + backend.log();
  expect(everything).toContain('vault.wrong_password');
  expect(everything).not.toContain('horse');

  await other.close();
  await nightShift.close();
  expect(console.messages.slice(complaints), backend.log()).toEqual([]);
});

test('carrying on without it leaves a band on every page until the vault changes', async ({ page, request }) => {
  const rpc = rpcFor(request, backend);
  await rpc('vault.lock');
  await openApp(page, '/devices', { backend });
  await gateOf(page).getByRole('button', { name: 'Carry on without it' }).click();
  await expect(gateOf(page)).toBeHidden();
  await expect(bandOf(page)).toContainText(
    'The vault is locked: devices cannot be logged in to and 1 notification channel sends nothing.',
  );

  // Not asked again on the next page, nor after a reload.
  await goTo(page, '/lab');
  await expect(bandOf(page)).toBeVisible();
  await page.reload();
  await expect(bandOf(page)).toBeVisible();
  await expect(gateOf(page)).toBeHidden();

  // A page that says what the locked vault holds up has the way out beside it.
  await goTo(page, '/monitoring');
  await page.getByRole('button', { name: 'Unlock the vault…' }).click();
  await expect(gateOf(page)).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(gateOf(page)).toBeHidden();
  await expect(bandOf(page)).toBeVisible();
  // And a channel says of itself why it is quiet.
  await goTo(page, '/monitoring/rules');
  await expect(page.getByRole('row').filter({ hasText: 'Night shift' })).toContainText('Waits for the vault');

  // Where a person looks for it: no more a button the engine refuses.
  await goTo(page, '/settings/security');
  const vault = page.locator('section').filter({ has: page.getByRole('heading', { name: 'Credential vault' }) });
  await expect(vault.getByText('Locked', { exact: true })).toBeVisible();
  await expect(vault.getByRole('button')).toHaveText(['Unlock…']);
  await expect(vault).toContainText('--vault-password-file');
  await vault.getByRole('button', { name: 'Unlock…' }).click();
  await gateOf(page).getByRole('textbox', { name: 'Master password' }).fill(MASTER);
  await page.keyboard.press('Enter');
  await expect(gateOf(page)).toBeHidden();
  await expect(bandOf(page)).toBeHidden();
  await expect(vault.getByText('Unlocked', { exact: true })).toBeVisible();
  await expect(vault).toContainText('asks for it after every start');
  await expect(vault.getByRole('button')).toHaveText(['Change master password', 'Lock now']);

  // Locked anew, it is a new question.
  await vault.getByRole('button', { name: 'Lock now' }).click();
  await expect(gateOf(page)).toBeVisible();
  await rpc('vault.unlock', { password: MASTER });
  await expect(gateOf(page)).toBeHidden();

  // A form that an address opens comes up after the question, and under it:
  // it is there once the password is entered, with the focus in it.
  await rpc('vault.lock');
  const device = await rpc<{ id: string }>('devices.create', { name: 'ANNEX-SW', address: '192.0.2.7', transport: 'none' });
  await openApp(page, `/devices/${device.id}?edit=monitoring`, { backend });
  const form = page.getByRole('dialog', { name: 'Edit ANNEX-SW', includeHidden: true });
  await expect(form).toBeVisible();
  await expect(form).toHaveAttribute('inert', '');
  const password = gateOf(page).getByRole('textbox', { name: 'Master password' });
  await expect(password).toBeFocused();
  await password.click();
  await page.keyboard.type(MASTER);
  await page.keyboard.press('Enter');
  await expect(gateOf(page)).toBeHidden();
  await expect(form).not.toHaveAttribute('inert');
  await expect(form.locator(':focus')).toHaveCount(1);

  await rpc('vault.set_password', { current: MASTER, remove: true });
});

test('a changed key is refused until it is trusted by name', async ({ page, context, request }) => {
  const console = watchConsole(page);
  const rpc = rpcFor(request, backend);
  const device = await sshDevice(rpc, 'EDGE-1');
  const reach = () =>
    rpc<{ ok: boolean; error?: { code: string; message: string } }>('devices.test', { id: device.id });
  expect(await reach()).toMatchObject({ ok: true });

  await openApp(page, '/devices', { backend });
  await device.replace();
  expect(await reach()).toMatchObject({ ok: false, error: { code: 'host_key' } });

  // It asks by itself, and Enter is the answer that changes nothing.
  const question = page.getByRole('dialog', { name: 'EDGE-1 shows another key than before' });
  await expect(question).toBeVisible();
  await expect(question.getByRole('button', { name: 'Keep refusing' })).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(question).toBeHidden();

  // Somebody who wants a terminal on it is asked again, and by the question
  // alone: an error that stays would lie on its buttons.
  await goTo(page, '/terminal');
  await page.getByTitle(/^EDGE-1 — /).click();
  await expect(question).toBeVisible();
  await expect(page.getByText('Could not connect')).toBeHidden();
  await page.keyboard.press('Escape');
  await expect(question).toBeHidden();

  // A window that is opened afterwards asks as well: it may be somebody else's.
  const other = await context.newPage();
  await openApp(other, '/devices', { backend });
  const again = other.getByRole('dialog', { name: 'EDGE-1 shows another key than before' });
  await expect(again).toBeVisible();

  // This one has its answer, also after a reload and the poll of a minute later.
  await page.reload();
  expect(await reach()).toMatchObject({ ok: false, error: { code: 'host_key' } });
  // Where the refusal says to go, there is something to do there.
  await goTo(page, '/settings/security');
  const row = page.getByLabel('Refused SSH host keys').getByRole('row').filter({ hasText: 'EDGE-1' });
  await expect(row).toContainText('Another key');
  // In the smallest window of the desktop application too, the way to the
  // question is not the part of the row that is cut off.
  await page.setViewportSize({ width: 1100, height: 700 });
  const cutOff = () =>
    page.getByLabel('Refused SSH host keys').evaluate((table) => table.scrollWidth - (table.parentElement?.clientWidth ?? 0));
  await expect.poll(cutOff).toBeLessThanOrEqual(0);
  await expect(question).toBeHidden();
  await row.getByRole('button', { name: 'Look at it…' }).click();
  const trust = question.getByRole('button', { name: 'Trust the new key' });
  await expect(trust).toBeDisabled();
  await question.getByRole('textbox', { name: /to trust it$/ }).fill('EDGE-1');
  await trust.click();
  await expect(question).toBeHidden();
  await expect(page.getByText('No key is refused')).toBeVisible();
  await expect(again).toBeHidden();
  await other.close();
  expect(await reach()).toMatchObject({ ok: true });
  expect(console.messages, backend.log()).toEqual([]);
});

test('under strict a new device can be accepted', async ({ page, request }) => {
  const rpc = rpcFor(request, backend);
  await rpc('settings.set', { section: 'connections', value: { host_key_policy: 'strict' } });
  const device = await sshDevice(rpc, 'SW-7');

  // From where a person adds a device and tries it.
  await openApp(page, `/devices/${device.id}`, { backend });
  await page.getByRole('button', { name: 'More device actions' }).click();
  await page.getByRole('menuitem', { name: 'Edit device…' }).click();
  const drawer = page.getByRole('dialog', { name: 'Edit SW-7' });
  await drawer.getByRole('button', { name: 'Test connection' }).click();
  await expect(page.getByText('SW-7 showed a key nobody has confirmed')).toBeVisible();

  await drawer.getByRole('button', { name: 'Look at the key…' }).click();
  const question = page.getByRole('dialog', { name: 'SW-7 shows a key nobody has confirmed' });
  await expect(question).toContainText('show ip ssh');
  await question.getByRole('textbox', { name: /to trust it$/ }).fill('sw-7');
  await question.getByRole('button', { name: 'Trust this key' }).click();
  await expect(question).toBeHidden();

  // Back where the person was, and it works now.
  await drawer.getByRole('button', { name: 'Test connection' }).click();
  await expect(drawer.getByRole('status')).toContainText('Connected');
  expect(await rpc('devices.test', { id: device.id })).toMatchObject({ ok: true });

  await rpc('settings.set', { section: 'connections', value: { host_key_policy: 'tofu' } });
});
