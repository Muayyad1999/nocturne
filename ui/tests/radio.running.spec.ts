/**
 * The radio links in the running application: the real engine, the real
 * feature, and radios that are consoles on this machine.
 *
 * `radio.spec.ts` shows what the screens do with every answer the contract
 * allows. Here the question is the other one: whether the page says what is
 * so in the application as it is put together today. Most of that is why
 * there is nothing in the list, and what becomes of a link when something
 * else in the application happens to it.
 */

import { execFile } from 'node:child_process';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { expect, test, type Page } from '@playwright/test';
import { openApp, watchConsole } from './support/app';
import { startBackend, type Backend } from './support/backend';
import { masterRows, radioConsole, radioLab, radioType, readRadios, slaveRows, type RadioConsole } from './support/radioDevice';
import { rpcFor, type Rpc } from './support/seed';

const UI_DIR = resolve(fileURLToPath(new URL('..', import.meta.url)));
const MASTER_PASSWORD = 'correct horse battery';

test.describe.configure({ mode: 'serial', timeout: 300_000 });

/** An interface that has already been made can be handed over in NOCTURNE_UI_DIST. */
const prebuilt = process.env.NOCTURNE_UI_DIST;
let uiDir: string;
let backend: Backend;
let rpc: Rpc;
let consoles: RadioConsole[] = [];

test.beforeAll(async () => {
  test.setTimeout(300_000);
  uiDir = prebuilt ?? (await mkdtemp(join(tmpdir(), 'nocturne-ui-')));
  if (prebuilt) return;
  await promisify(execFile)('pnpm', ['exec', 'vite', 'build', '--outDir', uiDir, '--emptyOutDir'], {
    cwd: UI_DIR,
    timeout: 180_000,
  });
});

test.afterAll(async () => {
  if (uiDir && !prebuilt) await rm(uiDir, { recursive: true, force: true });
});

test.beforeEach(async ({ request }) => {
  backend = await startBackend({ uiDir });
  rpc = rpcFor(request, backend);
});

test.afterEach(async () => {
  for (const console of consoles) await console.stop();
  consoles = [];
  await backend?.stop();
});

const open = (page: Page) => openApp(page, '/monitoring/radio', { backend });
const main = (page: Page) => page.getByRole('main');

/** The two ends of one link, both in the inventory and neither read yet. */
async function twoRadios(): Promise<[RadioConsole, RadioConsole]> {
  await radioType(rpc);
  const tower = await radioConsole(rpc, 'TOWER-A', masterRows());
  consoles.push(tower);
  const house = await radioConsole(rpc, 'HOUSE-7', slaveRows());
  consoles.push(house);
  return [tower, house];
}

/** Presses the button as a person does, and waits until the reading is over. */
async function readNow(page: Page): Promise<void> {
  const ended = async () =>
    (await rpc<{ kind: string; state: string }[]>('jobs.list', {})).filter(({ kind, state }) => kind === 'radio.refresh' && state !== 'running')
      .length;
  const before = await ended();
  await page.getByRole('button', { name: 'Read the radios…' }).first().click({ timeout: 10_000 });
  await page.getByRole('button', { name: 'Read now' }).click();
  await expect.poll(ended).toBe(before + 1);
}

test('with what comes with Nocturne no radio is read, and the page lays it on the device types', async ({ page }) => {
  const errors = watchConsole(page);
  await open(page);
  await expect(main(page)).toContainText('This version of Nocturne cannot read radios yet');
  await expect(main(page)).not.toContainText('not in this build');

  await rpc('devices.create', { name: 'MikroTik roof', address: '192.0.2.7', profile: 'mikrotik_routeros' });
  await expect(main(page)).toContainText('1 is of a type whose radios are not collected', { timeout: 60_000 });
  await expect(main(page)).toContainText('This version of Nocturne cannot read radios yet');
  await expect(main(page)).toContainText('this page has sent nothing to them. Reading MikroTik radios comes with a later version');
  await expect(main(page)).not.toContainText('No point-to-point link was found');
  // It would be refused, whatever device it named.
  await expect(page.getByRole('button', { name: 'Read the radios…' })).toHaveCount(0);
  await page.getByRole('link', { name: 'Open the device types' }).click();
  await expect(page.getByText('MikroTik RouterOS').first()).toBeVisible();
  expect(errors.messages).toEqual([]);
});

test('two MikroTik radios paired by hand are kept, and nothing is said to have been read of them', async ({ page }) => {
  const errors = watchConsole(page);
  for (const [name, address] of [['ROOF', '192.0.2.7'], ['BARN', '192.0.2.8']]) await rpc('devices.create', { name, address, profile: 'mikrotik_routeros' });
  await open(page);
  await page.getByRole('button', { name: 'Pair by hand…' }).click();
  const form = page.getByRole('dialog', { name: 'Pair two radios by hand' });
  await expect(form).toContainText('cannot read radios yet, so the pair is kept as you enter it and checked against nothing');
  for (const [end, name] of [['Master', 'ROOF'], ['Slave', 'BARN']] as const) {
    const of = form.getByRole('group', { name: end });
    await of.getByRole('combobox', { name: 'Device' }).fill(name);
    await page.getByRole('option', { name }).click();
    await of.getByLabel('Radio interface').fill('wlan1');
  }
  await form.getByRole('button', { name: 'Pair them' }).click();

  await expect(main(page).getByRole('heading', { name: 'ROOF – BARN' })).toBeVisible();
  const cannot = 'This version of Nocturne cannot read radios yet, so nothing is known of a link but what was entered by hand';
  await expect(main(page)).toContainText(cannot);
  await expect(main(page)).toContainText('neither end read');
  await expect(main(page)).not.toContainText('Read and recorded');
  // It would be refused.
  await expect(page.getByRole('button', { name: 'Read again…' })).toHaveCount(0);
  await page.getByRole('button', { name: 'Back' }).click();
  await expect(main(page)).toContainText(cannot);
  await expect(page.getByRole('table')).toContainText('Neither end read');
  await expect(page.getByRole('table')).not.toContainText('not writable');
  expect(errors.messages).toEqual([]);
});

