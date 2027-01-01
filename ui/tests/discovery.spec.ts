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
 * * **The SNMP find** is a small agent on a loopback address of its own
 *   (`support/snmp-agent.ts`), asked with real SNMPv2c packets and nothing
 *   else: no echo request, no connection.
 * * **The crawl** reads the tables of a simulated router through the real
 *   collectors. What those tables name exists only inside the simulation, so
 *   the engine must send nothing at all, whatever it is given to try: the test
 *   gives it ports and a credential, and checks that it says it sent nothing.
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
import type { Ignored, Scan, ScanGetResult, StartedScan } from '../src/api/types/discovery';
import { openApp, watchConsole } from './support/app';
import { startBackend, type Backend } from './support/backend';
import { startSnmpAgent, type SnmpAgent } from './support/snmp-agent';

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
/** Where the SNMP agent answers, and nothing else does. As long as an IPv4 address gets, so the table is seen to have room for it. */
const AGENT = '127.211.200.109';
const CREDENTIAL = 'Lab read-only community';
/** The community the credential holds. The screen must never show it. */
const COMMUNITY = 'not-a-real-community-7f3a';
/** What a find is told apart by: its address, where it stands, what answered there. */
const TOLD_APART_BY = ['Address', 'Standing', 'Answered'];

let backend: Backend;
let agent: SnmpAgent;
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

  // Three routers that know each other. Nothing is collected from them here:
  // what the crawl needs to know about the lab, it has to find out itself.
  const lab = await rpc<{ id: string; devices: Record<string, string> }>('labs.create', {
    example: 'ospf_triangle',
  });
  await rpc('labs.start', { id: lab.id });
  routerId = lab.devices.R1 ?? '';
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
  agent = await startSnmpAgent({
    address: AGENT,
    community: COMMUNITY,
    sysName: 'ups-server-room',
    sysDescr: 'Linux ups-server-room 6.1.0-28-amd64 #1 SMP Debian 6.1.119-1 x86_64',
    sysObjectId: '1.3.6.1.4.1.8072.3.2.10',
  });
  await seed();
});

