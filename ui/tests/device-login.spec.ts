/**
 * The login a device is monitored with, from the form to the counters.
 *
 * It is how most networks begin: a few switches that can be managed, by SNMP
 * and a web page, and none of them has a command line to log in to. The engine
 * is a real `nocturne-server`, and the switches answer it with real SNMP
 * packets on loopback (`support/snmp-switch.ts`), so what the form promises is
 * proved by the monitor reading the device afterwards.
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
import { rpcFor, type Rpc } from './support/seed';
import { startSnmpSwitch, type SnmpSwitch } from './support/snmp-switch';

const run = promisify(execFile);
const UI_DIR = resolve(fileURLToPath(new URL('..', import.meta.url)));

test.describe.configure({ mode: 'serial', timeout: 120_000 });

let backend: Backend;
let uiDir: string;
let poe: SnmpSwitch;

const COMMUNITY = 'campusread';
const DESCRIPTION = 'ONV-H3108PLS-I Managed Industrial PoE Switch, firmware V1.0.4';

interface Monitor {
  enabled: boolean;
  icmp: boolean;
  snmp: boolean;
  snmp_credential_id?: string | null;
  snmp_port?: number | null;
  interval_s: number;
}

interface Device {
  id: string;
  name: string;
  site: string;
  credential_id: string | null;
  monitor: Monitor;
  state: { last_checked: number | null };
}

test.beforeAll(async () => {
  test.setTimeout(900_000);
  // Built outside `ui/dist`: the server crate embeds that directory, so
  // writing to it would make cargo rebuild the whole binary first.
  uiDir = await mkdtemp(join(tmpdir(), 'nocturne-ui-'));
  await run('pnpm', ['exec', 'vite', 'build', '--outDir', uiDir, '--emptyOutDir'], {
    cwd: UI_DIR,
    timeout: 180_000,
  });
  backend = await startBackend({ uiDir });
  poe = await startSnmpSwitch({
    community: COMMUNITY,
    sysName: 'PoE-SW-05',
    sysDescr: DESCRIPTION,
  });
});

test.afterAll(async () => {
  await poe?.stop();
  await backend?.stop();
  if (uiDir) await rm(uiDir, { recursive: true, force: true });
});

/** The switch in the form that turns SNMP on. */
const snmpSwitch = (drawer: Locator) =>
  drawer.getByRole('switch', { name: 'Interface counters and health over SNMP' });

const textbox = (within: Locator, name: string) =>
  within.getByRole('textbox', { name, exact: true });

/** Opens the form of a device from its page, as somebody who wants to change it does. */
async function edit(page: Page, id: string): Promise<Locator> {
  await openApp(page, `/devices/${id}`, { backend });
  await page.getByRole('button', { name: 'More device actions' }).click();
  await page.getByRole('menuitem', { name: 'Edit device…' }).click();
  return page.getByRole('dialog');
}

/** Whether the monitor has read a device over SNMP, and how many ports it found. */
async function readBySnmp(rpc: Rpc, id: string): Promise<{ ok: boolean | null; ports: number }> {
  const view = await rpc<{
    sources: { snmp: { ok: boolean | null } };
    interfaces: unknown[];
  }>('monitor.device', { device_id: id });
  return { ok: view.sources.snmp.ok, ports: view.interfaces.length };
}

const byName = async (rpc: Rpc, name: string) =>
  (await rpc<Device[]>('devices.list')).find((device) => device.name === name);

