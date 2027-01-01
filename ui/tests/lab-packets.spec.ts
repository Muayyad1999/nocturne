/**
 * Simulation mode, traffic and faults: a real packet sent through the demo
 * network and followed from cable to cable, one that dies and says where, the
 * load on the cables, and something broken on purpose and repaired.
 *
 * Nothing is mocked: a real engine and its simulator. Whatever is asserted of a
 * packet is compared with what the engine recorded of it.
 */

import { execFile } from 'node:child_process';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { expect, test, type Page } from '@playwright/test';
import type { FaultRow, FlowRow, LabView, PacketEvent, PacketPage } from '../src/api/types/lab';
import { openApp, watchConsole } from './support/app';
import { startBackend, type Backend } from './support/backend';
import { rpcFor, type Rpc } from './support/seed';

const run = promisify(execFile);
const UI_DIR = resolve(fileURLToPath(new URL('..', import.meta.url)));

test.describe.configure({ mode: 'serial', timeout: 180_000 });

let backend: Backend;
let uiDir: string;
let lab: LabView;
let rpc: Rpc;

test.beforeAll(async () => {
  test.setTimeout(420_000);
  uiDir = await mkdtemp(join(tmpdir(), 'nocturne-ui-'));
  await run('pnpm', ['exec', 'vite', 'build', '--outDir', uiDir, '--emptyOutDir'], {
    cwd: UI_DIR,
    timeout: 300_000,
  });
  backend = await startBackend({ uiDir });
});

test.beforeEach(async ({ request }) => {
  rpc = rpcFor(request, backend);
  if (!lab) {
    const made = await rpc<LabView>('labs.create', { example: 'demo' });
    lab = await rpc<LabView>('labs.start', { id: made.id });
  }
});

test.afterAll(async () => {
  await backend?.stop();
  if (uiDir) await rm(uiDir, { recursive: true, force: true });
});

const open = (page: Page, query = '') => openApp(page, `/lab/${lab.id}${query}`, { backend });
const packets = (page: Page) => page.getByRole('region', { name: 'Packets' });
const lines = (page: Page) => page.getByRole('listbox', { name: 'Recorded packets' });
const detail = (page: Page) => page.getByRole('region', { name: 'The chosen event' });
const device = (page: Page, name: string) => page.getByRole('button', { name: new RegExp(`^${name},`) });
const nodeId = (name: string) => lab.snapshot.nodes.find((node) => node.name === name)?.id;
const cable = (a: string, b: string) => {
  const ends = [nodeId(a), nodeId(b)];
  const link = lab.snapshot.links.find((one) => ends.includes(one.a) && ends.includes(one.b));
  if (!link) throw new Error(`no cable from ${a} to ${b}`);
  return link;
};

/** Sends a test packet with the form, and waits until the page knows how it ended. */
async function send(page: Page, from: string, to: string): Promise<void> {
  const form = page.getByRole('form', { name: 'Send a test packet' });
  await form.getByLabel('From').selectOption(from);
  await form.getByLabel('To').fill(to);
  await form.getByRole('button', { name: 'Send' }).click();
  await expect(packets(page).getByText(/^It (arrived|did not arrive)/)).toBeVisible({ timeout: 30_000 });
}

/** What the engine has recorded of the packet whose trace the page shows. */
async function recordedOf(page: Page): Promise<PacketEvent[]> {
  const trace = Number(new URL(page.url()).hash.match(/trace=(\d+)/)?.[1]);
  const all = await rpc<PacketPage>('labs.packets', { lab_id: lab.id, limit: 5000 });
  return all.events.filter((event) => event.trace === trace);
}

