/**
 * `pnpm shots` — the Discovery screen, photographed in both themes.
 *
 * The state is real and built the way `discovery.spec.ts` builds it: the
 * consoles of a simulated lab served over SSH and Telnet on loopback
 * addresses (`labs.expose`), swept on exactly their ports, so the finds are
 * real answers; one of them added to the inventory and one ignored, so the
 * table shows all three standings; a crawl from a simulated router whose
 * neighbours are already managed, so it probes nothing; and a sweep slowed
 * down enough to be photographed while it runs.
 *
 * Sizes: 1440×900, and 1280×720 with the assistant dock open — 900px of
 * content is the narrowest the screens are made for.
 */

import { execFile } from 'node:child_process';
import { mkdir, mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { expect, test, type Page } from '@playwright/test';
import type { Job } from '../src/api/types/core';
import type { Scan, StartedScan } from '../src/api/types/discovery';
import { openApp, settle, type Theme } from './support/app';
import { startBackend, type Backend } from './support/backend';

const run = promisify(execFile);
const UI_DIR = resolve(fileURLToPath(new URL('..', import.meta.url)));
const SHOTS = resolve(fileURLToPath(new URL('./shots/discovery', import.meta.url)));
const THEME_FOLDER: Record<Theme, string> = { dark: 'night', light: 'day' };
const THEMES: readonly Theme[] = ['dark', 'light'];

test.describe.configure({ mode: 'serial', timeout: 900_000 });

const BLOCK = '127.212.0.0/29';
const CONSOLES = ['127.212.0.2', '127.212.0.3', '127.212.0.4'] as const;
const CREDENTIAL = 'Lab read-only community';

let backend: Backend;
let uiDir: string;
let ports: number[] = [];
let routerId = '';
let sweepId = '';
let crawlId = '';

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

async function waitForJob(id: string): Promise<Job> {
  for (let attempt = 0; attempt < 180; attempt += 1) {
    const job = await rpc<Job>('jobs.get', { id });
    if (job.state !== 'running') return job;
    await new Promise((done) => setTimeout(done, 1_000));
  }
  throw new Error(`job ${id} did not finish`);
}

async function shoot(page: Page, theme: Theme, name: string): Promise<void> {
  const directory = join(SHOTS, THEME_FOLDER[theme]);
  await mkdir(directory, { recursive: true });
  await settle(page);
  await page.screenshot({ path: join(directory, `${name}.png`), animations: 'disabled' });
}

/** Everything but the welcome: the consoles, a credential, the triangle, and two finished scans. */
async function seed(): Promise<void> {
  const consoles = await rpc<{ id: string }>('labs.create', { example: 'basic_switching' });
  await rpc('labs.start', { id: consoles.id });
  ports = [];
  for (const [index, [node, protocol]] of ([
    ['SW1', 'ssh'],
    ['PC1', 'telnet'],
    ['PC2', 'ssh'],
  ] as const).entries()) {
    const exposed = await rpc<{ address: string }>('labs.expose', {
      lab_id: consoles.id,
      node,
      protocol,
      bind: CONSOLES[index],
    });
    ports.push(Number(exposed.address.split(':').at(-1)));
  }
  await rpc('credentials.create', { name: CREDENTIAL, snmp_version: 'v2c', snmp_community: 'not-a-real-community' });

  const triangle = await rpc<{ id: string; devices: Record<string, string> }>('labs.create', {
    example: 'ospf_triangle',
  });
  await rpc('labs.start', { id: triangle.id });
  routerId = triangle.devices.R1 ?? '';
  const collected = await rpc<{ job_id: string }>('collect.run', {
    device_ids: Object.values(triangle.devices),
    kinds: ['interfaces', 'neighbors'],
  });
  await waitForJob(collected.job_id);

  const sweep = await rpc<StartedScan>('discovery.scan', {
    targets: BLOCK,
    icmp: false,
    ports: ports.join(','),
    note: 'lab consoles on loopback',
  });
  await waitForJob(sweep.job_id);
  sweepId = sweep.scan_id;
  await rpc('discovery.add', {
    scan_id: sweepId,
    addresses: [CONSOLES[0]],
    defaults: { site: 'HQ', role: 'access' },
  });
  await rpc('discovery.ignore', { addresses: [CONSOLES[2]], note: 'a lab console, not a device' });

  const crawl = await rpc<StartedScan>('discovery.crawl', {
    seed_device_ids: [routerId],
    depth: 1,
    use_arp: false,
    note: 'neighbours of R1',
  });
  await waitForJob(crawl.job_id);
  crawlId = crawl.scan_id;
}

test.beforeAll(async () => {
  test.setTimeout(900_000);
  uiDir = await mkdtemp(join(tmpdir(), 'nocturne-ui-'));
  await run('pnpm', ['exec', 'vite', 'build', '--outDir', uiDir, '--emptyOutDir'], {
    cwd: UI_DIR,
    timeout: 300_000,
  });
  backend = await startBackend({ uiDir });
});

test.afterAll(async () => {
  await backend?.stop();
  if (uiDir) await rm(uiDir, { recursive: true, force: true });
});

test('discovery — before the first scan', async ({ page }) => {
  for (const theme of THEMES) {
    await openApp(page, '/discovery', { backend, theme });
    await expect(page.getByRole('heading', { name: 'Find what is on your network' })).toBeVisible();
    await shoot(page, theme, 'welcome');
  }
});

test('discovery — scans and their finds', async ({ page }) => {
  await seed();
  for (const theme of THEMES) {
    await openApp(page, `/discovery/${sweepId}`, { backend, theme });
    await expect(page.getByRole('table', { name: 'Finds' }).locator(`tr[data-row="${CONSOLES[1]}"]`)).toBeVisible();
    await shoot(page, theme, 'sweep');

    await page
      .getByRole('table', { name: 'Finds' })
      .locator(`tr[data-row="${CONSOLES[1]}"]`)
      .getByRole('checkbox', { name: 'Select row' })
      .check();
    await shoot(page, theme, 'sweep-selected');

    await page.getByRole('region', { name: 'Actions for the selected finds' }).getByRole('button', { name: 'Add 1…' }).click();
    const add = page.getByRole('dialog', { name: 'Add 1 find to the inventory' });
    await add.getByLabel('Site').fill('HQ');
    await expect(add).toContainText('1 device will be added');
    // The preview catches up with what was typed before the button is offered.
    await expect(add.getByRole('button', { name: 'Add 1 device' })).toBeEnabled();
    await shoot(page, theme, 'add-preview');
    await add.getByRole('button', { name: 'Cancel' }).click();

    await page.getByRole('table', { name: 'Finds' }).locator(`tr[data-row="${CONSOLES[1]}"]`).dblclick();
    await expect(page.getByRole('dialog', { name: CONSOLES[1] })).toBeVisible();
    await shoot(page, theme, 'find');
    await page.keyboard.press('Escape');

    await page.getByRole('banner').getByRole('button', { name: 'New scan', exact: true }).click();
    const drawer = page.getByRole('dialog', { name: 'New scan' });
    await expect(drawer.getByRole('group', { name: 'SNMP credentials to try' })).toContainText(CREDENTIAL);
    await shoot(page, theme, 'new-sweep');
    await drawer.getByText('Crawl from devices', { exact: true }).click();
    await expect(drawer.getByRole('radio', { name: /Crawl from devices/ })).toBeChecked();
    await drawer
      .getByRole('table', { name: 'Devices to start from' })
      .locator(`tr[data-row="${routerId}"]`)
      .getByRole('checkbox', { name: 'Select row' })
      .check();
    await shoot(page, theme, 'new-crawl');
    await page.keyboard.press('Escape');

    await openApp(page, `/discovery/${crawlId}`, { backend, theme });
    await expect(page.getByRole('region', { name: 'OSPF triangle/R1' })).toContainText('Not probed');
    await shoot(page, theme, 'crawl');

    await openApp(page, '/discovery?tab=ignored', { backend, theme });
    await expect(page.getByRole('table', { name: 'Ignored addresses' })).toContainText(CONSOLES[2]);
    await shoot(page, theme, 'ignore-list');

    await page.setViewportSize({ width: 1280, height: 720 });
    await openApp(page, `/discovery/${sweepId}`, { backend, theme, dock: true });
    await expect(page.getByRole('table', { name: 'Finds' }).locator(`tr[data-row="${CONSOLES[1]}"]`)).toBeVisible();
    await shoot(page, theme, 'sweep-1280-dock');
    await page.setViewportSize({ width: 1440, height: 900 });
  }
});

test('discovery — a scan while it runs', async ({ page }) => {
  for (const theme of THEMES) {
    // Fourteen quiet addresses at three probes a second: long enough to photograph.
    const slow = await rpc<StartedScan>('discovery.scan', {
      targets: '127.212.1.0/28',
      icmp: false,
      ports: ports.join(','),
      rate: 3,
      note: 'slowed down to be seen running',
    });
    await openApp(page, `/discovery/${slow.scan_id}`, { backend, theme });
    const view = page.getByRole('region', { name: '127.212.1.0/28' });
    await expect(view.getByRole('progressbar', { name: 'Scan progress' })).toBeVisible();
    await shoot(page, theme, 'running');
    await rpc('jobs.cancel', { id: slow.job_id });
    await expect(view.getByText('Stopped', { exact: true })).toBeVisible({ timeout: 30_000 });
    const scans = await rpc<Scan[]>('discovery.scans', {});
    // Keep the list as the other pictures had it.
    await rpc('discovery.scan_delete', { scan_ids: scans.filter((scan) => scan.id === slow.scan_id).map((scan) => scan.id) });
  }
});
