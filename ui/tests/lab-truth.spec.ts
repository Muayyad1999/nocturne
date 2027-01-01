/**
 * The lab tells the truth: what can be tried after the demo network starts is
 * so, the clock of a running lab moves and the lights of a stopped one are
 * out, a cable is offered only what takes one, and a copy of a real switch
 * has its VLANs, its login, and its tables beside its device's.
 *
 * Nothing is mocked: a real engine, its simulator, and two switches reached
 * over SSH (`support/switches.ts`).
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
import { rpcFor } from './support/seed';
import { SWITCH_PASSWORD, realSwitches } from './support/switches';

const run = promisify(execFile);
const UI_DIR = resolve(fileURLToPath(new URL('..', import.meta.url)));

test.describe.configure({ mode: 'serial', timeout: 300_000 });

let backend: Backend;
let uiDir: string;

test.beforeAll(async () => {
  test.setTimeout(420_000);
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

const node = (page: Page, name: string) =>
  page.getByRole('button', { name: new RegExp(`^${name},`) });

/** The colour of every link light on the canvas, each once. */
const lights = (page: Page) =>
  page
    .locator('svg circle[style*="fill"]')
    .evaluateAll((all) => [...new Set(all.map((one) => (one as SVGElement).style.fill))].sort());

const clock = (page: Page) => page.getByTitle('Simulated time since this lab was started');