test('a device that is only monitored can be given a community, is checked with it, and is read', async ({
  page,
  request,
}) => {
  const console = watchConsole(page);
  const rpc = rpcFor(request, backend);
  await openApp(page, '/devices', { backend });
  await page.getByRole('button', { name: 'Add device' }).first().click();

  const drawer = page.getByRole('dialog');
  await drawer.getByRole('combobox', { name: 'Connection' }).selectOption('none');
  await textbox(drawer, 'Address').fill(poe.address);
  await snmpSwitch(drawer).check({ force: true });

  // No login exists that could be chosen, so one is asked for on the spot.
  const box = drawer.getByRole('group', { name: 'New SNMP login' });
  await textbox(box, 'Name').fill('Campus read');
  await textbox(box, 'Community').fill(COMMUNITY);
  await textbox(drawer, 'SNMP port').fill(String(poe.port));
  await textbox(drawer, 'Ask every').fill('5');

  await drawer.getByRole('button', { name: 'Save and test SNMP' }).click();
  const answer = drawer.getByRole('status');
  await expect(answer).toContainText('SNMP answers: it calls itself PoE-SW-05', { timeout: 30_000 });
  await expect(answer).toContainText(DESCRIPTION);
  // Nothing is said about a login on a command line it does not have.
  await expect(answer).not.toContainText('Log in');

  // It was added by its address; its own name is one press away.
  await drawer.getByRole('button', { name: 'Call it “PoE-SW-05”' }).click();
  await drawer.getByRole('button', { name: 'Save changes' }).click();
  await expect(drawer).toBeHidden();
  await expect(page.getByRole('link', { name: 'PoE-SW-05' })).toBeVisible();

  const device = await byName(rpc, 'PoE-SW-05');
  const logins = await rpc<{ id: string; name: string }[]>('credentials.list');
  expect(logins.map(({ name }) => name)).toEqual(['Campus read']);
  expect(JSON.stringify(logins)).not.toContain(COMMUNITY);
  expect(device).toMatchObject({
    credential_id: null,
    monitor: {
      snmp: true,
      snmp_credential_id: logins[0]?.id,
      snmp_port: poe.port,
      interval_s: 5,
    },
  });

  // What the tester never got: the ports, read with the login from the form.
  await expect.poll(() => readBySnmp(rpc, device?.id ?? ''), { timeout: 60_000 }).toEqual({
    ok: true,
    ports: 4,
  });
  expect(console.messages, backend.log()).toEqual([]);
});

test('the check asks SNMP too and says the name it answered, though the login on the command line fails', async ({
  page,
  request,
}) => {
  const console = watchConsole(page);
  const rpc = rpcFor(request, backend);
  await rpc('credentials.create', {
    name: 'Both',
    username: 'netops',
    password: 'not-a-real-password',
    snmp_version: 'v2c',
    snmp_community: COMMUNITY,
  });

  await openApp(page, '/devices', { backend });
  await page.getByRole('button', { name: 'Add device' }).first().click();
  const drawer = page.getByRole('dialog');
  await textbox(drawer, 'Name').fill('closed-ssh');
  await textbox(drawer, 'Address').fill(poe.address);
  // Port 1 is where nothing listens.
  await textbox(drawer, 'Port').fill('1');
  await drawer.getByRole('combobox', { name: 'Credential' }).click();
  await page.getByRole('option', { name: /^Both/ }).click();
  await snmpSwitch(drawer).check({ force: true });
  // The login that is chosen already holds a community: nothing has to be chosen twice.
  await expect(drawer.getByRole('combobox', { name: 'SNMP login' })).toHaveValue('The same as above');
  await textbox(drawer, 'SNMP port').fill(String(poe.port));

  await drawer.getByRole('button', { name: 'Save and test connection' }).click();
  const answer = drawer.getByRole('status');
  await expect(answer).toContainText('Could not connect', { timeout: 60_000 });
  await expect(answer).toContainText('SNMP answers: it calls itself PoE-SW-05');

  expect((await byName(rpc, 'closed-ssh'))?.monitor.snmp_credential_id ?? null).toBeNull();
  expect(console.messages, backend.log()).toEqual([]);
});

