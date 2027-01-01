/**
 * A list somebody kept in a workbook, pasted: what it would do, one answer for
 * all rows alike, writing it in one step and taking it back. Then *Place* in
 * the screens that are about devices, and the phone in front of a closet.
 * Against a real engine.
 */

import { expect, test, type Page } from '@playwright/test';
import { goTo, openApp, watchConsole, type ConsoleWatch } from './support/app';
import { startBackend, type Backend } from './support/backend';
import { type Campus, listOfTheAttics, seedCampus } from './support/places';
import { rpcFor, type Rpc } from './support/seed';

test.describe.configure({ timeout: 120_000 });

interface OfRow {
  ref?: string;
  place?: { path: { name: string }[] };
  on?: { name: string; port?: string; way: string };
}
interface ThingRow {
  ref: string;
  name: string;
  kind: string;
  place?: { name: string };
}

let backend: Backend;
let rpc: Rpc;
let campus: Campus;
let console: ConsoleWatch;

test.beforeEach(async ({ page, request }) => {
  backend = await startBackend({ uiDir: 'dist' });
  rpc = rpcFor(request, backend);
  campus = await seedCampus(rpc);
  console = watchConsole(page);
});
test.afterEach(async () => {
  await backend?.stop();
});

const things = async () => (await rpc<{ rows: ThingRow[] }>('places.contents', { limit: 500 })).rows;
const named = async (name: string) => (await things()).find((row) => row.name === name);
const of = async (params: object) => (await rpc<{ rows: OfRow[] }>('places.of', params)).rows[0];
const way = (row: OfRow | undefined) => row?.place?.path.map((part) => part.name).join(' / ');
const steps = async () => (await rpc<{ rows: { title: string }[] }>('places.history', {})).rows;
const id = (tmp: string) => (campus.places[tmp] ?? '').replace('place:', '');
const toast = (page: Page, text: string | RegExp) => page.getByRole('region', { name: /notifications/i }).getByText(text).first();
const pick = async (page: Page, text: string) => {
  const field = page.getByRole('combobox', { name: 'Place' });
  await field.fill(text);
  await expect(page.getByRole('option').filter({ visible: true }).first()).toBeVisible();
  await field.press('Enter');
};
/** Whatever can be read or pressed and stands out of the page on the right. */
const outside = (page: Page) =>
  page.evaluate(() => {
    const edge = document.documentElement.clientWidth;
    return [...(document.querySelector('main') ?? document).querySelectorAll<HTMLElement>('button, input, a, h1, h2, h3, p')]
      .filter((one) => one.offsetParent !== null && !one.closest('table'))
      .filter((one) => one.getBoundingClientRect().right > edge + 1)
      .map((one) => one.outerHTML.slice(0, 120));
  });

