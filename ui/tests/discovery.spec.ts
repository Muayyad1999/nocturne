/**
 * The Discovery screen, against a real engine and real network services.
 *
 * Nothing here is mocked, and nothing is sent beyond this machine. A
 * `nocturne-server` runs on a fresh data directory with the production
 * bundle, and what the sweeps find are real listeners on loopback:
 *
 * * **What is swept, and why it is real.** `labs.expose` serves the console
 *   of a simulated lab device over a real SSH or Telnet server, bound to an
 *   address of its choosing — any 127/8 address works on Linux, where the
 *   whole block is the loopback interface. Three consoles are put on
 *   127.211.0.2 (SSH), .3 (Telnet) and .4 (SSH), on ports the system picks.
 *   Sweeping 127.211.0.0/29 on exactly those ports is then a real sweep: real
 *   TCP connections, real banners (`SSH-2.0-Nocturne_…`), real silence from
 *   the three addresses nothing listens on. It is the same technique the
 *   engine's own tests use (`crates/nocturne-discovery/src/tests/live.rs`:
 *   listeners and an SNMP agent on loopback).
 * * **Why echo requests are off.** Every address of 127/8 answers an echo
 *   request, so with them on all six addresses of the block are finds —
 *   true, and beside the point of these tests.
 * * **The crawl** reads the neighbour table of a simulated router through the
 *   real collectors. Its neighbours are already in the inventory (their
 *   interfaces are collected first, and the test checks that before it
 *   crawls), so the engine probes none of them: the lab's addresses exist
 *   only inside the simulation, and nothing is sent to them on the real
 *   network.
 *
 * Every test asserts the browser console stayed clean, and the figures it
 * checks on screen are compared with what the engine itself answered.
 */

import { execFile } from 'node:child_process';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { expect, test, type Locator, type Page } from '@playwright/test';
import type { DeviceRow, Job } from '../src/api/types/core';
import type { Ignored, Scan, ScanGetResult } from '../src/api/types/discovery';
import { openApp, watchConsole } from './support/app';
import { startBackend, type Backend } from './support/backend';

const run = promisify(execFile);
const UI_DIR = resolve(fileURLToPath(new URL('..', import.meta.url)));

test.describe.configure({ mode: 'serial', timeout: 300_000 });

/** The block the consoles are exposed in, and the addresses that answer. */
const BLOCK = '127.211.0.0/29';
const SSH_CONSOLE = '127.211.0.2';
const TELNET_CONSOLE = '127.211.0.3';
const OTHER_CONSOLE = '127.211.0.4';
/** A block where nothing listens, for a scan that must still be running when it is stopped. */
const QUIET_BLOCK = '127.211.1.0/28';
const CREDENTIAL = 'Lab read-only community';
/** The community the credential holds. The screen must never show it. */
const COMMUNITY = 'not-a-real-community-7f3a';

let backend: Backend;
let uiDir: string;
/** The ports `labs.expose` was given by the system, in the order of the three consoles. */
let ports: number[] = [];
let routerId = '';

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

async function seed(): Promise<void> {
  // Three consoles of a running lab, each on its own loopback address.
  const consoles = await rpc<{ id: string }>('labs.create', { example: 'basic_switching' });
  await rpc('labs.start', { id: consoles.id });
  ports = [];
  for (const [node, protocol, bind] of [
    ['SW1', 'ssh', SSH_CONSOLE],
    ['PC1', 'telnet', TELNET_CONSOLE],
    ['PC2', 'ssh', OTHER_CONSOLE],
  ] as const) {
    const exposed = await rpc<{ address: string }>('labs.expose', { lab_id: consoles.id, node, protocol, bind });
    const port = Number(exposed.address.split(':').at(-1));
    if (!exposed.address.startsWith(`${bind}:`) || !Number.isInteger(port)) {
      throw new Error(`labs.expose answered ${exposed.address} for ${bind}`);
    }
    ports.push(port);
  }

  await rpc('credentials.create', { name: CREDENTIAL, snmp_version: 'v2c', snmp_community: COMMUNITY });

  // A router whose neighbours are collected, so a crawl from it reaches only
  // devices already managed — which the engine does not probe.
  const triangle = await rpc<{ id: string; devices: Record<string, string> }>('labs.create', {
    example: 'ospf_triangle',
  });
  await rpc('labs.start', { id: triangle.id });
  routerId = triangle.devices.R1 ?? '';
  const started = await rpc<{ job_id: string }>('collect.run', {
    device_ids: Object.values(triangle.devices),
    kinds: ['interfaces', 'neighbors'],
  });
  const job = await waitForJob(started.job_id);
  if (job.state !== 'succeeded') throw new Error(`collecting the triangle ended ${job.state}: ${job.error}`);
}

