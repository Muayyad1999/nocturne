/**
 * My cameras, as somebody meets them on the first day: an empty program, two
 * switches, and the list of forty that has been kept in a spreadsheet.
 *
 * A real engine on an empty data directory; no lab and no camera. Everything
 * about a place comes from what the list says, so each line on the screen can
 * be held against the row it came from. What the tables of real switches add
 * is `cameras-tasks.spec.ts`.
 */

import { execFile } from 'node:child_process';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { expect, test, type Locator, type Page } from '@playwright/test';
import type { CameraList } from '../src/api/types/cameras/list';
import { openApp, watchConsole, type ConsoleWatch } from './support/app';
import { startBackend, type Backend } from './support/backend';
import { FORTY, jobDone, MARKED, rpcOf, SHEET, type Rpc } from './support/cameras';

const run = promisify(execFile);
const UI_DIR = resolve(fileURLToPath(new URL('..', import.meta.url)));

test.describe.configure({ mode: 'serial', timeout: 120_000 });
test.use({ actionTimeout: 10_000 });

let backend: Backend;
let rpc: Rpc;
let uiDir: string;
let complaints: ConsoleWatch;

test.beforeAll(async () => {
  test.setTimeout(600_000);
  uiDir = await mkdtemp(join(tmpdir(), 'nocturne-ui-'));
  await run('pnpm', ['exec', 'vite', 'build', '--outDir', uiDir, '--emptyOutDir', '--logLevel', 'error'], {
    cwd: UI_DIR,
    shell: process.platform === 'win32',
  });
  backend = await startBackend({ uiDir });
  rpc = rpcOf(backend);
});

test.afterAll(async () => {
  await backend?.stop();
  if (uiDir) await rm(uiDir, { recursive: true, force: true });
});

test.beforeEach(({ page }) => {
  complaints = watchConsole(page);
});
test.afterEach(() => {
  expect(complaints.messages).toEqual([]);
});

const open = (page: Page, route: string) => openApp(page, route, { backend });
const grid = (page: Page) => page.getByRole('table', { name: 'Cameras' });
const rowOf = (page: Page, name: string) =>
  grid(page)
    .getByRole('row')
    .filter({ has: page.getByRole('link', { name, exact: true }) });
const list = (params: unknown) => rpc<CameraList>('cameras.list', params);

/** Puts text on the clipboard of the page and into the field as a paste. */
async function pasteInto(field: Locator, text: string): Promise<void> {
  await field.focus();
  await field.evaluate((element, pasted) => {
    const data = new DataTransfer();
    data.setData('text/plain', pasted);
    element.dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }));
  }, text);
}

test('an empty page begins with the switches and their buildings', async ({ page }) => {
  await open(page, '/');
  await page.getByRole('navigation', { name: 'Primary' }).getByRole('link', { name: 'Cameras' }).click();
  await expect(page.getByRole('heading', { name: 'Your switches' })).toBeVisible();
  await expect(page.getByText('No switch is here yet.')).toBeVisible();
  // Nothing is offered as known: an empty list is no list that fits nobody.
  await expect(page.getByText('None fits')).toHaveCount(0);

  for (const name of ['SW-CORE', 'SW-B2']) {
    await rpc('devices.create', {
      name,
      address: name === 'SW-CORE' ? '192.0.2.1' : '192.0.2.2',
      role: 'switch',
      monitor: { enabled: false },
    });
  }
  // They came from elsewhere; the page that is open shows them by itself.
  const buildings = page.getByRole('table', { name: 'Switches and their buildings' });
  await expect(buildings.getByRole('row')).toHaveCount(3);

  // A column out of a spreadsheet, into the first cell. SW-B2 stands first.
  await pasteInto(buildings.getByLabel('Building, SW-B2'), 'Building B\r\nMain building\r\n');
  await page.getByRole('button', { name: 'Save 2 buildings' }).click();
  await expect(page.getByText('2 buildings written')).toBeVisible();
  const devices = await rpc<{ name: string; site: string }[]>('devices.list');
  expect(devices.map((device) => [device.name, device.site]).sort()).toEqual([
    ['SW-B2', 'Building B'],
    ['SW-CORE', 'Main building'],
  ]);
});