test('forty rows are read, answered once and written by keyboard alone, and Undo takes all of it back', async ({ page }) => {
  await openApp(page, '/places/paste', { backend });
  const before = (await steps()).length;
  await expect(page.getByRole('textbox', { name: 'The list' })).toBeFocused();
  await page.getByRole('textbox', { name: 'The list' }).fill(listOfTheAttics());
  const began = Date.now();
  await page.keyboard.press('ControlOrMeta+Enter');

  // Two name a switch there is none of, and two cameras hang on those two.
  await expect(page.getByRole('heading', { name: '36 new, 4 wait for 1 answer' })).toBeVisible();
  await expect(page.getByRole('grid').locator('tbody tr')).toHaveCount(4);
  const answer = page.getByRole('button', { name: /Write “core” down as a new switch/ });
  for (let n = 0; n < 40 && !(await answer.evaluate((one) => one === document.activeElement)); n++) await page.keyboard.press('Tab');
  await expect(answer).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('button', { name: 'Write 40' })).toBeEnabled();
  await page.keyboard.press('ControlOrMeta+Enter');
  await expect(toast(page, '40 rows are written')).toBeVisible();
  const took = Date.now() - began;
  test.info().annotations.push({ type: 'time', description: `a list of forty: ${took} ms` });
  expect(took).toBeLessThan(60_000);

  // The building of a camera is where its row said, and behind it is the switch nobody can read.
  const camera = await named('CAM-03');
  expect(camera?.place?.name).toBe('Building B');
  expect((await of({ refs: [camera?.ref] }))?.on).toMatchObject({ name: 'POE-03', way: 'up' });
  const box = await named('POE-03');
  expect(way(await of({ refs: [box?.ref] }))).toBe('HQ / Building B / Attic 3');
  expect((await of({ refs: [box?.ref] }))?.on).toMatchObject({ name: 'SW-03', way: 'up' });
  expect(await steps()).toHaveLength(before + 1);

  await page.getByRole('button', { name: 'Undo' }).first().click();
  await expect(toast(page, 'Taken back')).toBeVisible();
  expect((await things()).filter((row) => /^(CAM|POE)-/.test(row.name))).toEqual([]);
  // The page does not go on saying that it is written, and it can be written once more.
  await expect(page.getByRole('heading', { name: '40 new' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Write 40' })).toBeEnabled();
  expect(console.messages).toEqual([]);
});

test('what is left open waits for its hour, and the same list can be gone on with', async ({ page }) => {
  await openApp(page, '/places/paste', { backend });
  await page.getByRole('textbox', { name: 'The list' }).fill(listOfTheAttics());
  await page.getByRole('button', { name: 'Read it' }).click();
  await page.getByRole('button', { name: 'Write 36, leave 4' }).click();
  await expect(toast(page, '36 rows are written')).toBeVisible();
  expect(await named('POE-01')).toBeDefined();
  expect(await named('POE-19')).toBeUndefined();

  await openApp(page, '/places', { backend });
  await expect(page.getByRole('status').filter({ hasText: '4 rows wait for an answer' })).toBeVisible();
  await page.getByRole('button', { name: 'Paste a list' }).first().click();
  const waits = page.getByRole('list', { name: 'Lists that wait' });
  await expect(waits).toContainText('4 rows wait for an answer');
  await waits.getByRole('button', { name: 'Go on' }).click();
  await page.getByRole('textbox', { name: /Another/ }).or(page.getByRole('combobox', { name: /Another/ })).first().fill('SW-20');
  await page.getByRole('button', { name: 'Take it' }).click();
  await page.getByRole('button', { name: 'Write 4' }).click();
  await expect(toast(page, '4 rows are written')).toBeVisible();
  const box = await named('POE-19');
  expect((await of({ refs: [box?.ref] }))?.on).toMatchObject({ name: 'SW-20' });
  // Nothing of the first thirty-six was written a second time.
  expect((await things()).filter((row) => /^POE-/.test(row.name))).toHaveLength(20);
  expect(console.messages).toEqual([]);
});

test('a column with passwords is held back: not on the page, not in the record', async ({ page }) => {
  await openApp(page, '/places/paste', { backend });
  await page.getByRole('textbox', { name: 'The list' }).fill('Name\tType\tBuilding\tPassword\nCAM-90\tcamera\tBuilding B\tnot-a-real-9Kq7\n');
  await page.getByRole('button', { name: 'Read it' }).click();
  await page.getByRole('button', { name: /^Show all/ }).click();
  await expect(page.getByRole('grid')).toContainText('CAM-90');
  expect(await page.content()).not.toContain('not-a-real-9Kq7');
  await page.getByRole('button', { name: 'Write 1' }).click();
  await expect(toast(page, /written/)).toBeVisible();
  for (const answer of [await things(), await steps(), await rpc('audit.list', {})]) {
    expect(JSON.stringify(answer)).not.toContain('not-a-real-9Kq7');
  }
  expect(console.messages).toEqual([]);
});

test('what a spreadsheet puts on the clipboard, and the files it saves, are read', async ({ page }) => {
  await openApp(page, '/places/paste', { backend });
  const rows = page.getByRole('grid').locator('tbody tr');
  const all = () => page.getByRole('button', { name: /^Show all/ }).click();
  // Tabs and CRLF, a cell with a line break and a quotation mark in it, and an empty line at the end.
  await page.getByRole('textbox', { name: 'The list' }).evaluate((field) => {
    const data = new DataTransfer();
    data.setData('text/plain', 'Name\tType\tBuilding\tNotes\r\nPOE-61\tunmanaged switch\tBuilding B\t"above the door,\nbehind the ""blue"" panel"\r\nPOE-62\tunmanaged switch\tBuilding C\t\r\n\r\n');
    data.setData('text/html', '<table><tr><td>Name</td></tr></table>');
    field.dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }));
  });
  await expect(page.getByRole('button', { name: 'Write 2' })).toBeVisible();
  await all();
  await expect(rows.filter({ hasText: 'POE-61' })).toContainText('behind the "blue" panel');

  const list = 'Name;Type;Building\r\nPOE-63;unmanaged switch;Gebäude Süd\r\n';
  const files = [
    { name: 'list.csv', mimeType: 'text/csv', buffer: Buffer.from('\ufeff' + list, 'utf8') },
    { name: 'list.txt', mimeType: 'text/plain', buffer: Buffer.from('\ufeff' + list.replaceAll(';', '\t'), 'utf16le') },
    { name: 'old.csv', mimeType: 'text/csv', buffer: Buffer.from(list, 'latin1') },
  ];
  for (const file of files) {
    await page.getByRole('button', { name: 'Another list' }).click();
    await page.locator('input[type=file]').setInputFiles(file);
    await expect(page.getByText(file.name, { exact: true })).toBeVisible();
    await expect(page.getByRole('button', { name: 'Write 1' })).toBeVisible();
    await all();
    await expect(rows.filter({ hasText: 'POE-63' })).toContainText('Gebäude Süd');
  }
  expect(console.messages).toEqual([]);
});