test.beforeAll(async () => {
  test.setTimeout(900_000);
  // Built outside `ui/dist`: the server crate embeds that directory, so
  // writing to it would make cargo rebuild the whole binary first.
  uiDir = await mkdtemp(join(tmpdir(), 'nocturne-ui-'));
  await run('pnpm', ['exec', 'vite', 'build', '--outDir', uiDir, '--emptyOutDir'], {
    cwd: UI_DIR,
    timeout: 300_000,
  });
  backend = await startBackend({ uiDir });
  await seed();
});

test.afterAll(async () => {
  await backend?.stop();
  if (uiDir) await rm(uiDir, { recursive: true, force: true });
});

// ------------------------------------------------------------------ helpers

function scanRegion(page: Page, targets: string): Locator {
  return page.getByRole('region', { name: targets });
}

function finds(page: Page): Locator {
  return page.getByRole('table', { name: 'Finds' });
}

function row(page: Page, address: string): Locator {
  return finds(page).locator(`tr[data-row="${address}"]`);
}

async function newScan(page: Page): Promise<Locator> {
  // The page header's: an empty scan offers the same action in its own words.
  await page.getByRole('banner').getByRole('button', { name: 'New scan', exact: true }).click();
  const drawer = page.getByRole('dialog', { name: 'New scan' });
  await expect(drawer).toBeVisible();
  return drawer;
}

async function scansKept(): Promise<Scan[]> {
  return rpc<Scan[]>('discovery.scans', { limit: 200 });
}

// -------------------------------------------------------------------- tests