test('editing a device keeps its SNMP login, and a poll in between does not undo what was typed', async ({
  page,
  request,
}) => {
  const console = watchConsole(page);
  const rpc = rpcFor(request, backend);
  const before = await byName(rpc, 'PoE-SW-05');
  const id = before?.id ?? '';

  const drawer = await edit(page, id);
  await expect(drawer.getByRole('combobox', { name: 'SNMP login' })).toHaveValue('Campus read');
  await expect(textbox(drawer, 'SNMP port')).toHaveValue(String(poe.port));
  await textbox(drawer, 'Site').fill('Block C');

  // It is polled every five seconds, and the page is told about it each time.
  const checked = before?.state.last_checked ?? 0;
  await expect
    .poll(async () => (await rpc<Device>('devices.get', { id })).state.last_checked, {
      timeout: 60_000,
    })
    .toBeGreaterThan(checked + 5_000);
  await expect(textbox(drawer, 'Site')).toHaveValue('Block C');

  await drawer.getByRole('button', { name: 'Save changes' }).click();
  await expect(drawer).toBeHidden();
  const after = await rpc<Device>('devices.get', { id });
  expect(after.site).toBe('Block C');
  expect(after.monitor).toEqual(before?.monitor);
  expect(console.messages, backend.log()).toEqual([]);
});

test('a device that cannot be read over SNMP is put right where the link about it leads', async ({
  page,
  request,
}) => {
  const console = watchConsole(page);
  const rpc = rpcFor(request, backend);
  // As it could be saved until now: switched on, and nothing to ask it with.
  const broken = await rpc<Device>('devices.create', {
    name: 'annex-poe',
    address: poe.address,
    transport: 'none',
    monitor: { enabled: true, icmp: true, snmp: true, snmp_port: poe.port, interval_s: 5 },
  });

  await openApp(page, `/devices/${broken.id}?edit=monitoring`, { backend });
  const drawer = page.getByRole('dialog', { name: 'Edit annex-poe' });
  const login = drawer.getByRole('combobox', { name: 'SNMP login' });
  await expect(login).toBeFocused();
  await expect(login).toBeInViewport();
  await expect(login).toHaveAccessibleDescription(/There is no login to ask it with/);

  await login.press('ArrowDown');
  await page.getByRole('option', { name: /^Campus read/ }).click();
  await drawer.getByRole('button', { name: 'Save changes' }).click();
  await expect(drawer).toBeHidden();
  // Reloading the page, or going back to it, does not open the form again.
  expect(page.url()).not.toContain('edit=');
  await expect(page.getByText('Campus read · port')).toBeVisible();

  await expect.poll(() => readBySnmp(rpc, broken.id), { timeout: 60_000 }).toEqual({
    ok: true,
    ports: 4,
  });
  expect(console.messages, backend.log()).toEqual([]);
});

test('a building full of switches is given its community in one go', async ({ page, request }) => {
  const console = watchConsole(page);
  const rpc = rpcFor(request, backend);
  const block = ['block-d-1', 'block-d-2', 'block-d-3'];
  for (const name of block) {
    await rpc('devices.create', { name, address: poe.address, transport: 'none' });
  }

  await openApp(page, '/devices', { backend });
  await page.getByRole('searchbox', { name: 'Search devices' }).fill('block-d-');
  await expect(page.getByText('3 of 6')).toBeVisible();
  await page.getByRole('checkbox', { name: 'Select all rows' }).click();
  await page.getByRole('button', { name: 'Edit…' }).click();

  const dialog = page.getByRole('dialog', { name: 'Edit 3 devices' });
  await dialog.getByRole('checkbox', { name: 'SNMP', exact: true }).check();
  // Not found out a day later by a counter that never comes.
  await expect(dialog.getByRole('status')).toContainText(
    '3 devices would be switched on for SNMP and have no login to be asked with: block-d-1, block-d-2 and block-d-3',
  );
  await dialog.getByRole('checkbox', { name: 'SNMP login' }).check();
  await dialog.getByRole('button', { name: 'New…' }).click();
  await expect(textbox(dialog, 'Community')).toBeFocused();
  await page.keyboard.type(COMMUNITY);
  await textbox(dialog, 'Name').fill('Block D');
  await expect(dialog.getByRole('status')).toBeHidden();
  await dialog.getByRole('checkbox', { name: 'SNMP port' }).check();
  await textbox(dialog, 'SNMP port').fill(String(poe.port));
  await expect(dialog).toContainText(
    `This will switch on SNMP, ask over SNMP with “Block D”, ask on SNMP port ${poe.port} on 3 devices.`,
  );
  await dialog.getByRole('button', { name: 'Apply to 3 devices' }).click();
  await expect(dialog).toBeHidden();

  const login = (await rpc<{ id: string; name: string }[]>('credentials.list')).find(
    ({ name }) => name === 'Block D',
  );
  expect(login).toBeDefined();
  for (const name of block) {
    expect((await byName(rpc, name))?.monitor, name).toMatchObject({
      enabled: true,
      icmp: true,
      snmp: true,
      snmp_credential_id: login?.id,
      snmp_port: poe.port,
      interval_s: 60,
    });
  }
  expect(console.messages, backend.log()).toEqual([]);
});