test('a list with codes waits for the master password, which the page itself asks for', async ({ page }) => {
  await rpc('vault.set_password', { new: 'a long enough one' });
  await openApp(page, '/places/paste', { backend });
  await rpc('vault.lock', {});
  const question = page.getByRole('dialog').filter({ has: page.getByRole('textbox', { name: 'Master password' }) });
  await expect(question).toBeVisible();
  await question.getByRole('button', { name: /without/i }).click();
  await expect(question).toBeHidden();
  await page.getByRole('textbox', { name: 'The list' }).fill('Name\tType\tBuilding\tPIN\nCAM-91\tcamera\tBuilding B\t4711-9Kq7\n');
  await page.getByRole('button', { name: 'Read it' }).click();
  // Held back until somebody says where it goes: to the vault, which is locked.
  await page.getByRole('button', { name: /^Show all/ }).click();
  const column = page.getByRole('combobox', { name: 'PIN is' });
  await column.selectOption(await column.locator('option', { hasText: 'To the vault' }).first().getAttribute('value'));
  await expect(page.getByText(/the vault is locked/)).toBeVisible();
  await expect(page.getByRole('button', { name: 'Write 1' })).toBeDisabled();
  await page.getByRole('alert').getByRole('button', { name: 'Unlock…' }).click();
  await question.getByRole('textbox', { name: 'Master password' }).fill('a long enough one');
  await page.keyboard.press('Enter');
  await expect(question).toBeHidden();
  await page.getByRole('button', { name: 'Write 1' }).click();
  await expect(toast(page, '1 row is written')).toBeVisible();
  expect(await page.content()).not.toContain('4711-9Kq7');
  expect(console.messages).toEqual([]);
});

test('a list in which a forgotten name stands is let go, says so, and another can be pasted', async ({ page }) => {
  await rpc('places.apply', { title: 'A computer', ops: [{ op: 'gear.save', kind: 'computer', name: 'PC Ann Miller', place: campus.places.b }] });
  await openApp(page, '/places/paste', { backend });
  await page.getByRole('textbox', { name: 'The list' }).fill('Name\tType\tBuilding\nPC Ann Miller\tcomputer\tBuilding C\nPC-7\tcomputer\tBuilding C\n');
  await page.getByRole('button', { name: 'Read it' }).click();
  await expect(page.getByRole('button', { name: /^Write/ })).toBeVisible();
  const gone = await rpc<{ lists?: number }>('places.forget', { ref: 'PC Ann Miller', what: 'name' });
  expect(gone.lists).toBe(1);
  await page.reload();
  await expect(page.getByText('Paste it again without that text.')).toBeVisible();
  expect(await page.content()).not.toContain('Miller');
  await page.getByRole('button', { name: 'Paste it again' }).click();
  await expect(page.getByRole('textbox', { name: 'The list' })).toHaveValue('');
  expect(console.messages.filter((one) => !/409|Conflict/.test(one))).toEqual([]);
});