test.describe('the demo network', () => {
  test('says three things to try once it runs, and each leads to where it is so', async ({ page }) => {
    const consoleWatch = watchConsole(page);
    await openApp(page, '/', { backend });
    await page.getByRole('button', { name: 'Start the demo network' }).click();

    const tips = page.getByRole('region', { name: /is running. Three things to try now/ });
    await expect(tips).toBeVisible({ timeout: 60_000 });
    await expect(tips.getByRole('listitem')).toHaveCount(3);

    // 1. The console of the switch it names, in the lab.
    await tips.getByRole('link', { name: 'Log in to the switch AS1' }).click();
    await expect(page.getByRole('tab', { name: /AS1/ })).toBeVisible({ timeout: 30_000 });
    await expect(page.getByRole('heading', { level: 2, name: 'AS1' })).toBeVisible();
    // It is done once: what is in the address bar would do it again.
    await expect(page).toHaveURL(/#\/lab\/[a-z0-9]+$/);

    // 3. The PC, where a switch has seen it. The devices are read for the
    // first time meanwhile, and until then the line leads nowhere. Before the
    // cable is cut: a switch read while the network finds its second way may
    // have seen nobody, and then another PC is offered, or none.
    await openApp(page, '/', { backend });
    const ask = tips.getByRole('link', { name: /Ask where Staff-PC1 is plugged in/ });
    await expect(ask).toBeVisible({ timeout: 120_000 });
    await ask.click();
    const found = page.getByRole('region', { name: 'Find a host' });
    await expect(found.getByText('The port it decided on')).toBeVisible({ timeout: 30_000 });
    await expect(found.getByRole('button', { name: /AS1/ })).toContainText('0/1');

    // 2. The cable it names, selected, and the button the line speaks of.
    await openApp(page, '/', { backend });
    await tips.getByRole('link', { name: 'Cut the cable between AS1 and DS1' }).click();
    await expect(page.getByRole('heading', { level: 2, name: /AS1 ↔ DS1|DS1 ↔ AS1/ })).toBeVisible();
    await page.getByRole('button', { name: 'Remove cable' }).click();
    await expect(page.getByRole('heading', { name: 'Nothing selected' })).toBeVisible();

    expect(consoleWatch.messages, backend.log()).toEqual([]);
  });

  test('can be put away, and stays away', async ({ page }) => {
    await openApp(page, '/', { backend });
    const tips = page.getByRole('region', { name: /Three things to try now/ });
    await tips.getByRole('button', { name: 'Put this away' }).click();
    await expect(tips).toHaveCount(0);
    await page.reload();
    await expect(page.getByText('Needs attention').first()).toBeVisible();
    await expect(tips).toHaveCount(0);
  });
});

test.describe('a running lab', () => {
  test('has a clock that moves and lights, and a stopped one has neither', async ({ page, request }) => {
    const consoleWatch = watchConsole(page);
    const rpc = rpcFor(request, backend);
    const lab = await rpc<{ id: string; devices: Record<string, string> }>('labs.create', {
      name: 'Clock',
      example: 'basic_switching',
    });
    // The monitor asks each device it watches for a console once a minute,
    // and a console starts a stopped lab (docs/dev/features/lab.md, "Who
    // starts a stopped lab"): this test is about a lab nobody starts.
    for (const id of Object.values(lab.devices)) {
      await rpc('devices.update', { id, monitor: { enabled: false } });
    }
    await openApp(page, `/lab/${lab.id}`, { backend });
    await expect(node(page, 'SW1')).toBeVisible();
    expect(await lights(page)).toEqual(['var(--idle)']);

    await page.getByRole('button', { name: 'Start' }).click();
    await expect(clock(page)).toBeVisible({ timeout: 60_000 });
    await expect.poll(() => lights(page), { timeout: 60_000 }).toEqual(['var(--ok)']);
    // Nothing happens in this lab, and its time goes on.
    const first = await clock(page).textContent();
    await expect(clock(page)).not.toHaveText(first ?? '', { timeout: 5_000 });
    const second = await clock(page).textContent();
    await expect(clock(page)).not.toHaveText(second ?? '', { timeout: 5_000 });

    await page.getByRole('button', { name: 'Stop' }).click();
    await expect(page.getByText('Stopped')).toBeVisible({ timeout: 30_000 });
    await expect(clock(page)).toHaveCount(0);
    await expect.poll(() => lights(page)).toEqual(['var(--idle)']);

    expect(consoleWatch.messages, backend.log()).toEqual([]);
  });

  test('offers a cable only what a cable can be put into', async ({ page, request }) => {
    const rpc = rpcFor(request, backend);
    const labs = await rpc<{ id: string; example?: string }[]>('labs.list');
    const campus = labs.find((lab) => lab.example === 'demo');
    await openApp(page, `/lab/${campus?.id}`, { backend });

    // Twenty-eight ports, and eight interfaces that are none (five of VLANs
    // and the like): "Free ports" counts what is on the front.
    await node(page, 'DS2').click();
    await expect(page.getByText(/^\d+ of 28$/)).toBeVisible();
    await page.getByRole('button', { name: 'Cable…' }).click();
    const dialog = page.getByRole('dialog', { name: 'Cable DS2' });
    const offered = await dialog.getByRole('combobox', { name: 'Port on DS2' }).locator('option').allTextContents();
    expect(offered).toContain('GigabitEthernet1/0/2');
    expect(offered.filter((name) => /Vlan|Loopback|Port-channel/i.test(name))).toEqual([]);
  });

  test('says which of its nodes become devices, and which do not', async ({ page }) => {
    await openApp(page, '/lab', { backend });
    await page.getByRole('button', { name: 'New lab' }).first().click();
    const dialog = page.getByRole('dialog', { name: 'New lab' });
    await dialog.getByRole('radio', { name: /Campus/ }).click();
    await expect(dialog.getByText(/16 nodes, 13 of them devices/)).toBeVisible();
    await expect(dialog.getByText(/here Internet, Phone1 and Printer1 do not/)).toBeVisible();
  });
});

test.describe('a copy of real switches', () => {
  test('is not promised of a device that speaks another language', async ({ page, request }) => {
    const rpc = rpcFor(request, backend);
    const router = await rpc<{ id: string }>('devices.create', {
      name: 'branch-mikrotik',
      address: '127.0.0.1',
      port: 1,
      profile: 'mikrotik_routeros',
    });
    await openApp(page, '/lab', { backend });
    await page.getByRole('button', { name: 'Twin the real network…' }).click();
    const drawer = page.getByRole('dialog', { name: 'Build a lab from the real network' });
    await drawer.getByRole('checkbox', { name: /branch-mikrotik/ }).check();
    await expect(
      drawer.getByText('an empty device of that name: the simulator does not speak RouterOS'),
    ).toBeVisible();
    await expect(drawer.getByText(/This will not be a twin of that network: 1 of 1 copy/)).toBeVisible();
    await drawer.getByRole('checkbox', { name: /branch-mikrotik/ }).uncheck();
    await expect(drawer.getByText(/This will not be a twin/)).toHaveCount(0);
    await rpc('devices.delete', { ids: [router.id] });
  });

  test('has their VLANs, takes their login, and stands beside them', async ({ page, request }) => {
    const consoleWatch = watchConsole(page);
    const rpc = rpcFor(request, backend);
    // The demo takes one of the places for running labs.
    await realSwitches(rpc);

    await openApp(page, '/lab', { backend });
    await page.getByRole('button', { name: 'Twin the real network…' }).click();
    const drawer = page.getByRole('dialog', { name: 'Build a lab from the real network' });
    // A type is called what people call it.
    await expect(drawer.getByText(/Cisco IOS/).first()).toBeVisible();
    await expect(drawer.getByText(/cisco_ios/)).toHaveCount(0);
    await drawer.getByRole('checkbox', { name: /south-core/ }).check();
    await drawer.getByRole('checkbox', { name: /north-sw/ }).check();
    // What will come of it, and whom it signs in to, before it is pressed.
    await expect(drawer.getByText('a working copy', { exact: true })).toHaveCount(2);
    await expect(drawer.getByText(/This signs in to 2 real devices/)).toBeVisible();
    await drawer.getByRole('textbox', { name: 'Name' }).fill('Rehearsal');
    await drawer.getByRole('button', { name: 'Build the twin' }).click();

    // Nobody had read or backed up either; the steps say that it happens now.
    await expect(drawer.getByRole('list', { name: 'Building the twin' })).toContainText('Reading the devices');
    await expect(drawer.getByText('Rehearsal: 2 devices, 1 cable')).toBeVisible({ timeout: 180_000 });
    const south = drawer.getByRole('region', { name: 'south-core' });
    await expect(south.getByText(/It took (\d+) of \1 lines of the running configuration\./)).toBeVisible();
    await expect(south.getByText(/Ready to work with: it takes its device’s login/)).toBeVisible();
    await expect(south.getByText('show vlan brief')).toBeVisible();

    // Side by side: the VLANs by name, on both.
    await south.getByRole('button', { name: 'Show both side by side' }).click();
    const vlans = south.getByRole('region', { name: 'show vlan brief' });
    const voice = vlans.getByRole('row', { name: /^50/ });
    await expect(voice.getByRole('cell', { name: 'VOICE' })).toHaveCount(2);
    await expect(south.getByRole('region', { name: 'show ip route' })).toContainText('192.0.2.0/24');
    await expect(south).not.toContainText('Differs');

    // The secret of the login is nowhere on the screen.
    await expect(page.locator('body')).not.toContainText(SWITCH_PASSWORD);

    // The copy is a device that is known already: read, and backed up once.
    await drawer.getByRole('button', { name: 'Open Rehearsal' }).click();
    await node(page, 'SOUTH-CORE').click();
    await expect(page.getByText('Copy of')).toBeVisible();
    await page.getByRole('button', { name: 'Beside south-core…' }).click();
    const beside = page.getByRole('dialog', { name: 'SOUTH-CORE beside south-core' });
    await expect(beside.getByRole('region', { name: 'show ip interface brief' })).toContainText('10.10.50.1');
    await page.keyboard.press('Escape');

    const copies = await rpc<{ name: string; id: string }[]>('devices.list');
    const copy = copies.find((device) => device.name === 'Rehearsal/SOUTH-CORE');
    const versions = await rpc<unknown[] | { versions: unknown[] }>('config.versions', {
      device_id: copy?.id,
    });
    expect(Array.isArray(versions) ? versions.length : versions.versions.length).toBeGreaterThan(0);

    expect(consoleWatch.messages, backend.log()).toEqual([]);
  });
});