test('forty rows of a spreadsheet are cameras a minute later, and its passwords are nowhere', async ({ page }) => {
  await open(page, '/cameras');
  await page.getByRole('button', { name: 'Paste, import or type' }).click();
  const dialog = page.getByRole('dialog', { name: 'Add cameras' });
  await dialog.getByLabel('The list').fill(SHEET);

  // What the columns are is told, and the one nobody can tell is asked for.
  await expect(dialog.getByLabel('Switch', { exact: true })).toHaveValue('hangs_on');
  await expect(dialog.getByRole('checkbox', { name: 'Write down ATTIC-B' })).toBeChecked();
  await expect(dialog.getByText('14 cameras on it')).toBeVisible();
  await dialog.getByLabel('Building, ATTIC-B').fill('Building B');
  await dialog.getByLabel('Hangs on, ATTIC-B').fill('SW-B2 Gi1/0/12');
  await expect(dialog.getByRole('checkbox', { name: /passwords? of the list into the vault/ })).not.toBeChecked();

  // A line out of a head, with the login behind the address. Nobody sees it.
  await dialog.getByRole('textbox', { name: 'The list' }).fill(`Gate 3 192.0.2.14 admin ${MARKED.password}\nYard 192.0.2.15 north door`);
  await expect(dialog.getByRole('button', { name: 'Add 2 cameras' })).toBeVisible();
  const table = dialog.getByRole('table', { name: 'What would happen' });
  await expect(table.getByText(/may be a login/)).toHaveCount(2);
  await expect(table).not.toContainText(MARKED.password);
  await table.getByRole('row', { name: /Yard/ }).getByRole('button', { name: /take it as a note/ }).click();
  await expect(table.getByText('Note: north door')).toBeVisible();
  await expect(table.getByText(/may be a login/)).toHaveCount(1);
  await dialog.getByRole('textbox', { name: 'The list' }).fill(SHEET);
  await dialog.getByLabel('Building, ATTIC-B').fill('Building B');
  await dialog.getByLabel('Hangs on, ATTIC-B').fill('SW-B2 Gi1/0/12');

  const begun = Date.now();
  await dialog.getByRole('button', { name: 'Add 40 cameras' }).click();
  const result = page.getByRole('dialog', { name: 'What became of the list' });
  await expect(result.getByRole('button', { name: '40 new' })).toBeVisible({ timeout: 60_000 });
  expect(Date.now() - begun).toBeLessThan(60_000);
  await result.getByRole('button', { name: 'Show them' }).click();

  await expect(page.getByText('40 cameras', { exact: true }).first()).toBeVisible();
  const { total } = await list({});
  expect(total).toBe(FORTY.length);
  // Without the tick nothing of the login was kept, and nothing shows it.
  expect(await rpc('credentials.list')).toEqual([]);
  expect(await page.content()).not.toContain(MARKED.password);
  expect(backend.log()).not.toContain(MARKED.password);
});

test('each row says where it hangs, or in words that nobody knows', async ({ page }) => {
  await open(page, '/cameras');
  const attic = rowOf(page, 'Attic 3');
  await expect(attic).toContainText('Building B');
  await expect(attic).toContainText('port 3 (list, today)');
  await expect(attic.getByRole('link')).toHaveAttribute('title', /ATTIC-B port 3/);
  // The box cannot be asked, and the heading over its cameras says so.
  await expect(grid(page).getByText(/cannot be asked itself, on SW-B2 Gi1\/0\/12/)).toBeVisible();

  await page.getByRole('searchbox', { name: 'Search cameras' }).fill('spare 1');
  const spare = rowOf(page, 'Spare 1');
  await expect(spare).toContainText('No address');
  await expect(spare).toContainText('Not known');
  await expect(spare).toContainText('Not asked');
});

test('a name with letters missing is found, and the address brings the search back', async ({ page }) => {
  await open(page, '/cameras');
  await page.getByRole('searchbox', { name: 'Search cameras' }).fill('gte nrth');
  await expect(grid(page).getByRole('link', { name: 'Gate north B' })).toBeVisible();
  await expect(grid(page).getByRole('link', { name: /^Attic/ })).toHaveCount(0);
  await page.reload();
  await expect(page.getByRole('searchbox', { name: 'Search cameras' })).toHaveValue('gte nrth');
  await expect(grid(page).getByRole('link', { name: 'Gate north B' })).toBeVisible();

  // Nobody fits: another nothing than an empty program.
  await page.getByRole('searchbox', { name: 'Search cameras' }).fill('zzzz');
  await expect(page.getByText('None fits')).toBeVisible();
  await page.getByRole('button', { name: 'Show all' }).first().click();
  await expect(rowOf(page, 'Gate B')).toBeVisible();
});

test('a place on the left and a count above are filters', async ({ page }) => {
  await open(page, '/cameras');
  await page.getByRole('treeitem', { name: /ATTIC-B/ }).click();
  await expect(page.getByText('14 of 40 cameras')).toBeVisible();
  await expect(grid(page).getByRole('link')).toHaveCount(14);
  await page.getByRole('button', { name: /^Take away: ATTIC-B/ }).click();
  await page.getByRole('button', { name: /^Take away: Building B/ }).click();
  await expect(page.getByText('40 cameras', { exact: true }).first()).toBeVisible();
});