test('a device type of one’s own fills the list: read by hand, paired, and its page opened', async ({ page }) => {
  const errors = watchConsole(page);
  await open(page);
  await twoRadios();
  await expect(main(page)).toContainText('The radios have not been read yet', { timeout: 60_000 });
  // Nothing in this version does it unasked, and the page does not promise it.
  await expect(main(page)).toContainText('does not read radios by itself');

  await readNow(page);
  await expect(main(page)).toContainText('No point-to-point link was found');
  await expect(main(page)).toContainText('HOUSE-7 wlan1 has been its one station on 1 of the 3 reads running that make a link');
  await readNow(page);
  await readNow(page);
  const link = page.getByRole('link', { name: 'TOWER-A – HOUSE-7' });
  await expect(link).toBeVisible();
  await expect(page.getByRole('table')).toContainText('5180/20');

  await link.click();
  await expect(main(page).getByRole('heading', { name: 'TOWER-A – HOUSE-7' })).toBeVisible();
  await expect(main(page)).toContainText('has no way to plan a change of a radio link');
  // What nobody does here is not told as if it were merely still to do.
  await expect(main(page)).toContainText('keeps no record of the hours in which a radio was read');
  await expect(main(page)).not.toContainText('What has been shown to work');
  await expect(main(page)).not.toContainText('blind end');
  await expect(main(page)).not.toContainText('From what the devices said');
  await expect(main(page)).not.toContainText('a plan you approve');
  // The names of methods mean nothing to whoever looks at a link.
  await expect(main(page)).not.toContainText(/(radio|monitor|changes)\.[a-z]/);
  expect(errors.messages).toEqual([]);
});

test('a type that reads radios is counted for what it reads, and no device for more than there is', async ({ page }) => {
  const [tower] = await twoRadios();
  const { profiles } = await rpc<{ profiles: { name: string; collects: string[] }[] }>('profiles.list');
  const builtIn = profiles.find(({ name }) => name === 'MikroTik RouterOS')!;
  await openApp(page, '/settings/device-types', { backend });
  const row = (name: string) => page.getByRole('row').filter({ hasText: name });
  await expect(row('MikroTik RouterOS')).toContainText(`${builtIn.collects.length} kinds`);
  await expect(row('Radio console')).toContainText('2 kinds');
  // One of the two is a kind the screen has no word of its own for.
  await row('Radio console').getByText('2 kinds').hover();
  await expect(page.getByRole('tooltip')).toHaveText('radio, radio peers');
  // The page of a device has a card for each of its nine, and radios are not among them.
  await openApp(page, `/devices/${tower.id}`, { backend });
  await page.getByRole('tab', { name: 'Data' }).click();
  await expect(main(page)).toContainText('Radio console can read 0 of the 9 kinds');
});

test('a radio that could not be read keeps its link, and the reason stands beside it', async ({ page }) => {
  const [, house] = await twoRadios();
  await readRadios(rpc, 3);
  await open(page);
  await expect(page.getByRole('link', { name: 'TOWER-A – HOUSE-7' })).toBeVisible();
  house.refuses = '% the radio is busy';
  await readNow(page);
  await expect(page.getByRole('link', { name: 'TOWER-A – HOUSE-7' })).toBeVisible();
  const failed = page.getByRole('table', { name: 'Devices whose radios were not read' });
  await expect(failed).toContainText('HOUSE-7');
  await expect(failed).toContainText('the radio is busy');
});

test('a lab that is deleted takes its link with it, also from under an open page', async ({ page }) => {
  const lab = await radioLab(rpc);
  await readRadios(rpc, 3);
  await open(page);
  const link = page.getByRole('link', { name: 'Hill/R1 – Hill/R2' });
  await expect(link).toBeVisible();
  await link.click();
  await expect(main(page).getByRole('heading', { name: 'Hill/R1 – Hill/R2' })).toBeVisible();
  await rpc('labs.delete', { id: lab });
  await expect(main(page)).toContainText('This link is no longer there');
  await page.getByRole('button', { name: 'Show every link' }).click();
  await expect(main(page)).toContainText('No device to read radios from');
  await expect(link).toHaveCount(0);
});

test('with the vault locked the links are there, and the reading says what it waits for', async ({ page }) => {
  const credential = await rpc<{ id: string }>('credentials.create', { name: 'radios', username: 'admin', password: 'not-a-real-password' });
  for (const { id } of await twoRadios()) await rpc('devices.update', { id, credential_id: credential.id });
  await readRadios(rpc, 3);
  await rpc('vault.set_password', { new: MASTER_PASSWORD });
  await rpc('vault.lock');
  await open(page);
  // Nocturne asks for the password first, and lets a person go on without it.
  await page.getByRole('button', { name: 'Carry on without it' }).click();
  await expect(page.getByRole('link', { name: 'TOWER-A – HOUSE-7' })).toBeVisible();
  await readNow(page);
  const failed = page.getByRole('table', { name: 'Devices whose radios were not read' });
  await expect(failed).toContainText('enter the master password');
  await expect(page.getByRole('link', { name: 'TOWER-A – HOUSE-7' })).toBeVisible();

  await rpc('vault.unlock', { password: MASTER_PASSWORD });
  await readNow(page);
  await expect(failed).toHaveCount(0);
});