test('a question leads to its row in a list of more than a thousand, in whatever part that is', async ({ page }) => {
  const rows = ['Name\tType\tBuilding\tUplink'];
  for (let n = 1; n <= 1300; n++) {
    // Empty lines are no rows, and have their number all the same.
    if (n % 20 === 0) rows.push('');
    rows.push(`CAM-${n}\tcamera\tBuilding B\t${n === 1100 ? 'SW-99' : 'SW-01'}`);
  }
  await openApp(page, '/places/paste', { backend });
  await page.getByRole('textbox', { name: 'The list' }).fill(rows.join('\n'));
  await page.getByRole('button', { name: 'Read it' }).click();
  await expect(page.getByRole('heading', { name: /1 waits for 1 answer/ })).toBeVisible({ timeout: 30_000 });
  await page.getByRole('button', { name: /^Show all/ }).click();
  await expect(page.getByRole('grid').locator('tbody tr')).toHaveCount(500);
  await page.getByRole('button', { name: 'row 1156' }).click();
  // Two more parts are read for it, each as long as the whole list on a slow machine.
  await expect(page.locator('[data-at="1156:-1"]')).toBeFocused({ timeout: 30_000 });
  expect(console.messages).toEqual([]);
});

test('a device that was said to need no place can be given back to those without one', async ({ page }) => {
  const ref = `gear:dev:${campus.devices['SW-20']}`;
  await rpc('places.set', { things: [ref], to: { nowhere: 'virtual' } });
  await openApp(page, `/devices/${campus.devices['SW-20']}`, { backend });
  await expect(page.getByText(/No place needed/)).toBeVisible();
  await page.getByRole('button', { name: /^(Edit|More)/ }).first().click();
  await page.getByRole('menuitem', { name: /^Edit/ }).or(page.getByRole('dialog')).first().click();
  await page.getByRole('dialog').getByRole('button', { name: 'Clear the place' }).click();
  await page.getByRole('dialog').getByRole('button', { name: /^Save/ }).last().click();
  await expect(page.getByText('Place not set')).toBeVisible();
  expect(await of({ refs: [ref] })).not.toHaveProperty('nowhere');
  expect(console.messages).toEqual([]);
});

test('Devices says where each one is, and puts a selection into a place', async ({ page }) => {
  await rpc('places.apply', { title: 'Uplink', ops: [{ op: 'cable.connect', a: 'SW-15 Gi1/0/48', b: 'SW-01 Gi1/0/7' }] });
  await openApp(page, '/devices', { backend });
  const row = (name: string) => page.getByRole('table', { name: 'Devices' }).locator('tbody tr').filter({ has: page.getByText(name, { exact: true }) });
  await expect(row('SW-01')).toContainText('Building B / … / Closet 2A');
  await expect(row('SW-15')).toContainText('SW-01 ');
  for (const name of ['SW-15', 'SW-16']) await row(name).getByRole('checkbox').check();
  await page.getByRole('button', { name: 'Place…' }).click();
  await pick(page, 'Closet 2B');
  await page.getByRole('dialog').getByRole('button', { name: /^Place/ }).click();
  await expect(row('SW-16')).toContainText('Closet 2B');
  expect(way(await of({ device_ids: [campus.devices['SW-15']] }))).toBe('HQ / Building B / Floor 2 / Closet 2B');
  expect(console.messages).toEqual([]);
});