test('one saved name is right on every open page within the second, and can be taken back', async ({
  page,
  context,
}) => {
  const other = await context.newPage();
  await open(other, '/cameras');
  await expect(rowOf(other, 'Gate B')).toBeVisible();
  await open(page, '/cameras');
  await rowOf(page, 'Gate B').getByRole('link').click();
  await page.getByRole('button', { name: 'Edit', exact: true }).click();
  const form = page.getByRole('dialog', { name: 'Edit Gate B' });
  await form.getByLabel('Name', { exact: true }).fill('Main gate');
  await form.getByLabel('MAC address').fill('3CEF.8C00.010E');
  await form.getByRole('button', { name: 'Save' }).click();
  await expect(rowOf(other, 'Main gate')).toBeVisible({ timeout: 1_500 });
  // Any way of writing it is the same address.
  await expect(page.getByRole('button', { name: 'Copy MAC address 3c:ef:8c:00:01:0e' })).toBeVisible();

  await page.keyboard.press('ControlOrMeta+z');
  await expect(rowOf(other, 'Gate B')).toBeVisible({ timeout: 2_000 });
  await expect(page.getByText(/^Camera 1, Gate B\b/)).toBeVisible();
  await other.close();
});

test('the sentence for a ticket is copied with one press, and the arrows walk on', async ({ page, context }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: backend.url });
  const { rows } = await list({ q: 'Attic 3' });
  await open(page, `/cameras/c/${rows[0]?.device_id}`);
  await page.getByRole('button', { name: 'Copy: The sentence' }).click();
  const copied = await page.evaluate(() => navigator.clipboard.readText());
  // What it says of the state may have changed since: the monitoring asks it.
  expect(copied).toMatch(/^Camera 15, Attic 3\b.* Building B\. On ATTIC-B port 3 \(list, today\), hangs on SW-B2 Gi1\/0\/12\.$/);
  await page.getByRole('button', { name: /^The one after: Attic 4/ }).click();
  await expect(page.getByText(/^Camera 16, Attic 4\b/)).toBeVisible();
  await page.getByRole('button', { name: /^The one before: Attic 3/ }).click();
  await expect(page.getByText(/^Camera 15, Attic 3\b/)).toBeVisible();
});

