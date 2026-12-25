/**
 * `pnpm shots` — the login a device is monitored with: in the form for a
 * device that is only monitored and for one with a command line, in what a
 * test comes back with, on the device's page and in the bulk edit.
 *
 * In both themes at 1440×900, at 1280×720 with the assistant dock open and at
 * the width of a phone, against a real engine and a switch that answers real
 * SNMP. Written to `tests/shots/<night|day>/` to be looked at.
 */

import { execFile } from 'node:child_process';
import { mkdir, mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { test, type Locator, type Page } from '@playwright/test';
import { openApp, settle, type Theme } from './support/app';
import { startBackend, type Backend } from './support/backend';
import { rpcFor, type Rpc } from './support/seed';
import { startSnmpSwitch, type SnmpSwitch } from './support/snmp-switch';

const run = promisify(execFile);
const UI_DIR = resolve(fileURLToPath(new URL('..', import.meta.url)));
const SHOTS = resolve(fileURLToPath(new URL('./shots', import.meta.url)));

const COMMUNITY = 'campusread';
const THEMES: readonly Theme[] = ['dark', 'light'];
const FOLDER: Record<Theme, string> = { dark: 'night', light: 'day' };
const SIZES = [
  { label: '1440', width: 1440, height: 900, dock: false },
  { label: '1280-dock', width: 1280, height: 720, dock: true },
  { label: '390', width: 390, height: 844, dock: false },
] as const;

test.describe.configure({ mode: 'serial', timeout: 300_000 });

let backend: Backend;
let uiDir: string;
let poe: SnmpSwitch;
let rpc: Rpc;
const ids: Record<string, string> = {};

test.beforeAll(async ({ playwright }) => {
  test.setTimeout(300_000);
  uiDir = await mkdtemp(join(tmpdir(), 'nocturne-ui-'));
  await run('pnpm', ['exec', 'vite', 'build', '--outDir', uiDir, '--emptyOutDir'], {
    cwd: UI_DIR,
    timeout: 180_000,
  });
  backend = await startBackend({ uiDir });
  poe = await startSnmpSwitch({
    community: COMMUNITY,
    sysName: 'PoE-SW-05',
    sysDescr: 'ONV-H3108PLS-I Managed Industrial PoE Switch, firmware V1.0.4',
  });

  rpc = rpcFor(await playwright.request.newContext(), backend);
  const login = async (params: object) =>
    (await rpc<{ id: string }>('credentials.create', params)).id;
  const both = await login({
    name: 'Campus switches',
    username: 'netops',
    password: 'not-a-real-password',
    snmp_version: 'v2c',
    snmp_community: COMMUNITY,
  });
  const read = await login({ name: 'PoE read', snmp_version: 'v2c', snmp_community: COMMUNITY });
  const v3 = await login({ name: 'Core v3', snmp_version: 'v3', snmp_user: 'nocturne' });

  const device = async (name: string, params: object) => {
    ids[name] = (await rpc<{ id: string }>('devices.create', { name, ...params })).id;
  };
  const watched = { address: poe.address, transport: 'none' };
  const snmp = { snmp: true, snmp_port: poe.port, interval_s: 5 };
  await device('PoE-SW-05', { ...watched, monitor: { ...snmp, snmp_credential_id: read } });
  await device('annex-poe', { ...watched, monitor: snmp });
  await device('core-sw1', {
    address: '192.0.2.10',
    credential_id: both,
    monitor: { snmp: true, snmp_credential_id: v3 },
  });
  for (const block of ['c', 'd', 'e', 'f']) await device(`block-${block}-poe`, watched);
});

test.afterAll(async () => {
  await poe?.stop();
  await backend?.stop();
  if (uiDir) await rm(uiDir, { recursive: true, force: true });
});

const drawerOf = (page: Page) => page.getByRole('dialog');
const field = (within: Locator, name: string) => within.getByRole('textbox', { name, exact: true });

for (const theme of THEMES) {
  for (const { label, width, height, dock } of SIZES) {
    test.describe(`${FOLDER[theme]}, ${label}`, () => {
      const open = async (page: Page, route: string) => {
        await page.setViewportSize({ width, height });
        await openApp(page, route, { backend, theme, dock });
      };
      const shoot = async (page: Page, name: string) => {
        const directory = join(SHOTS, FOLDER[theme]);
        await mkdir(directory, { recursive: true });
        await settle(page);
        await page.screenshot({
          path: join(directory, `device-login-${name}-${label}.png`),
          animations: 'disabled',
        });
      };

      test('adding a device that is only monitored', async ({ page }) => {
        await open(page, '/devices');
        await page.getByRole('button', { name: 'Add device' }).first().click();
        const drawer = drawerOf(page);
        await drawer.getByRole('combobox', { name: 'Connection' }).selectOption('none');
        await field(drawer, 'Address').fill(poe.address);
        await drawer.getByText('What if it has no address?').click();
        await shoot(page, 'no-address');

        await drawer
          .getByRole('switch', { name: 'Interface counters and health over SNMP' })
          .check({ force: true });
        await drawer.getByRole('button', { name: 'New SNMP login…' }).click();
        await drawer.getByRole('group', { name: 'New SNMP login' }).scrollIntoViewIfNeeded();
        await shoot(page, 'new-login');
        await drawer.getByRole('combobox', { name: 'Version' }).selectOption('v3');
        await shoot(page, 'new-login-v3');
      });

      test('what a switch answers, and its page', async ({ page }) => {
        await open(page, `/devices/${ids['PoE-SW-05']}`);
        await page.getByRole('button', { name: 'Test', exact: true }).click();
        await page.getByText('SNMP answers: it calls itself').waitFor({ timeout: 30_000 });
        await shoot(page, 'answers');

        poe.setCommunity('somebody-changed-it');
        await page.getByRole('button', { name: 'Test', exact: true }).click();
        await page.getByText('SNMP does not answer').waitFor({ timeout: 60_000 });
        await shoot(page, 'silent');
        poe.setCommunity(COMMUNITY);
      });

      test('a device that cannot be read, where the link about it leads', async ({ page }) => {
        await open(page, `/devices/${ids['annex-poe']}`);
        await page.getByText('None it can be asked with').waitFor();
        await shoot(page, 'page-without-login');
        await page.getByRole('button', { name: 'Give it one…' }).click();
        await drawerOf(page).getByRole('combobox', { name: 'SNMP login' }).waitFor();
        await shoot(page, 'without-login');
      });

      test('a device with a command line and a login of its own for SNMP', async ({ page }) => {
        await open(page, `/devices/${ids['core-sw1']}?edit=monitoring`);
        const login = drawerOf(page).getByRole('combobox', { name: 'SNMP login' });
        await login.waitFor();
        await login.click();
        await shoot(page, 'choose-login');
      });

      test('many devices at once', async ({ page }) => {
        await open(page, '/devices');
        await page.getByRole('searchbox', { name: 'Search devices' }).fill('block-');
        await page.getByText('4 of 7').waitFor();
        await page.getByRole('checkbox', { name: 'Select all rows' }).click();
        await page.getByRole('button', { name: 'Edit…' }).click();
        const dialog = page.getByRole('dialog', { name: 'Edit 4 devices' });
        await dialog.getByRole('checkbox', { name: 'SNMP', exact: true }).check();
        await dialog.getByRole('status').scrollIntoViewIfNeeded();
        await shoot(page, 'many-without-login');
        await dialog.getByRole('checkbox', { name: 'SNMP login' }).check();
        await dialog.getByRole('button', { name: 'New…' }).click();
        await page.keyboard.type(COMMUNITY);
        await shoot(page, 'many-new-login');
      });
    });
  }
}