test('a device’s page says where it is and what it hangs on, and sets a place that is not set', async ({ page }) => {
  await rpc('places.apply', { title: 'Uplink', ops: [{ op: 'cable.connect', a: 'SW-04 Gi1/0/48', b: 'SW-01 Gi1/0/7' }] });
  await openApp(page, `/devices/${campus.devices['SW-20']}`, { backend });
  await expect(page.getByText('Place not set')).toBeVisible();
  await page.getByRole('button', { name: 'Set the place' }).click();
  await pick(page, 'Closet 2A');
  await page.keyboard.press('Enter');
  await expect(page.getByText('Place not set')).toBeHidden();
  await expect(page.getByRole('link', { name: 'Building B / Floor 2 / Closet 2A' })).toBeVisible();
  await goTo(page, `/devices/${campus.devices['SW-04']}`);
  await expect(page.getByRole('link', { name: /^SW-01/ })).toBeVisible();
  await page.getByRole('link', { name: 'Building B / Floor 2 / Closet 2B' }).click();
  await expect(page.getByRole('heading', { name: 'Closet 2B' }).first()).toBeVisible();
  expect(console.messages).toEqual([]);
});

test('a device is added with its place, and a list of devices with a place for each', async ({ page }) => {
  await openApp(page, '/devices', { backend });
  await page.getByRole('button', { name: 'Add device' }).first().click();
  const form = page.getByRole('dialog', { name: 'Add device' });
  await form.getByRole('textbox', { name: 'Name', exact: true }).fill('SW-41');
  await form.getByRole('textbox', { name: 'Address' }).fill('10.20.0.51');
  await pick(page, 'Building D');
  await form.getByRole('button', { name: 'Add device' }).click();
  // The form is called otherwise once the device is there; its place is written after that.
  await expect(toast(page, 'SW-41 is in Building D')).toBeVisible();
  await expect(page.getByRole('dialog')).toBeHidden();
  expect(way(await of({ device_ids: [(await rpc<{ id: string }>('devices.get', { id: 'SW-41' })).id] }))).toMatch(/Building D$/);

  await page.getByRole('button', { name: 'Import' }).first().click();
  await page
    .getByRole('textbox', { name: 'Devices to import' })
    .fill('name,address,place\nSW-42,10.20.0.52,Building B / Floor 2 / Closet 2A\nSW-43,10.20.0.53,Building E\nSW-44,10.20.0.54,Building E\n');
  await expect(page.getByText(/Makes 1 place: .*Building E/)).toBeVisible();
  const before = (await steps()).length;
  await page.getByRole('button', { name: 'Import 3 devices' }).click();
  await expect(toast(page, '3 devices are in their places')).toBeVisible();
  expect(await steps()).toHaveLength(before + 1);
  const ids = await Promise.all(['SW-42', 'SW-43', 'SW-44'].map(async (name) => (await rpc<{ id: string }>('devices.get', { id: name })).id));
  const rows = (await rpc<{ rows: OfRow[] }>('places.of', { device_ids: ids })).rows;
  expect(rows.map(way).map((one) => one?.split(' / ').at(-1))).toEqual(['Closet 2A', 'Building E', 'Building E']);
  expect(console.messages).toEqual([]);
});

test('forty switches pasted in Places and then added to Devices are forty, with their place and what they hang on', async ({ page }) => {
  const names = Array.from({ length: 40 }, (_, n) => `EDGE-${n + 1}`);
  await openApp(page, '/places/paste', { backend });
  await page.getByRole('textbox', { name: 'The list' }).fill(['Name\tType\tBuilding\tRoom\tUplink\tPort', ...names.map((name, n) => `${name}\tswitch\tBuilding C\tAttic ${n % 4}\tSW-01\tGi1/0/${n + 1}`)].join('\n'));
  await page.getByRole('button', { name: 'Read it' }).click();
  await page.getByRole('button', { name: 'Write 40' }).click();
  await expect(toast(page, '40 rows are written')).toBeVisible();
  const box = await named('EDGE-7');

  await goTo(page, '/devices');
  await page.getByRole('button', { name: 'Import' }).first().click();
  // Another building for one of them; the last one says none and keeps its own.
  const place = (n: number) => (n === 0 ? 'Building D' : n === 39 ? '' : `HQ / Building C / Attic ${n % 4}`);
  await page.getByRole('textbox', { name: 'Devices to import' }).fill(['name,address,place', ...names.map((name, n) => `${name.toLowerCase()},10.77.0.${n + 1},${place(n)}`)].join('\n'));
  await expect(page.getByText(/40 are written down in Places already/)).toBeVisible();
  const before = (await steps()).length;
  await page.getByRole('button', { name: 'Import 40 devices' }).click();
  await expect(toast(page, '40 devices were written down in Places already, and are those now.')).toBeVisible();
  expect(await steps()).toHaveLength(before + 1);
  const all = (await things()).filter((row) => /^edge-/i.test(row.name));
  expect(all).toHaveLength(40);
  const where = async (name: string) => of({ device_ids: [(await rpc<{ id: string }>('devices.get', { id: name })).id] });
  expect(way(await where('edge-7'))).toMatch(/Building C \/ Attic 2$/);
  expect((await where('edge-7'))?.on).toMatchObject({ name: 'SW-01' });
  expect(way(await where('edge-1'))).toMatch(/Building D$/);
  expect(way(await where('edge-40'))).toMatch(/Attic 3$/);
  // The record is the one of before, and everything that names it still finds it.
  expect(way(await of({ refs: [box?.ref] }))).toMatch(/Attic 2$/);

  // And the other way round: the same list says that nothing is left to write.
  await goTo(page, '/places/paste');
  await page.getByRole('textbox', { name: 'The list' }).fill(['Name\tType\tBuilding\tRoom', ...names.slice(1).map((name, n) => `${name}\tswitch\tBuilding C\tAttic ${(n + 1) % 4}`)].join('\n'));
  await page.getByRole('button', { name: 'Read it' }).click();
  await expect(page.getByRole('heading', { name: '39 the same' })).toBeVisible();
  expect(console.messages).toEqual([]);
});