test.afterAll(async () => {
  await agent?.stop();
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

/**
 * Opens a find the way a person does, by its address: the middle of a crawl's
 * row is the name of the device, which is a link to it.
 */
async function openFind(page: Page, address: string): Promise<Locator> {
  await finds(page).getByText(address, { exact: true }).dblclick({ timeout: 10_000 });
  const detail = page.getByRole('dialog', { name: address, exact: true });
  await expect(detail).toBeVisible();
  return detail;
}

/** Everything in these columns is readable whole, whatever the window leaves the others. */
async function expectReadable(table: Locator, columns: readonly string[]): Promise<void> {
  const headers = await table.locator('thead th').allTextContents();
  for (const name of columns) {
    const column = headers.indexOf(name);
    expect(column, `the ${name} column, among ${headers.join(' | ')}`).toBeGreaterThan(-1);
    const cut = await table
      .locator(`tbody tr[data-row] td:nth-child(${column + 1})`)
      .evaluateAll((cells) => cells.filter((cell) => cell.scrollWidth > cell.clientWidth).map((cell) => cell.textContent));
    expect(cut, `cut off under ${name}`).toEqual([]);
  }
}

/** The characters a device sent, not what the interface's face makes of them: `x86` after a digit is not `×86`. */
async function expectAsItWasSaid(text: Locator): Promise<void> {
  await expect(text).toHaveCSS('font-variant-ligatures', 'none');
}

async function newScan(page: Page): Promise<Locator> {
  // The page header's: an empty scan offers the same action in its own words.
  await page.getByRole('banner').getByRole('button', { name: 'New scan', exact: true }).click();
  const drawer = page.getByRole('dialog', { name: 'New scan' });
  await expect(drawer).toBeVisible();
  return drawer;
}

/**
 * What the dialog after an add says of a device: its name, which is a link to
 * it, and its address. The name is the one the engine gave, whatever that is:
 * this machine's resolver has a say in it, and some answer every address of
 * the loopback network with a name.
 */
async function expectListedAsAdded(added: Locator, address: string): Promise<void> {
  const line = added.getByRole('list', { name: 'Added' }).getByRole('listitem').filter({ hasText: address });
  await expect(line).toBeVisible();
  const device = (await rpc<DeviceRow[]>('devices.list')).find((entry) => entry.address === address);
  expect(device, `the device at ${address}`).toBeDefined();
  await expect(line.getByRole('link', { name: device?.name, exact: true })).toBeVisible();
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
  const detail = await openFind(page, TELNET_CONSOLE);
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
  // One place for all of them, which is made when it is not there yet.
  await add.getByRole('combobox', { name: 'Place' }).fill('Building B');
  await add.getByRole('combobox', { name: 'Place' }).press('Enter');
  const preview = add.getByRole('table', { name: 'What would be created' });
  const console1 = preview.locator(`tr[data-row="${SSH_CONSOLE}"]`);
  await expect(console1).toContainText('Will be added');
  await expect(console1).toContainText('None · ping');
  await add.getByRole('checkbox', { name: 'Monitor them' }).uncheck();
  await expect(console1).toContainText('None · not monitored');
  await expect(add).toContainText('1 device will be added');
  await add.getByRole('button', { name: 'Add 1 device' }).click();
  const added = page.getByRole('dialog', { name: 'Added 1 device' });
  await expectListedAsAdded(added, SSH_CONSOLE);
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
  await expectReadable(finds(page), TOLD_APART_BY);

  // The engine agrees: one device, with what was chosen; one ignored address; nothing else moved.
  const devices = await rpc<DeviceRow[]>('devices.list');
  const fromScan = devices.filter((device) => device.address.startsWith('127.211.'));
  expect(fromScan).toHaveLength(1);
  expect(fromScan[0]).toMatchObject({ address: SSH_CONSOLE, site: 'HQ', role: 'access', transport: 'none' });
  const placed = await rpc<{ rows: { place?: { path: { name: string }[] } }[] }>('places.of', { device_ids: [fromScan[0]?.id] });
  expect(placed.rows[0]?.place?.path.map((part) => part.name)).toEqual(['Building B']);
  expect(fromScan[0]?.monitor).toMatchObject({ enabled: false, icmp: true });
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

test('a scan somebody else starts joins the list, and leaves the open one as it was left', async ({ page }) => {
  const console = watchConsole(page);
  await openApp(page, '/discovery', { backend });
  const tick = row(page, TELNET_CONSOLE).getByRole('checkbox', { name: 'Select row' });
  await tick.check();

  // The call another window makes, or the assistant.
  const theirs = await rpc<StartedScan>('discovery.scan', {
    targets: QUIET_BLOCK,
    icmp: false,
    ports: ports.join(','),
    rate: 3,
  });
  const listed = page.getByRole('list', { name: 'Scans kept' }).getByRole('listitem').filter({ hasText: QUIET_BLOCK });
  await expect(listed).toContainText('Running');
  await expect(scanRegion(page, BLOCK)).toBeVisible();
  await expect(tick).toBeChecked();

  // It can be stopped from here all the same, and deleted from there.
  await listed.getByRole('link').click();
  const view = scanRegion(page, QUIET_BLOCK);
  await view.getByRole('button', { name: 'Stop' }).click();
  await expect(view.getByText('Stopped', { exact: true })).toBeVisible({ timeout: 30_000 });
  await rpc('discovery.scan_delete', { scan_ids: [theirs.scan_id] });
  await expect(page.getByText('This scan is no longer kept')).toBeVisible();
  await page.getByRole('button', { name: 'Open the newest scan' }).click();
  await expect(scanRegion(page, BLOCK)).toBeVisible();

  expect(console.messages).toEqual([]);
});

test('every new find is added at once when that is what is asked for, and nothing else is', async ({ page }) => {
  const console = watchConsole(page);
  const before = (await rpc<DeviceRow[]>('devices.list')).length;
  await openApp(page, '/discovery', { backend });

  await expect(row(page, SSH_CONSOLE)).toContainText('In the inventory');
  await page.getByRole('button', { name: 'Add every new find…' }).click();
  const add = page.getByRole('dialog', { name: 'Add every new find to the inventory' });
  const preview = add.getByRole('table', { name: 'What would be created' });
  // The one that is managed already is not in it.
  await expect(preview.locator('tbody tr[data-row]')).toHaveCount(2);
  await expect(preview).not.toContainText(SSH_CONSOLE);
  await add.getByRole('button', { name: 'Add 2 devices' }).click();
  const added = page.getByRole('dialog', { name: 'Added 2 devices' });
  await expectListedAsAdded(added, TELNET_CONSOLE);
  await expectListedAsAdded(added, OTHER_CONSOLE);
  await added.getByRole('button', { name: 'Close' }).first().click();
  expect((await rpc<DeviceRow[]>('devices.list')).length).toBe(before + 2);

  // Nothing is left to add, and the screen says so instead of offering it.
  await expect(page.getByText('None of these can be added')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Add every new find…' })).toHaveCount(0);

  expect(console.messages).toEqual([]);
});

test('a sweep finds a host that answers SNMP and nothing else, and says so', async ({ page }) => {
  const console = watchConsole(page);
  await openApp(page, '/discovery', { backend });

  const drawer = await newScan(page);
  await drawer.getByLabel('Targets').fill(AGENT);
  await drawer.getByRole('checkbox', { name: 'Send echo requests (ping)' }).uncheck();
  await drawer.getByLabel('TCP ports').fill('');
  await expect(drawer).toContainText('no port is tried, and nothing else is sent either');
  await drawer
    .getByRole('group', { name: 'SNMP credentials to try' })
    .getByRole('checkbox', { name: new RegExp(CREDENTIAL) })
    .check();
  await expect(drawer).toContainText('no port is tried, so only SNMP can find anything');
  await drawer.getByRole('button', { name: 'More' }).click();
  await drawer.getByLabel('SNMP port').fill(String(agent.port));
  await drawer.getByRole('button', { name: 'Start the sweep' }).click();

  const view = scanRegion(page, AGENT);
  await expect(view.getByText('Finished', { exact: true })).toBeVisible({ timeout: 60_000 });
  const line = row(page, AGENT);
  await expect(line).toContainText('SNMP');
  await expect(line).toContainText('ups-server-room');
  await expect(line).toContainText('Linux · from SNMP');
  await expectReadable(finds(page), TOLD_APART_BY);
  await expectAsItWasSaid(line);
  // One packet: the GET it was found by.
  await expect(view).toContainText('Probes sent1');

  const detail = await openFind(page, AGENT);
  await expect(detail).toContainText('answered SNMP; no echo request was sent and no TCP port was tried');
  await expect(detail).toContainText(`On UDP port${agent.port}`);
  await expectAsItWasSaid(detail.getByText('with sysDescr'));
  await expect(detail).not.toContainText(COMMUNITY);
  // Its monitoring will ask where it answered, not on the usual port.
  await detail.getByRole('button', { name: 'Add to the inventory…' }).click();
  const add = page.getByRole('dialog', { name: 'Add 1 find to the inventory' });
  const wouldBe = add.getByRole('table', { name: 'What would be created' });
  await expect(wouldBe).toContainText(`None · ping, SNMP :${agent.port}`);
  await expectReadable(wouldBe, ['Address', 'Outcome']);
  await expectAsItWasSaid(wouldBe);
  await add.getByRole('button', { name: 'Add 1 device' }).click();
  await expect(page.getByRole('dialog', { name: 'Added 1 device' })).toBeVisible();
  const device = (await rpc<DeviceRow[]>('devices.list')).find((entry) => entry.address === AGENT);
  expect(device).toMatchObject({
    name: 'ups-server-room',
    profile: 'linux',
    monitor: { enabled: true, snmp: true, snmp_port: agent.port },
  });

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
  await expect(drawer).toContainText('With no ports, no echo requests and no SNMP credential, nothing could answer.');
  expect((await scansKept()).length).toBe(before);

  expect(console.messages).toEqual([]);
});

test('a crawl from a lab device names the lab’s devices and sends nothing on the real network', async ({ page }) => {
  const console = watchConsole(page);
  await openApp(page, '/discovery', { backend });
  const drawer = await newScan(page);
  await drawer.getByText('Crawl from devices', { exact: true }).click();
  await expect(drawer.getByRole('radio', { name: /Crawl from devices/ })).toBeChecked();
  await drawer.getByRole('searchbox', { name: 'Find devices to start from' }).fill('triangle/R1');
  const seeds = drawer.getByRole('table', { name: 'Devices to start from' });
  await seeds.locator(`tr[data-row="${routerId}"]`).getByRole('checkbox', { name: 'Select row' }).check();
  // A lab seed is labelled, and the drawer says what that means.
  await expect(seeds.locator(`tr[data-row="${routerId}"]`)).toContainText('LAB');
  await expect(drawer).toContainText('nothing is sent to them on the real network');
  await drawer.getByLabel('Depth').selectOption('1');
  // With a credential to offer and ports to try, there would be plenty to send.
  await drawer
    .getByRole('group', { name: 'SNMP credentials to try on candidates' })
    .getByRole('checkbox', { name: new RegExp(CREDENTIAL) })
    .check();
  await drawer.getByRole('button', { name: 'Start the crawl' }).click();

  const view = scanRegion(page, 'OSPF triangle/R1');
  await expect(view.getByText('Finished', { exact: true })).toBeVisible({ timeout: 120_000 });
  const scanId = page.url().split('/discovery/')[1] ?? '';
  const answer = await rpc<ScanGetResult>('discovery.scan_get', { scan_id: scanId });
  expect(answer.scan).toMatchObject({ probes_sent: 0, probed: 0, new: 0, devices_read: 1, devices_failed: 0 });
  await expect(view).toContainText('Probes sent0');
  await expect(view).toContainText('Devices read1');

  // R2 and R3, each known by the lab device that holds the address.
  const named = new Set(answer.hosts.map((host) => host.device_name));
  expect(named).toContain('OSPF triangle/R2');
  expect(named).toContain('OSPF triangle/R3');
  await expect(finds(page).locator('tbody tr[data-row]')).toHaveCount(answer.hosts.length);
  for (const host of answer.hosts) {
    expect(host).toMatchObject({ alive: false, via: 'neighbor' });
    expect(host.lab_id).not.toBeNull();
    const line = finds(page).locator('tbody tr[data-row]').filter({ hasText: host.address });
    await expect(line).toContainText('LAB');
    await expect(line).toContainText(host.device_id ? 'In the inventory' : 'Only in a lab');
    // Which device it is, not only that it is one.
    await expect(line).toContainText(host.device_name ?? host.told_by?.reported_name ?? '');
    // Not "No answer", and not "Unknown device": nothing was sent to it.
    await expect(line).toContainText('Not probed');
    await expect(line).toContainText('Not identified');
    await expect(line).toContainText(`OSPF triangle/R1 · ${host.told_by?.protocol}`);
  }
  await expectReadable(finds(page), TOLD_APART_BY);

  // A find says why it was not probed, in the engine's own words, and nothing
  // about it reads as a question that went unanswered.
  const neighbour = answer.hosts.find((host) => host.device_name === 'OSPF triangle/R2');
  const detail = await openFind(page, neighbour?.address ?? '');
  await expect(detail).toContainText('Why it was not probed');
  await expect(detail).toContainText('exists only inside its lab: nothing was sent to it on the real network');
  await expect(detail).toContainText('no SNMP agent was asked');
  await expect(detail).not.toContainText('What adding it would create');
  await expect(detail.getByRole('button', { name: /Add to the inventory/ })).toHaveCount(0);
  await detail.getByRole('button', { name: 'Close' }).first().click();

  // The name in its row goes to the device itself.
  await finds(page)
    .getByRole('link', { name: 'OSPF triangle/R2', exact: true })
    .first()
    .click();
  await expect(page.getByRole('heading', { level: 1, name: 'OSPF triangle/R2' })).toBeVisible();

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