test('ports read off a box are pasted beside its cameras', async ({ page }) => {
  const boxes = await rpc<{ device_id: string; what: string }[]>('cameras.switches');
  const box = boxes.find((one) => one.what === 'box');
  await open(page, `/cameras?box=${box?.device_id}`);
  const dialog = page.getByRole('dialog', { name: 'Ports of ATTIC-B' });
  const first = dialog.getByRole('textbox').first();
  await pasteInto(first, '21\n22\n');
  await dialog.getByRole('button', { name: 'Save' }).click();
  await expect(dialog).toBeHidden();
  // Under the heading of the box only the port is said.
  await expect(grid(page).getByText(/^port 21 \(/)).toBeVisible();
  await page.keyboard.press('ControlOrMeta+z');
  await expect(grid(page).getByText(/^port 21 \(/)).toHaveCount(0);
});

test('a selection keeps its name, and gets its place with one dialog', async ({ page }) => {
  await open(page, '/cameras');
  await page.getByRole('button', { name: 'Cameras', exact: true }).click();
  await page.getByRole('menuitem', { name: 'Select by a list…' }).click();
  const paste = page.getByRole('dialog', { name: 'Select by a list' });
  await paste.getByLabel('The list').fill('Hall 1\n192.0.2.142\n29\nnobody at all');
  await paste.getByRole('button', { name: 'Select them' }).click();
  await expect(paste.getByRole('listitem').filter({ hasText: 'nobody at all' })).toBeVisible();
  await paste.getByRole('button', { name: 'Close' }).last().click();
  await expect(page.getByText('3 selected', { exact: true })).toBeVisible();

  await page.getByRole('button', { name: 'Place…' }).click();
  const place = page.getByRole('dialog', { name: 'Where do they hang?' });
  await place.getByLabel('Switch or box').selectOption({ label: 'Another one, not in the list …' });
  await place.getByLabel('Name of the switch there').fill('HALL-BOX');
  await place.getByLabel('Building').fill('Hall');
  await place.getByRole('button', { name: 'Save' }).click();
  await expect(place).toBeHidden();
  await expect(rowOf(page, 'Hall 2').getByRole('link')).toHaveAttribute('title', /HALL-BOX/);

  await page.getByRole('button', { name: 'Keep…' }).click();
  const keep = page.getByRole('dialog', { name: 'Keep this by name' });
  await keep.getByLabel('Name').fill('hall round');
  await page.keyboard.press('Enter');
  await expect(keep).toBeHidden();
  await page.getByRole('button', { name: 'hall round', exact: true }).click();
  await expect(page.getByText('3 of 40 cameras')).toBeVisible();
});

test('the export is the list as it stands, and no name in it is a program', async ({ page }) => {
  await jobDone(
    rpc,
    await rpc('cameras.add', { rows: [{ row: 1, name: '=1+1', number: 900 }], how: 'typed' }),
  );
  await open(page, '/cameras?q=900');
  await expect(rowOf(page, '=1+1')).toBeVisible();
  const file = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Cameras', exact: true }).click();
  await page.getByRole('menuitem', { name: 'Export' }).click();
  const text = await readFile(await (await file).path(), 'utf8');
  const lines = text.replace('\uFEFF', '').trim().split('\r\n');
  expect(lines[0]).toBe('No.,Name,State,Building,Switch and port,Address');
  expect(lines).toHaveLength(2);
  expect(lines[1]).toContain("900,'=1+1,");
  expect(lines[1]).toContain('Not known');
});

test('a name that wants to be code stands there as a name', async ({ page }) => {
  const name = '<img src=x onerror="document.title=1">';
  await jobDone(rpc, await rpc('cameras.add', { rows: [{ row: 1, name, number: 901 }], how: 'typed' }));
  await open(page, '/cameras?q=901');
  await expect(grid(page).getByRole('link', { name })).toBeVisible();
  await grid(page).getByRole('link', { name }).click();
  await expect(page.getByText(/^Camera 901, <img src=x/).first()).toBeVisible();
  expect(await page.title()).not.toBe('1');
  expect(await page.locator('main img').count()).toBe(0);
});

test('an address with a login is kept without it, and the page says so', async ({ page }) => {
  const { rows } = await list({ q: 'Yard B' });
  await open(page, `/cameras/c/${rows[0]?.device_id}?edit=1`);
  const form = page.getByRole('dialog', { name: 'Edit Yard B' });
  await form.getByLabel('Address', { exact: true }).fill(`rtsp://someone:${MARKED.password}@192.0.2.104/live`);
  await form.getByRole('button', { name: 'Save' }).click();
  await expect(page.getByText('The login in the address was not kept')).toBeVisible();
  const after = await list({ q: 'Yard B' });
  expect(JSON.stringify(after)).not.toContain(MARKED.password);
});

test('on a narrow window each camera is a card, and nothing reaches over the edge', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await open(page, '/cameras');
  const card = page.getByRole('listitem').filter({ hasText: 'Attic 3' });
  await expect(card).toContainText('ATTIC-B port 3');
  for (const route of ['/cameras', '/cameras/first', `/cameras/c/${(await list({ q: 'Attic 3' })).rows[0]?.device_id}`]) {
    await open(page, route);
    await expect(page.locator('main')).toBeVisible();
    // Of the page itself: the bar above it belongs to the whole program.
    const over = await page.evaluate(() => {
      const main = document.querySelector('main');
      const edge = main?.getBoundingClientRect().right ?? 0;
      const scrolls = (element: Element): boolean => {
        for (let at = element.parentElement; at && at !== main; at = at.parentElement) {
          if (['auto', 'scroll', 'hidden'].includes(getComputedStyle(at).overflowX)) return true;
        }
        return false;
      };
      return [...(main?.querySelectorAll('*') ?? [])]
        .filter((one) => one.getBoundingClientRect().right > edge + 1 && !scrolls(one))
        .map((one) => `${one.tagName} ${one.textContent?.slice(0, 40)}`);
    });
    expect(over, route).toEqual([]);
  }
});

test('a thousand more cameras are listed, found and walked through without waiting', async ({ page }) => {
  const rows = Array.from({ length: 1_000 }, (_, index) => ({
    row: index + 1,
    name: `Site ${index + 1}`,
    address: `198.51.${Math.floor(index / 250)}.${(index % 250) + 1}`,
    hangs_on: 'ATTIC-B',
  }));
  await jobDone(rpc, await rpc('cameras.add', { rows, how: 'import' }));
  await open(page, '/cameras?by=none');
  await expect(page.getByText(/^1.042 cameras$/).first()).toBeVisible();
  // Only what can be seen is in the page.
  expect(await grid(page).getByRole('row').count()).toBeLessThan(120);
  const begun = Date.now();
  await page.getByRole('searchbox', { name: 'Search cameras' }).fill('site 777');
  await expect(rowOf(page, 'Site 777')).toBeVisible();
  expect(Date.now() - begun).toBeLessThan(2_000);
});