test('a sweep finds the lab consoles on loopback, and only what is chosen is added or ignored', async ({ page }) => {
  const console = watchConsole(page);
  await openApp(page, '/discovery', { backend });

  // The first visit says what discovery does before anything is scanned.
  await expect(page.getByRole('heading', { name: 'Find what is on your network' })).toBeVisible();
  await page.getByRole('button', { name: 'Sweep a range' }).click();
  const drawer = page.getByRole('dialog', { name: 'New scan' });

  await drawer.getByLabel('Targets').fill(BLOCK);
  await drawer.getByRole('checkbox', { name: 'Send echo requests (ping)' }).uncheck();
  // The field shows the settings' ports until it is changed.
  await expect(drawer.getByLabel('TCP ports')).toHaveValue('22,23,80,443,161,8291');
  await drawer.getByLabel('TCP ports').fill(ports.join(','));
  // The SNMP credential is offered by name and version; its community never appears.
  const offered = drawer.getByRole('group', { name: 'SNMP credentials to try' });
  await expect(offered).toContainText(`${CREDENTIAL} · SNMPv2c`);
  await offered.getByRole('checkbox', { name: new RegExp(CREDENTIAL) }).check();
  await drawer.getByLabel('Note').fill('lab consoles');
  await drawer.getByRole('button', { name: 'Start the sweep' }).click();

  await expect(drawer).toBeHidden();
  const view = scanRegion(page, BLOCK);
  await expect(view.getByText('Finished', { exact: true })).toBeVisible({ timeout: 60_000 });
  const scanId = page.url().split('/discovery/')[1] ?? '';
  expect(scanId).not.toBe('');

  // What the table shows is what the engine found: the three consoles, nothing else.
  const answer = await rpc<ScanGetResult>('discovery.scan_get', { scan_id: scanId });
  expect(answer.hosts.map((host) => host.address)).toEqual([SSH_CONSOLE, TELNET_CONSOLE, OTHER_CONSOLE]);
  await expect(finds(page).locator('tbody tr[data-row]')).toHaveCount(answer.hosts.length);
  for (const host of answer.hosts) {
    const line = row(page, host.address);
    await expect(line).toContainText('New');
    // No profile matched a console: the screen says so rather than guessing from the port.
    expect(host.profile).toBeNull();
    await expect(line).toContainText('Unknown device');
    await expect(line).toContainText(String(host.open_ports[0]?.port));
  }
  // The counters are the scan's own, as recorded when it ended.
  await expect(view).toContainText(`Answered${answer.scan.found}`);
  await expect(view).toContainText(`Planned${answer.scan.planned}`);
  await expect(page.locator('body')).not.toContainText(COMMUNITY);

  // A find opens with what it said, as text: the Telnet console's banner.
  await row(page, TELNET_CONSOLE).dblclick();
  const detail = page.getByRole('dialog', { name: TELNET_CONSOLE });
  await expect(detail).toContainText('Unknown device.');
  const telnet = answer.hosts.find((host) => host.address === TELNET_CONSOLE);
  await expect(detail).toContainText(telnet?.open_ports[0]?.banner ?? '(no banner recorded)');
  await expect(detail).toContainText('No SNMP agent answered');
  await detail.getByRole('button', { name: 'Close' }).first().click();

  // Add one: the preview says exactly what will be created, with what was chosen.
  await row(page, SSH_CONSOLE).getByRole('checkbox', { name: 'Select row' }).check();
  const bulk = page.getByRole('region', { name: 'Actions for the selected finds' });
  await bulk.getByRole('button', { name: 'Add 1…' }).click();
  const add = page.getByRole('dialog', { name: 'Add 1 find to the inventory' });
  await add.getByLabel('Site').fill('HQ');
  await add.getByLabel('Role').fill('access');
  const preview = add.getByRole('table', { name: 'What would be created' });
  await expect(preview.locator(`tr[data-row="${SSH_CONSOLE}"]`)).toContainText('Will be added');
  await expect(add).toContainText('1 device will be added');
  await add.getByRole('button', { name: 'Add 1 device' }).click();
  const added = page.getByRole('dialog', { name: 'Added 1 device' });
  await expect(added.getByRole('link', { name: SSH_CONSOLE })).toBeVisible();
  await added.getByRole('button', { name: 'Close' }).first().click();
  await expect(row(page, SSH_CONSOLE)).toContainText('In the inventory');

  // Ignore another, with a note.
  await row(page, OTHER_CONSOLE).getByRole('checkbox', { name: 'Select row' }).check();
  await page.getByRole('region', { name: 'Actions for the selected finds' }).getByRole('button', { name: 'Ignore 1…' }).click();
  const ignore = page.getByRole('dialog', { name: 'Ignore 1 address?' });
  await expect(ignore).toContainText(OTHER_CONSOLE);
  await ignore.getByLabel('Note').fill('a lab console, not a device');
  await ignore.getByRole('button', { name: 'Ignore 1 address' }).click();
  await expect(ignore).toBeHidden();
  await expect(row(page, OTHER_CONSOLE)).toContainText('Ignored');
  await expect(row(page, TELNET_CONSOLE)).toContainText('New');

  // The engine agrees: one device, with what was chosen; one ignored address; nothing else moved.
  const devices = await rpc<DeviceRow[]>('devices.list');
  const fromScan = devices.filter((device) => device.address.startsWith('127.211.'));
  expect(fromScan).toHaveLength(1);
  expect(fromScan[0]).toMatchObject({ address: SSH_CONSOLE, site: 'HQ', role: 'access', transport: 'none' });
  expect(fromScan[0]?.lab ?? null).toBeNull();
  expect(fromScan[0]?.notes).toContain('Added by discovery.');
  const ignored = await rpc<Ignored[]>('discovery.ignored');
  expect(ignored).toEqual([expect.objectContaining({ address: OTHER_CONSOLE, note: 'a lab console, not a device' })]);

  // The ignore list shows it.
  await page.getByRole('tab', { name: /Ignore list/ }).click();
  const list = page.getByRole('table', { name: 'Ignored addresses' });
  await expect(list.locator(`tr[data-row="${OTHER_CONSOLE}"]`)).toContainText('a lab console, not a device');

  expect(console.messages).toEqual([]);
});

test('an ignored address can be given back, and is new again', async ({ page }) => {
  const console = watchConsole(page);
  await openApp(page, '/discovery?tab=ignored', { backend });

  const list = page.getByRole('table', { name: 'Ignored addresses' });
  await list.locator(`tr[data-row="${OTHER_CONSOLE}"]`).getByRole('checkbox', { name: 'Select row' }).check();
  await page.getByRole('button', { name: 'Stop ignoring 1 address' }).click();
  await expect(list.locator(`tr[data-row="${OTHER_CONSOLE}"]`)).toHaveCount(0);
  await expect(page.getByText('Nothing is ignored').first()).toBeVisible();
  expect(await rpc<Ignored[]>('discovery.ignored')).toEqual([]);

  await page.getByRole('tab', { name: 'Scans' }).click();
  await expect(row(page, OTHER_CONSOLE)).toContainText('New');

  expect(console.messages).toEqual([]);
});