test('on a telephone one finds the switch behind a camera and its closet, and writes down where a thing is', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await rpc('places.apply', {
    title: 'A camera',
    ops: [
      { op: 'gear.save', tmp: 'cam', kind: 'camera', name: 'CAM-01', place: campus.places.b },
      { op: 'cable.connect', a: 'tmp:cam', b: 'ATTIC-B 3' },
    ],
  });
  await openApp(page, '/places', { backend, navCollapsed: true });
  await page.getByRole('link', { name: /Find, large/ }).click();
  const field = page.getByRole('searchbox');
  await expect(field).toBeFocused();
  await field.fill('cam-01');
  await expect(page.getByRole('listitem').filter({ hasText: 'CAM-01' })).toContainText('Hangs on ATTIC-B');
  await field.fill('attic');
  const box = page.getByRole('listitem').filter({ hasText: 'ATTIC-B' });
  await expect(box).toContainText('Closet 2A');
  expect(await outside(page)).toEqual([]);
  await box.getByRole('link').click();
  await expect(page.getByRole('heading', { name: 'Closet 2A' })).toBeVisible();
  await expect(page.getByText('K 114, at the porter')).toBeVisible();
  await expect(page.getByRole('link', { name: 'Call Sara Lindt' })).toHaveAttribute('href', /^tel:\+491515550100$/);
  expect(await outside(page)).toEqual([]);

  await goTo(page, '/go/find?q=sw-20');
  await page.getByRole('button', { name: 'Set' }).click();
  await pick(page, 'Closet 2B');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('listitem').filter({ hasText: 'SW-20' })).toContainText('Closet 2B');
  // Everything one presses there is as large as a thumb.
  const low = await page.locator('button:visible, a:visible').evaluateAll((all) => all.filter((one) => one.getBoundingClientRect().height < 44).map((one) => one.outerHTML.slice(0, 90)));
  expect(low).toEqual([]);
  expect(console.messages).toEqual([]);
});

test('a list is read and written on a telephone too, where a row is a block', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await openApp(page, `/places/paste?in=place:${id('c')}`, { backend, navCollapsed: true });
  await page.getByRole('textbox', { name: 'The list' }).fill('Name\tType\tUplink\nPOE-50\tunmanaged switch\tSW-08\n');
  await page.getByRole('button', { name: 'Read it' }).click();
  await expect(page.getByRole('button', { name: 'Write 1' })).toBeVisible();
  expect(await outside(page)).toEqual([]);
  await page.getByRole('button', { name: 'Write 1' }).click();
  await expect(toast(page, '1 row is written')).toBeVisible();
  expect((await named('POE-50'))?.place?.name).toBe('Building C');
  expect(console.messages).toEqual([]);
});