test('names as long as somebody made them stay inside the form, on a phone as well', async ({
  page,
  request,
}) => {
  const rpc = rpcFor(request, backend);
  // Without a place to break at, as many people write them.
  const name = 'SNMP_read_only_of_the_engineering_faculty_block_C_third_floor_cabinets_01_to_12';
  const login = await rpc<{ id: string }>('credentials.create', {
    name,
    snmp_version: 'v2c',
    snmp_community: COMMUNITY,
  });
  const device = await rpc<Device>('devices.create', {
    name: 'PoE_SW_engineering_faculty_block_C_third_floor_cabinet_07_switch_02',
    address: poe.address,
    transport: 'none',
    monitor: { snmp: true, snmp_credential_id: login.id, snmp_port: poe.port },
  });

  await page.setViewportSize({ width: 390, height: 844 });
  await openApp(page, `/devices/${device.id}?edit=monitoring`, { backend });
  const drawer = page.getByRole('dialog');
  const change = drawer.getByRole('button', { name: `Change “${name}”…` });
  await expect(change).toBeVisible();
  const [frame, button] = [await drawer.boundingBox(), await change.boundingBox()];
  const right = (box: typeof frame) => (box?.x ?? 0) + (box?.width ?? 0);
  expect(right(button)).toBeLessThan(right(frame));

  await change.click();
  for (const heading of [`Edit ${device.name}`, `Change “${name}”`]) {
    const cut = await drawer
      .getByRole('heading', { name: heading })
      .evaluate((title) => title.scrollWidth - title.clientWidth);
    expect(cut, heading).toBeLessThanOrEqual(0);
  }
});

test('a community that was changed on the switch is met with silence, and the page says what that means', async ({
  page,
  request,
}) => {
  const console = watchConsole(page);
  const rpc = rpcFor(request, backend);
  const id = (await byName(rpc, 'PoE-SW-05'))?.id ?? '';
  await openApp(page, `/devices/${id}`, { backend });
  await page.getByRole('button', { name: 'Test', exact: true }).click();
  const answer = page.getByRole('main').getByRole('status');
  await expect(answer).toContainText('SNMP answers: it calls itself PoE-SW-05', { timeout: 30_000 });

  poe.setCommunity('somebody-changed-it');
  await page.getByRole('button', { name: 'Test', exact: true }).click();
  await expect(answer).toContainText('SNMP does not answer', { timeout: 60_000 });
  await expect(answer).toContainText('which community or user may read?');
  // Whether the switch is there at all is the next question. Whether this
  // machine may send a ping is not for a test to decide, so either answer is
  // one, as long as the two are not mixed up.
  await answer.getByRole('button', { name: 'Ping it' }).click();
  await expect(
    page.getByText(/^(It answers.*|No answer to 3 pings|The ping could not be sent)$/),
  ).toBeVisible({ timeout: 60_000 });

  // The new one, typed where it is needed, for every device that uses the login.
  const drawer = await edit(page, id);
  await drawer.getByRole('button', { name: 'Change “Campus read”…' }).click();
  const box = drawer.getByRole('group', { name: 'Change this SNMP login' });
  await expect(textbox(box, 'Community')).toBeFocused();
  await expect(box).toContainText('One other device uses this login');
  await page.keyboard.type('somebody-changed-it');
  await page.keyboard.press('Enter');
  await expect(box).toBeHidden();
  await drawer.getByRole('button', { name: 'Test SNMP' }).click();
  await expect(drawer.getByRole('status')).toContainText('SNMP answers: it calls itself PoE-SW-05', {
    timeout: 30_000,
  });
  expect(console.messages, backend.log()).toEqual([]);
});