test('a scan that is running shows its progress, and stops when asked', async ({ page }) => {
  const console = watchConsole(page);
  await openApp(page, '/discovery', { backend });

  const drawer = await newScan(page);
  await drawer.getByLabel('Targets').fill(QUIET_BLOCK);
  await drawer.getByRole('checkbox', { name: 'Send echo requests (ping)' }).uncheck();
  await drawer.getByLabel('TCP ports').fill(ports.join(','));
  // Three probes a second over fourteen addresses and three ports: long enough to be seen running.
  await drawer.getByRole('button', { name: 'More' }).click();
  await drawer.getByLabel('Probes per second').fill('3');
  await drawer.getByRole('button', { name: 'Start the sweep' }).click();

  const view = scanRegion(page, QUIET_BLOCK);
  await expect(view.getByText('Running', { exact: true })).toBeVisible({ timeout: 30_000 });
  await expect(view.getByRole('progressbar', { name: 'Scan progress' })).toBeVisible();
  await expect(view).toContainText('of 14 addresses probed');
  await expect(view.getByRole('table', { name: 'Finds' })).toContainText('Nothing has answered yet');

  await view.getByRole('button', { name: 'Stop' }).click();
  await expect(view.getByText('Stopped', { exact: true })).toBeVisible({ timeout: 30_000 });
  await expect(view).toContainText('Stopped by request');

  const scan = (await scansKept()).find((entry) => entry.targets === QUIET_BLOCK);
  expect(scan?.state).toBe('cancelled');
  expect((await rpc<Job>('jobs.get', { id: scan?.job_id })).state).toBe('cancelled');

  expect(console.messages).toEqual([]);
});

test('a scan the engine refuses says why, and nothing is scanned', async ({ page }) => {
  const console = watchConsole(page);
  const before = (await scansKept()).length;
  await openApp(page, '/discovery', { backend });

  const drawer = await newScan(page);
  await drawer.getByLabel('Targets').fill('8.8.8.0/30');
  await drawer.getByRole('button', { name: 'Start the sweep' }).click();
  await expect(drawer.getByRole('alert')).toContainText('Nothing was sent.');
  await expect(drawer.getByRole('alert')).toContainText('which is a public address');
  await expect(drawer).toBeVisible();
  expect((await scansKept()).length).toBe(before);

  // A form that cannot work is refused before it is sent at all.
  await drawer.getByLabel('Targets').fill(QUIET_BLOCK);
  await drawer.getByRole('checkbox', { name: 'Send echo requests (ping)' }).uncheck();
  await drawer.getByLabel('TCP ports').fill('');
  await drawer.getByRole('button', { name: 'Start the sweep' }).click();
  await expect(drawer).toContainText('With no ports and no echo requests, nothing could answer.');
  expect((await scansKept()).length).toBe(before);

  expect(console.messages).toEqual([]);
});