test('an event lights its hop, and the keys go from one to the next', async ({ page }) => {
  const consoleWatch = watchConsole(page);
  await open(page);
  await page.getByRole('button', { name: 'Follow packets' }).click();
  await expect(page).toHaveURL(/mode=packets/);
  await expect(packets(page).getByText('Recording', { exact: true })).toBeVisible();
  // Its panel is wider than what was there, and hides no device.
  await expect
    .poll(async () => {
      const [server, panel] = [await device(page, 'SRV1').boundingBox(), await packets(page).boundingBox()];
      return server && panel ? server.x + server.width <= panel.x : null;
    })
    .toBe(true);

  // The first packet to a neighbour nobody has asked for dies waiting for its
  // address, as on many real routers. The next one arrives.
  await send(page, 'Staff-PC1', 'SRV1');
  await send(page, 'Staff-PC1', 'SRV1');
  await expect(packets(page).getByText(/^It arrived after \d+ hops$/)).toBeVisible();

  const events = await recordedOf(page);
  const sent = events.find((event) => event.kind === 'created' && event.protocol === 'ICMP');
  const arrived = events.find((event) => event.kind === 'delivered' && event.pdu === sent?.pdu);
  const hops = events.filter(
    (event) => event.kind === 'received' && event.pdu === sent?.pdu && event.seq < (arrived?.seq ?? 0),
  );
  await expect(packets(page).getByText(`It arrived after ${hops.length} hops`)).toBeVisible();

  // The first cable it crosses, found with the keys alone.
  const first = hops[0];
  expect(first).toBeDefined();
  const before = events.findIndex((event) => event.seq === first?.seq);
  await packets(page).getByRole('button', { name: 'First event' }).click();
  for (let step = 0; step < before; step += 1) await page.keyboard.press('ArrowRight');
  const wanted = cable('Staff-PC1', 'AS1');
  await expect(page.locator(`[data-packet-cable="${wanted.id}"][data-now]`)).toHaveCount(1);
  await expect(page.locator(`[data-packet-at="${nodeId('AS1')}"]`)).toHaveCount(1);
  await expect(detail(page)).toContainText('Came in at AS1 from Staff-PC1');
  await expect(detail(page)).toContainText('Staff-PC1 → AS1');

  // The next hop keeps the way behind it lit.
  const second = events.findIndex((event) => event.seq === hops[1]?.seq);
  for (let step = before; step < second; step += 1) await page.keyboard.press('ArrowRight');
  await expect(page.locator('[data-packet-cable]')).toHaveCount(2);
  await expect(page.locator(`[data-packet-cable="${wanted.id}"][data-now]`)).toHaveCount(0);
  await page.keyboard.press('ArrowLeft');

  // The layers and the decision are the engine's.
  const chosen = events[second - 1];
  await expect(detail(page)).toContainText(chosen?.decision ?? 'a decision');
  for (const layer of chosen?.layers ?? []) await expect(detail(page)).toContainText(layer.title);

  // Space plays on from there, to the end.
  await packets(page).getByLabel('How fast they are played').selectOption('4');
  await lines(page).focus();
  await page.keyboard.press('Space');
  await expect(packets(page).getByRole('button', { name: 'Pause' })).toBeVisible();
  await expect(packets(page).getByRole('button', { name: 'Play', exact: true })).toBeVisible({
    timeout: 60_000,
  });
  await expect(packets(page).getByText(`${events.length} of ${events.length}`, { exact: true })).toBeVisible();
  expect(consoleWatch.messages, backend.log()).toEqual([]);
});

test('a dropped packet says where and why', async ({ page }) => {
  await open(page, '?mode=packets');
  await send(page, 'Staff-PC1', '203.0.113.77');
  await expect(packets(page).getByText('It did not arrive')).toBeVisible();
  const dropped = (await recordedOf(page)).filter((event) => event.kind === 'dropped');
  const trace = dropped[0]?.trace;
  const { traces } = await rpc<PacketPage>('labs.packets', { lab_id: lab.id, limit: 1 });
  const reason = traces.find((end) => end.trace_id === trace)?.summary ?? '';
  const last = dropped.findLast((event) => reason.includes(event.decision));
  expect(last, 'the engine dropped it somewhere, and gives that as the reason').toBeDefined();
  await packets(page).getByRole('button', { name: 'Only dropped' }).click();
  await expect(lines(page).getByRole('option')).toHaveCount(dropped.length);
  await packets(page).getByRole('button', { name: 'Show where' }).click();
  const where = lab.snapshot.nodes.find((node) => node.id === last?.at)?.name;
  await expect(detail(page)).toContainText(`Dropped at ${where}`);
  await expect(detail(page)).toContainText(last?.decision ?? 'a reason');
  await expect(page.locator(`[data-packet-at="${last?.at}"][data-kind="dropped"]`)).toHaveCount(1);
});

