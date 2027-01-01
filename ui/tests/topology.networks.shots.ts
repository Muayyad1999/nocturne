/**
 * `pnpm shots` — the Topology screen with more than one network on it, in both
 * themes and at three sizes: a real network, a lab with its names and its
 * addresses beside it, and a second lab whose name is as long as names get.
 *
 * What to look for: that nobody can take a simulated switch for a real one, in
 * the drawing, in a warning, in a path or in the port a host is found on; that
 * the labs stand beside the real network and are framed by name; and that with
 * a lab alone the page says nothing about networks at all.
 *
 * The real switches are consoles of the first lab, served on this machine and
 * added by hand (see "a lab beside the real network" in `topology.spec.ts`).
 */

import { execFile } from 'node:child_process';
import { mkdir, mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { expect, test, type Page } from '@playwright/test';
import { openApp, settle, type Theme } from './support/app';
import { startBackend, type Backend } from './support/backend';

const run = promisify(execFile);
const UI_DIR = resolve(fileURLToPath(new URL('..', import.meta.url)));
const SHOTS = resolve(fileURLToPath(new URL('./shots/topology-networks', import.meta.url)));
const THEME_FOLDER: Record<Theme, string> = { dark: 'night', light: 'day' };
const THEMES: readonly Theme[] = ['dark', 'light'];
const REAL = ['EDGE', 'DS1', 'DS2', 'AS1', 'AS2', 'AS3'];
/** A host that the real AS3 and the lab's have both heard. */
const HOST = '10.10.30.100';
const LONG = 'Twin of the main building, spring rebuild with the new distribution switches';

test.describe.configure({ mode: 'serial', timeout: 600_000 });

let uiDir: string;
let backend: Backend;

async function rpc<T>(method: string, params?: unknown): Promise<T> {
  const response = await fetch(`${backend.url}/api/rpc`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${backend.token}` },
    body: JSON.stringify({ method, params: params ?? null }),
  });
  const envelope = (await response.json()) as
    | { ok: true; result: T }
    | { ok: false; error: { code: string; message: string } };
  if (!envelope.ok) throw new Error(`${method}: ${envelope.error.code} — ${envelope.error.message}`);
  return envelope.result;
}

interface Row {
  id: string;
  name: string;
}

async function collectAll(): Promise<void> {
  const devices = await rpc<Row[]>('devices.list');
  const job = await rpc<{ job_id: string }>('collect.run', {
    device_ids: devices.map((device) => device.id),
  });
  for (let attempt = 0; attempt < 180; attempt += 1) {
    const { state } = await rpc<{ state: string }>('jobs.get', { id: job.job_id });
    if (state !== 'running') return;
    await new Promise((done) => setTimeout(done, 1_000));
  }
  throw new Error('the devices were not read in time');
}

async function buildLab(name: string): Promise<string> {
  const lab = await rpc<{ id: string }>('labs.create', { name, example: 'demo' });
  await rpc('labs.start', { id: lab.id });
  return lab.id;
}

test.beforeAll(async () => {
  test.setTimeout(900_000);
  uiDir = await mkdtemp(join(tmpdir(), 'nocturne-ui-'));
  await run('pnpm', ['exec', 'vite', 'build', '--outDir', uiDir, '--emptyOutDir'], {
    cwd: UI_DIR,
    timeout: 300_000,
  });
  backend = await startBackend({ uiDir });
  const campus = await buildLab('Campus');
  for (const name of REAL) {
    const served = await rpc<{ address: string }>('labs.expose', {
      lab_id: campus,
      node: name,
      protocol: 'telnet',
    });
    const [address, port] = served.address.split(':');
    await rpc('devices.create', {
      name,
      address,
      port: Number(port),
      transport: 'telnet',
      profile: 'cisco_ios',
      site: name === 'EDGE' ? 'Data centre' : 'Main building',
    });
  }
  await collectAll();
});

test.afterAll(async () => {
  await backend?.stop();
  if (uiDir) await rm(uiDir, { recursive: true, force: true });
});

async function shoot(page: Page, theme: Theme, name: string): Promise<void> {
  const directory = join(SHOTS, THEME_FOLDER[theme]);
  await mkdir(directory, { recursive: true });
  await settle(page);
  await page.screenshot({ path: join(directory, `${name}.png`), animations: 'disabled' });
}

function node(page: Page, name: string) {
  return page.getByRole('button', { name: new RegExp(`^${name},`) });
}

async function openTopology(page: Page, theme: Theme): Promise<void> {
  await openApp(page, '/topology', { theme, backend });
  await expect(node(page, 'Campus/DS1')).toBeVisible({ timeout: 60_000 });
}

async function find(page: Page, what: string): Promise<void> {
  await page
    .getByRole('searchbox', { name: 'Search for a device, an IP or a MAC address' })
    .fill(what);
  await page.keyboard.press('Enter');
}

async function trace(page: Page, from: string, to: string): Promise<void> {
  await page.getByRole('tab', { name: 'Path' }).click();
  await page.getByLabel('From', { exact: true }).fill(from);
  await page.getByLabel('To', { exact: true }).fill(to);
  await page.getByRole('button', { name: 'Trace', exact: true }).click();
}

for (const theme of THEMES) {
  test(`a real network and the lab with its names — ${theme}`, async ({ page }) => {
    await openTopology(page, theme);
    await shoot(page, theme, 'both');

    // The real switch and the lab's of the same name: one after the other.
    await node(page, 'DS1').click();
    await shoot(page, theme, 'both-real-switch');
    await node(page, 'Campus/DS1').click();
    await shoot(page, theme, 'both-lab-switch');

    const band = page.getByRole('region', { name: 'What this drawing cannot tell you' });
    if ((await band.getByRole('button', { name: /cannot tell you/ }).count()) > 0) {
      await band.getByRole('button', { name: /cannot tell you/ }).click();
      await shoot(page, theme, 'both-warnings');
      await band.getByRole('button', { name: /cannot tell you/ }).click();
    }

    const host = page.getByRole('region', { name: 'Find a host' });
    await find(page, HOST);
    await expect(host.getByText('The lab Campus has this address too.')).toBeVisible({
      timeout: 30_000,
    });
    await shoot(page, theme, 'host-real');
    // With the keyboard here and with the mouse below: only the first of the
    // two pictures has a ring around the sentence the focus goes on to.
    await host.getByRole('button', { name: 'Look there, in the lab Campus' }).press('Enter');
    await expect(host.getByText('This is about the lab Campus.')).toBeFocused();
    await shoot(page, theme, 'host-lab');

    const path = page.getByRole('region', { name: 'Trace a path' });
    await trace(page, 'DS2', HOST);
    await expect(path.getByText('The lab Campus has both ends too.')).toBeVisible({
      timeout: 30_000,
    });
    await shoot(page, theme, 'path-real');
    await path.getByRole('button', { name: 'Look there, in the lab Campus' }).click();
    await expect(path.getByText('This is about the lab Campus.')).toBeVisible();
    await shoot(page, theme, 'path-lab');

    for (const [width, height] of [
      [1280, 720],
      [900, 700],
    ] as const) {
      await page.setViewportSize({ width, height });
      await page.getByRole('button', { name: 'Fit to view' }).click();
      await shoot(page, theme, `path-lab-${width}`);
    }
    await page.setViewportSize({ width: 1440, height: 900 });

    await page.getByRole('combobox', { name: 'Layer' }).selectOption('l3');
    await expect(page.locator('g[data-confidence="inferred"]').first()).toBeVisible({
      timeout: 30_000,
    });
    await shoot(page, theme, 'both-layer3');
    await page.getByRole('combobox', { name: 'Layer' }).selectOption('physical');

    await page.getByRole('button', { name: 'Export this drawing' }).click();
    const dialog = page.getByRole('dialog', { name: 'Export this drawing' });
    await expect(dialog.getByText(/<svg xmlns=/).first()).toBeVisible({ timeout: 30_000 });
    await shoot(page, theme, 'both-export');
    await page.keyboard.press('Escape');

    // The lab by itself, with a switch put somewhere and the rest arranged
    // around it; then the whole map again, where the two still stand apart.
    await page.getByRole('combobox', { name: 'Site' }).selectOption('Lab: Campus');
    await expect(node(page, 'DS1')).toHaveCount(0);
    await shoot(page, theme, 'lab-alone');
    const at = await node(page, 'Campus/AS3').boundingBox();
    if (!at) throw new Error('the switch is not on the page');
    await page.mouse.move(at.x + at.width / 2, at.y + at.height / 2);
    await page.mouse.down();
    await page.mouse.move(at.x + at.width / 2 + 40, at.y + at.height / 2 + 60, { steps: 8 });
    await page.mouse.up();
    await shoot(page, theme, 'lab-alone-dragged');
    await page.getByRole('button', { name: 'Arrange the nodes' }).click();
    await page.getByRole('menuitem', { name: 'Layered' }).click();
    await expect(page.getByText(/Arranged \d+ nodes/)).toBeVisible({ timeout: 20_000 });
    await shoot(page, theme, 'lab-alone-arranged');
    await openTopology(page, theme);
    await shoot(page, theme, 'both-after-the-lab-was-arranged');
  });
}

test.describe('and a second lab', () => {
  test.beforeAll(async () => {
    test.setTimeout(600_000);
    const twin = await buildLab(LONG);
    await collectAll();
    // One of its devices goes out of the inventory: its neighbours still
    // report it, so it is something only this lab has seen.
    const devices = await rpc<(Row & { lab?: { lab_id: string; node: string } })[]>('devices.list');
    const gone = devices.find((device) => device.lab?.lab_id === twin && device.lab.node === 'AS3');
    if (gone) await rpc('devices.delete', { ids: [gone.id] });
  });

  for (const theme of THEMES) {
    test(`three networks, one with a long name — ${theme}`, async ({ page }) => {
      await openTopology(page, theme);
      await shoot(page, theme, 'three');

      // Something only a lab has seen: no "Add as a device…" here.
      const seen = page.locator('g[data-unmanaged][data-lab]').first();
      if ((await seen.count()) > 0) {
        await seen.click({ force: true });
        await shoot(page, theme, 'three-lab-neighbour');
      }

      const host = page.getByRole('region', { name: 'Find a host' });
      await find(page, HOST);
      await expect(host.getByText('The lab Campus has this address too.')).toBeVisible({
        timeout: 30_000,
      });
      await shoot(page, theme, 'three-host');

      for (const [width, height] of [
        [1280, 720],
        [900, 700],
      ] as const) {
        await page.setViewportSize({ width, height });
        await page.getByRole('button', { name: 'Fit to view' }).click();
        await shoot(page, theme, `three-host-${width}`);
      }
      await page.setViewportSize({ width: 1440, height: 900 });
    });
  }
});