test('a crawl reads a router’s neighbours and probes nothing it already manages', async ({ page }) => {
  const console = watchConsole(page);
  // The neighbours' addresses are on record before the crawl, or the engine
  // would probe them — and they exist only inside the simulation.
  const neighbours: string[] = [];
  for (const name of ['R2', 'R3']) {
    const device = (await rpc<DeviceRow[]>('devices.list')).find((entry) => entry.name === `OSPF triangle/${name}`);
    const stored = await rpc<{ rows: { ipv4: string[] }[] } | null>('collect.get', { id: device?.id, kind: 'interfaces' });
    const loopback = stored?.rows.flatMap((entry) => entry.ipv4).find((cidr) => cidr.endsWith('/32'));
    expect(loopback, `${name}'s interfaces must be collected first`).toBeTruthy();
    neighbours.push(loopback?.split('/')[0] ?? '');
  }

  await openApp(page, '/discovery', { backend });
  const drawer = await newScan(page);
  await drawer.getByText('Crawl from devices', { exact: true }).click();
  await expect(drawer.getByRole('radio', { name: /Crawl from devices/ })).toBeChecked();
  await drawer.getByRole('searchbox', { name: 'Find devices to start from' }).fill('triangle/R1');
  const seeds = drawer.getByRole('table', { name: 'Devices to start from' });
  await seeds.locator(`tr[data-row="${routerId}"]`).getByRole('checkbox', { name: 'Select row' }).check();
  // A lab seed is labelled, and the drawer says what that means.
  await expect(seeds.locator(`tr[data-row="${routerId}"]`)).toContainText('LAB');
  await expect(drawer).toContainText('Their neighbours have simulated addresses');
  await drawer.getByLabel('Depth').selectOption('1');
  await drawer.getByRole('checkbox', { name: /Also read ARP tables/ }).uncheck();
  await drawer.getByRole('button', { name: 'Start the crawl' }).click();

  const view = scanRegion(page, 'OSPF triangle/R1');
  await expect(view.getByText('Finished', { exact: true })).toBeVisible({ timeout: 120_000 });
  const scanId = page.url().split('/discovery/')[1] ?? '';
  const answer = await rpc<ScanGetResult>('discovery.scan_get', { scan_id: scanId });
  expect(answer.scan.probes_sent).toBe(0);
  expect(answer.hosts.map((host) => host.address).sort()).toEqual([...neighbours].sort());
  await expect(view).toContainText('Probes sent0');

  for (const host of answer.hosts) {
    const line = row(page, host.address);
    await expect(line).toContainText('In the inventory');
    // Not "No answer", and not "Unknown device": nothing was sent to it.
    await expect(line).toContainText('Not probed');
    await expect(line).toContainText('Not identified');
    await expect(line).toContainText(`OSPF triangle/R1 · ${host.told_by?.protocol}`);
  }

  expect(console.messages).toEqual([]);
});

test('earlier scans can be opened, and deleted after a question', async ({ page }) => {
  const console = watchConsole(page);
  await openApp(page, '/discovery', { backend });

  const kept = page.getByRole('list', { name: 'Scans kept' });
  const sweep = (await scansKept()).find((scan) => scan.targets === BLOCK);
  expect(sweep).toBeTruthy();
  await kept.getByRole('link', { name: new RegExp(`Sweep of ${BLOCK.replace(/[./]/g, '\\$&')}`) }).click();
  await expect(scanRegion(page, BLOCK)).toBeVisible();
  expect(page.url()).toContain(`/discovery/${sweep?.id}`);

  const quiet = (await scansKept()).find((scan) => scan.targets === QUIET_BLOCK);
  // The delete button shows on hover and on focus, as a person meets it.
  const quietItem = kept.getByRole('listitem').filter({ hasText: QUIET_BLOCK });
  await quietItem.hover();
  await quietItem.getByRole('button', { name: `Delete the sweep of ${QUIET_BLOCK}` }).click();
  const question = page.getByRole('dialog', { name: `Delete the sweep of ${QUIET_BLOCK}?` });
  await expect(question).toContainText('Devices added from it stay in the inventory');
  await question.getByRole('button', { name: 'Delete the scan' }).click();
  await expect(kept.getByRole('link', { name: new RegExp(QUIET_BLOCK.replace(/[./]/g, '\\$&')) })).toHaveCount(0);
  expect((await scansKept()).some((scan) => scan.id === quiet?.id)).toBe(false);

  expect(console.messages).toEqual([]);
});

test('the Devices toolbar opens discovery', async ({ page }) => {
  const console = watchConsole(page);
  await openApp(page, '/devices', { backend });
  await page.getByRole('button', { name: 'Discover' }).click();
  await expect(page.getByRole('heading', { level: 1, name: 'Discovery' })).toBeVisible();
  expect(page.url()).toContain('#/discovery');
  expect(console.messages).toEqual([]);
});

test('an empty inventory offers discovery as its third door', async ({ page }) => {
  const console = watchConsole(page);
  const empty = await startBackend({ uiDir });
  try {
    await openApp(page, '/', { backend: empty });
    await expect(page.getByRole('heading', { name: 'Nothing is in the inventory yet' })).toBeVisible();
    await expect(page.getByRole('heading', { name: 'Discover my network' })).toBeVisible();
    await page.getByRole('link', { name: 'Go to Discovery' }).click();
    await expect(page.getByRole('heading', { name: 'Find what is on your network' })).toBeVisible();
    expect(console.messages).toEqual([]);
  } finally {
    // Leave before the engine goes, or its closing event stream is a console error.
    await page.goto('about:blank');
    await empty.stop();
  }
});