test('the list keeps what is chosen, and its filters are in the address', async ({ page }) => {
  await open(page, '?mode=packets');
  await send(page, 'Staff-PC1', 'SRV1');
  await packets(page).getByRole('button', { name: 'Only the test packet' }).click();
  await packets(page).getByLabel('Device').selectOption('DS1');
  await expect(page).toHaveURL(/device=DS1/);
  await expect
    .poll(async () => new Set(await lines(page).getByRole('option').locator('span:nth-child(2)').allInnerTexts()))
    .toEqual(new Set(['DS1']));
  await lines(page).getByRole('option').first().click();
  await expect(lines(page).getByRole('option', { selected: true })).toHaveCount(1);
  await packets(page).getByRole('button', { name: 'Only this packet' }).click();
  await expect(page).toHaveURL(/packet=\d+/);
  await expect(lines(page).getByRole('option', { selected: true })).toHaveCount(1);
  await page.reload();
  await expect(packets(page).getByRole('button', { name: 'Only one packet' })).toBeVisible();
});

test('leaving ends the recording, and what comes after is the lab as it was', async ({ page }) => {
  await open(page, '?mode=packets');
  await expect
    .poll(async () => (await rpc<LabView>('labs.get', { id: lab.id })).capture)
    .toBe(true);
  await page.getByRole('button', { name: 'Stop following packets' }).click();
  await expect(page).not.toHaveURL(/mode=packets/);
  await expect(page.getByRole('group', { name: 'Device models' })).toBeVisible();
  await expect
    .poll(async () => (await rpc<LabView>('labs.get', { id: lab.id })).capture)
    .toBe(false);
  // Somebody else records: it is said here, and one press shows it.
  await rpc('labs.capture', { lab_id: lab.id, on: true });
  await page.getByRole('button', { name: 'Packets are being recorded' }).click();
  await expect(packets(page).getByText('Recording', { exact: true })).toBeVisible();
  // And turned off by them while it is looked at.
  await rpc('labs.capture', { lab_id: lab.id, on: false });
  await packets(page).getByRole('button', { name: 'Record again' }).click();
  await expect(packets(page).getByText('Recording', { exact: true })).toBeVisible();
});

test('a packet jumps where the system asks for less motion', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await open(page, '?mode=packets');
  await send(page, 'Staff-PC1', 'SRV1');
  const crossing = lines(page).getByRole('option').filter({ hasText: 'Came in' }).first();
  await crossing.click();
  const packet = page.locator('[data-packet-at] > g');
  const motion = () => packet.evaluate((element) => getComputedStyle(element).animationName);
  expect(await motion()).toBe('none');
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  await page.keyboard.press('ArrowLeft');
  await crossing.click();
  expect(await motion()).not.toBe('none');
});

test('a fault is seen and repaired', async ({ page }) => {
  const consoleWatch = watchConsole(page);
  await open(page);
  // From the menu of a device, with the keyboard.
  await device(page, 'AS2').focus();
  await page.keyboard.press('Shift+F10');
  await page.getByRole('menuitem', { name: 'Break something…' }).click();
  const drawer = page.getByRole('dialog', { name: 'Faults' });
  await expect(drawer.getByText(/Nothing\. Whatever/)).toBeVisible();
  await expect(drawer.getByLabel('Device')).toHaveValue(String(nodeId('AS2')));
  await drawer.getByLabel('What goes wrong').selectOption({ label: 'Power off' });
  await drawer.getByRole('button', { name: 'Break it' }).click();
  await expect(drawer.getByRole('button', { name: 'Repair AS2, its power is gone' })).toBeVisible();
  await drawer.getByRole('button', { name: 'Close' }).click();
  await expect(device(page, 'AS2')).toHaveAccessibleName(/powered off, broken on purpose: its power is gone/);

  // From the menu of a cable, with the pointer.
  const link = cable('AS1', 'DS1');
  await page.locator(`[data-cable-id="${link.id}"] line`).first().click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Break something…' }).click();
  await drawer.getByLabel('What goes wrong').selectOption({ label: 'Packet loss' });
  await drawer.getByLabel('Lost, %').fill('0');
  await drawer.getByRole('button', { name: 'Break it' }).click();
  await expect(drawer.getByText('A whole number from 1 to 100.')).toBeVisible();
  await drawer.getByLabel('Lost, %').fill('35');
  await drawer.getByRole('button', { name: 'Break it' }).click();
  await expect(drawer.getByText('35 % of what crosses it is lost', { exact: true })).toBeVisible();
  const broken = await rpc<FaultRow[]>('labs.fault.list', { lab_id: lab.id });
  expect(broken.map((row) => row.fault)).toEqual([
    { power_off: { node: nodeId('AS2') } },
    { packet_loss: { link: link.id, percent: 35 } },
  ]);

  await drawer.getByRole('button', { name: 'Repair everything' }).click();
  await expect(drawer.getByText(/Nothing\. Whatever/)).toBeVisible();
  expect(await rpc<FaultRow[]>('labs.fault.list', { lab_id: lab.id })).toEqual([]);
  await expect(page.locator('[data-fault]')).toHaveCount(0);

  // Pressed by mistake: everything is as broken as before.
  await page.getByRole('button', { name: 'Break again' }).click();
  await expect(page.locator('[data-fault]')).toHaveCount(2);
  // The press on the message closes a drawer that was open behind it, or not.
  await page.keyboard.press('Escape');
  await expect(drawer).toHaveCount(0);
  // Its mark is in the middle of the cable, and a click there is one on the cable.
  await page.locator(`[data-cable-id="${link.id}"] [data-fault]`).click();
  await page.getByRole('group', { name: 'Broken on purpose' }).getByRole('button', { name: /^Repair/ }).click();
  await expect(page.locator('[data-fault]')).toHaveCount(1);
  await rpc('labs.fault.clear', { lab_id: lab.id, all: true });
  await expect(page.locator('[data-fault]')).toHaveCount(0);
  await expect(device(page, 'AS2')).not.toHaveAccessibleName(/powered off/);
  expect(consoleWatch.messages, backend.log()).toEqual([]);
});

test('traffic says what arrives of it, and why when nothing does', async ({ page }) => {
  await open(page, '?panel=traffic');
  const drawer = page.getByRole('dialog', { name: 'Traffic' });
  const form = drawer.getByRole('form', { name: 'Add traffic' });
  await form.getByLabel('From').selectOption('SRV1');
  await form.getByLabel('To').fill('Nobody');
  await form.getByLabel('How much').fill('3');
  await form.getByLabel('Marking').selectOption({ label: 'EF, voice' });
  await form.getByRole('button', { name: 'Add' }).click();
  await expect(form.getByText(/Nobody/)).toBeVisible();
  await form.getByLabel('To').fill('Staff-PC1');
  await form.getByRole('button', { name: 'Add' }).click();
  const line = drawer.getByRole('listitem').filter({ hasText: 'SRV1 to Staff-PC1' });
  await expect(line).toContainText('EF');
  await expect(line).toContainText(/Arrives 3\sMb/, { timeout: 20_000 });
  const flows = await rpc<FlowRow[]>('labs.flow.list', { lab_id: lab.id });
  expect(flows.find((row) => row.flow.name === 'SRV1 to Staff-PC1')?.flow).toMatchObject({
    bps: 3_000_000,
    dscp: 46,
    pattern: 'constant',
  });

  // Its cable pulled: nothing arrives, and the line says where it ends.
  await rpc('labs.fault.inject', {
    lab_id: lab.id,
    fault: { link_down: { link: cable('Staff-PC1', 'AS1').id } },
  });
  await expect
    .poll(async () => {
      const rows = await rpc<FlowRow[]>('labs.flow.list', { lab_id: lab.id });
      return rows.find((row) => row.flow.name === 'SRV1 to Staff-PC1')?.state.reason ?? '';
    })
    .not.toBe('');
  await expect(line).toContainText(/Arrives 0/);
  await rpc('labs.fault.clear', { lab_id: lab.id, all: true });

  await line.getByRole('button', { name: 'Remove the traffic SRV1 to Staff-PC1' }).click();
  await expect(line).toHaveCount(0);
  await page.getByRole('button', { name: 'Undo' }).click();
  await expect
    .poll(async () => {
      const rows = await rpc<FlowRow[]>('labs.flow.list', { lab_id: lab.id });
      return rows.find((row) => row.flow.name === 'SRV1 to Staff-PC1')?.flow.dscp;
    })
    .toBe(46);
});
