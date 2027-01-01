/**
 * Places against a real engine: the first evening (forty switches and their
 * buildings), a switch nobody can read, a closet's page, its codes, moving,
 * the history and taking back.
 */

import { readFile } from 'node:fs/promises';
import { expect, test, type Page } from '@playwright/test';
import { openApp, watchConsole, type ConsoleWatch } from './support/app';
import { startBackend, type Backend } from './support/backend';
import { seedCampus, seedSwitches, type Campus } from './support/places';
import { rpcFor, type Rpc } from './support/seed';

test.describe.configure({ timeout: 120_000 });

interface ThingRow {
  name: string;
  kind: string;
  device_id?: string;
  place?: { ref: string; name: string };
}
const contents = async (rpc: Rpc): Promise<ThingRow[]> =>
  (await rpc<{ rows: ThingRow[] }>('places.contents', { limit: 500 })).rows;
const steps = async (rpc: Rpc) => (await rpc<{ rows: { step: number; title: string }[] }>('places.history', {})).rows;

const dialog = (page: Page) => page.getByRole('dialog');
const toast = (page: Page, text: string | RegExp) => page.getByRole('region', { name: /notifications/i }).getByText(text).first();

test.describe('the first evening', () => {
  let backend: Backend;
  let rpc: Rpc;
  let console: ConsoleWatch;

  test.beforeEach(async ({ page, request }) => {
    backend = await startBackend({ uiDir: 'dist' });
    rpc = rpcFor(request, backend);
    await seedSwitches(rpc, 40);
    console = watchConsole(page);
  });
  test.afterEach(async () => {
    await backend?.stop();
  });

  test('forty switches get their buildings in under a minute by keyboard alone, as one step that Undo takes back', async ({ page }) => {
    await openApp(page, '/places', { backend });
    await expect(page.getByText('Your 40 devices have no place yet')).toBeVisible();
    await page.getByRole('link', { name: /Set buildings/ }).focus();
    const began = Date.now();
    await page.keyboard.press('Enter');
    await expect(page.getByRole('combobox', { name: /SW-01/ })).toBeFocused();
    // Two buildings, as somebody types: a word, Enter, and Enter for each that
    // is in the same one; at a slow eight keys a second.
    const key = { delay: 125 };
    await page.keyboard.type('Building B', key);
    for (let n = 0; n < 25; n++) await page.keyboard.press('Enter', key);
    await page.keyboard.type('Building C', key);
    for (let n = 0; n < 15; n++) await page.keyboard.press('Enter', key);
    await page.keyboard.press('ControlOrMeta+Enter');
    await expect(toast(page, /40/)).toBeVisible();
    const took = Date.now() - began;
    test.info().annotations.push({ type: 'time', description: `keyboard: ${took} ms` });
    expect(took).toBeLessThan(60_000);

    const rows = await contents(rpc);
    expect(rows.filter((row) => row.place?.name === 'Building B')).toHaveLength(25);
    expect(rows.filter((row) => row.place?.name === 'Building C')).toHaveLength(15);
    expect(await steps(rpc)).toHaveLength(1);

    await page.getByRole('button', { name: 'Undo' }).first().click();
    await expect(toast(page, 'Taken back')).toBeVisible();
    expect((await contents(rpc)).filter((row) => row.place)).toEqual([]);
    expect(console.messages).toEqual([]);
  });

  test('the row one types in stays in sight, also where only a part of many rows is drawn', async ({ page }) => {
    await seedSwitches(rpc, 160, {}, 41);
    await openApp(page, '/places/set', { backend });
    await expect(page.getByRole('combobox', { name: /SW-01/ })).toBeFocused();
    await page.keyboard.type('Building B');
    for (let n = 0; n < 30; n++) {
      await page.keyboard.press('Enter');
      await expect(page.locator('input:focus')).toBeInViewport({ ratio: 1 });
    }
  });

  test('a switch that comes or goes while the sheet is open is on it, or off it', async ({ page }) => {
    await openApp(page, '/places/set', { backend });
    await expect(page.getByRole('combobox', { name: /SW-01/ })).toBeFocused();
    await page.keyboard.type('Building B');
    await page.keyboard.press('Enter');
    await page.keyboard.press('Enter');
    await expect(page.getByRole('button', { name: 'Save 2' })).toBeVisible();
    await seedSwitches(rpc, 1, {}, 41);
    await page.getByRole('button', { name: /^1 new/ }).click();
    await expect(page.getByText('SW-41')).toBeAttached();
    await rpc('devices.delete', { ids: [(await contents(rpc)).find((row) => row.name === 'SW-02')?.device_id] });
    await expect(page.getByText(/1 thing that waited here is not in the list any more/)).toBeVisible();
    await page.getByRole('button', { name: 'Save 1' }).click();
    await expect(toast(page, 'SW-01: Building B')).toBeVisible();
    expect(console.messages).toEqual([]);
  });

  test('a row that somebody else changes after it was chosen says so before it is saved', async ({ page }) => {
    await openApp(page, '/places/set', { backend });
    await expect(page.getByRole('combobox', { name: /SW-01/ })).toBeFocused();
    await page.keyboard.type('Building B');
    await page.keyboard.press('Enter');
    await page.keyboard.press('Enter');
    await rpc('places.apply', {
      ops: [
        { op: 'place.save', tmp: 'c', kind: 'building', name: 'Building C' },
        { op: 'gear.put', ref: 'SW-01', place: 'tmp:c' },
      ],
    });
    const row = page.getByRole('row', { name: /SW-01/ });
    await expect(row).toContainText('was Building C');
    await expect(row).toContainText(/Its place was changed after you chose: This computer/);
    await expect(page.getByRole('region', { name: 'Save' })).toContainText('1 changed by somebody else after you chose');
    await expect(page.getByRole('row', { name: /SW-02/ })).not.toContainText('after you chose');
    await page.keyboard.press('ControlOrMeta+Enter');
    await expect(toast(page, /2 things/)).toBeVisible();
    expect((await contents(rpc)).find((one) => one.name === 'SW-01')?.place?.name).toBe('Building B');
    expect(console.messages).toEqual([]);
  });

  test('an answer that got lost is asked for again, and nothing is written twice', async ({ page }) => {
    await openApp(page, '/places/set', { backend });
    await page.getByRole('textbox', { name: 'Name of the switch' }).fill('ATTIC-B');
    await page.getByRole('button', { name: 'Add', exact: true }).click();
    // The engine writes it, and its answer does not arrive.
    let lost = 0;
    await page.route('**/api/rpc', async (route) => {
      const asked = route.request().postData() ?? '';
      if (lost > 0 || !asked.includes('places.apply') || asked.includes('dry_run')) return route.continue();
      lost += 1;
      await route.fetch();
      return route.abort();
    });
    await page.getByRole('button', { name: 'Save 1' }).click();
    await expect(toast(page, /^No answer/)).toBeVisible();
    await page.getByRole('button', { name: 'Try again' }).click();
    await expect(toast(page, 'ATTIC-B is written down')).toBeVisible();
    await expect(page.getByRole('button', { name: 'Save', exact: true })).toBeDisabled();
    expect(lost).toBe(1);
    expect((await contents(rpc)).filter((row) => row.name === 'ATTIC-B')).toHaveLength(1);
    expect(await steps(rpc)).toHaveLength(1);
  });

  test('forty switches get their buildings in under a minute with the mouse', async ({ page }) => {
    await openApp(page, '/places/set', { backend });
    await expect(page.getByRole('combobox', { name: /SW-01/ })).toBeVisible();
    const began = Date.now();
    const hand = async () => page.waitForTimeout(700);
    const select = (name: string) => page.getByRole('checkbox', { name: new RegExp(name) });
    const choose = async (first: string, last: string, building: string) => {
      await hand();
      await select(first).click();
      await hand();
      await select(last).scrollIntoViewIfNeeded();
      await select(last).click({ modifiers: ['Shift'] });
      await hand();
      const field = page.getByRole('combobox', { name: /^Place for \d+ rows$/ });
      await field.click();
      await page.keyboard.type(building, { delay: 125 });
      await hand();
      await page.getByRole('option').first().click();
    };
    await choose('SW-01', 'SW-12', 'Building B');
    await choose('SW-13', 'SW-40', 'Building C');
    await hand();
    await page.getByRole('button', { name: /^Save/ }).click();
    await expect(toast(page, /40/)).toBeVisible();
    const took = Date.now() - began;
    test.info().annotations.push({ type: 'time', description: `mouse: ${took} ms` });
    expect(took).toBeLessThan(60_000);
    const rows = await contents(rpc);
    expect(rows.filter((row) => row.place?.name === 'Building B')).toHaveLength(12);
    expect(rows.filter((row) => row.place?.name === 'Building C')).toHaveLength(28);
    expect(console.messages).toEqual([]);
  });

  test('a switch nobody can read is written down in one line, with what it hangs on', async ({ page }) => {
    await openApp(page, '/places/set', { backend });
    const line = page.getByRole('form', { name: 'A switch nobody can read' });
    await line.getByPlaceholder('Name, as on its label').fill('ATTIC-B');
    await page.keyboard.press('Tab');
    await page.keyboard.type('8');
    await page.keyboard.press('Tab');
    await page.keyboard.type('Building C');
    await page.keyboard.press('Enter');
    await line.getByPlaceholder(/^Hangs on/).fill('SW-01 Gi1/0/5');
    await page.keyboard.press('Enter');
    await expect(line.getByPlaceholder('Name, as on its label')).toHaveValue('');
    await page.getByRole('button', { name: /^Save/ }).click();
    await expect(page.getByRole('button', { name: 'Undo' }).first()).toBeVisible();
    const box = (await contents(rpc)).find((row) => row.name === 'ATTIC-B');
    expect(box).toMatchObject({ kind: 'unmanaged_switch', place: { name: 'Building C' } });
    const cables = await rpc<{ rows: { changes?: { ref: string; after?: { kind?: string } }[] }[]; changes?: { ref: string }[] }>(
      'places.history',
      { step: (await steps(rpc))[0]?.step },
    );
    expect((cables.changes ?? []).some((change) => change.ref.startsWith('cable:'))).toBe(true);
    expect(console.messages).toEqual([]);
  });

  test('a row that had to stay goes into the building that was made with the others', async ({ page }) => {
    await openApp(page, '/places/set', { backend });
    await expect(page.getByRole('combobox', { name: /SW-01/ })).toBeFocused();
    await page.keyboard.type('Building D');
    await page.keyboard.press('Enter');
    await page.getByRole('textbox', { name: 'Name of the switch' }).fill('ATTIC-B');
    await page.getByRole('combobox', { name: 'Place of the switch' }).fill('Building D');
    await page.keyboard.press('Enter');
    await page.keyboard.type('SW-0X 5');
    await page.keyboard.press('Enter');
    const row = page.getByRole('row', { name: /ATTIC-B/ });
    await expect(row).toContainText('No thing is called “SW-0X”');
    await page.keyboard.press('ControlOrMeta+Enter');
    await expect(toast(page, /SW-01/)).toBeVisible();
    await expect(row).not.toContainText('already');

    await row.getByRole('button', { name: 'Edit ATTIC-B' }).click();
    await page.getByRole('combobox', { name: 'Hangs on' }).fill('SW-02 5');
    await page.keyboard.press('Enter');
    await expect(row).toContainText('on SW-02 5');
    await page.keyboard.press('ControlOrMeta+Enter');
    await expect(toast(page, /ATTIC-B/)).toBeVisible();
    const inD = (await contents(rpc)).filter((thing) => thing.place?.name === 'Building D').map((thing) => thing.name);
    expect(inD.sort()).toEqual(['ATTIC-B', 'SW-01']);
    const { places } = await rpc<{ places: { name: string }[] }>('places.list');
    expect(places.filter((place) => place.name === 'Building D')).toHaveLength(1);
    expect(console.messages).toEqual([]);
  });

  test('a switch nobody can read hangs on another one of the same page, and takes the cable of an old one', async ({ page }) => {
    await openApp(page, '/places/set', { backend });
    const line = page.getByRole('form', { name: 'A switch nobody can read' });
    const write = async (name: string, ports: string, on: string) => {
      await line.getByPlaceholder('Name, as on its label').fill(name);
      await line.getByPlaceholder('Ports').fill(ports);
      await line.getByPlaceholder(/^Hangs on/).fill(on);
    };
    await write('ATTIC-A', '8', 'SW-01 Gi1/0/5');
    await page.keyboard.press('Enter');
    // What is on the page is suggested with its ports, and Ctrl+Enter takes the line along.
    await write('ATTIC-B', '5', 'attic-a 8');
    await expect(page.getByRole('option', { name: 'ATTIC-A 8' })).toBeVisible();
    await page.keyboard.press('ControlOrMeta+Enter');
    await expect(toast(page, /2 things/)).toBeVisible();
    expect((await contents(rpc)).filter((row) => row.name.startsWith('ATTIC')).map((row) => row.name)).toEqual(['ATTIC-A', 'ATTIC-B']);

    // Another one stands there now, and hangs on the cable that is there.
    await write('ATTIC-C', '8', 'SW-01 Gi1/0/5');
    await page.keyboard.press('Enter');
    await page.getByRole('button', { name: 'It is that cable: its other end was plugged in here' }).click();
    await expect(page.getByText(/has a cable/)).toHaveCount(0);
    await page.getByRole('button', { name: 'Save 1' }).click();
    await expect(toast(page, /ATTIC-C/)).toBeVisible();
    const [last] = await steps(rpc);
    const { changes } = await rpc<{ changes?: { ref: string; before?: object; after?: object }[] }>('places.history', { step: last?.step });
    // The old cable was moved: no second one was made.
    expect((changes ?? []).filter((change) => change.ref.startsWith('cable:')).map((change) => change.before !== undefined)).toEqual([true]);
    expect(console.messages).toEqual([]);
  });
});

test('the first day with nothing but switches nobody can read, without touching the mouse', async ({ page, request }) => {
  const backend = await startBackend({ uiDir: 'dist' });
  try {
    const rpc = rpcFor(request, backend);
    await openApp(page, '/places', { backend });
    await page.getByRole('button', { name: 'Write switches down' }).press('Enter');
    const name = page.getByRole('textbox', { name: 'Name of the switch' });
    const on = page.getByRole('combobox', { name: 'Hangs on' });
    for (const [box, building] of [['BOX-1', 'Library'], ['BOX-2', ''], ['BOX-3', 'Science block']]) {
      await expect(name).toBeFocused();
      await page.keyboard.type(box ?? '');
      await page.keyboard.press('Tab');
      await page.keyboard.type('8');
      await page.keyboard.press('Tab');
      await page.keyboard.type(building ?? '');
      await page.keyboard.press('Enter');
      await expect(on).toBeFocused();
      if (box !== 'BOX-1') await page.keyboard.type('BOX-1');
      await page.keyboard.press('Enter');
    }
    await expect(name).toBeFocused();
    await page.keyboard.press('ControlOrMeta+Enter');
    await expect(toast(page, '3 things have their place')).toBeVisible();
    expect((await contents(rpc)).map((row) => `${row.name} ${row.place?.name}`).sort()).toEqual([
      'BOX-1 Library',
      'BOX-2 Library',
      'BOX-3 Science block',
    ]);
  } finally {
    await backend.stop();
  }
});

test.describe('a campus', () => {
  let backend: Backend;
  let rpc: Rpc;
  let campus: Campus;
  let console: ConsoleWatch;
  const pageOf = (tmp: string, rest = '') => `/places/p/${(campus.places[tmp] ?? '').replace('place:', '')}${rest}`;

  test.beforeEach(async ({ page, request }) => {
    backend = await startBackend({ uiDir: 'dist' });
    rpc = rpcFor(request, backend);
    campus = await seedCampus(rpc);
    console = watchConsole(page);
  });
  test.afterEach(async () => {
    await backend?.stop();
  });

  test('a closet says on top what one needs at its door, also what its building says', async ({ page }) => {
    await openApp(page, pageOf('b2a'), { backend });
    await expect(page.getByRole('heading', { level: 2, name: 'Closet 2A' })).toBeVisible();
    await expect(page.getByText('The door sticks: pull, then turn.')).toBeVisible();
    await expect(page.getByText('K 114, at the porter')).toBeVisible();
    await expect(page.getByText('Panel UV 2, F14')).toBeVisible();
    await expect(page.getByRole('link', { name: '+49 151 555 0100' })).toHaveAttribute('href', 'tel:+491515550100');
    await page.getByRole('tab', { name: /Things/ }).click();
    await expect(page.getByRole('link', { name: 'ATTIC-B' })).toBeVisible();
    expect(console.messages).toEqual([]);
  });

  test('a code is a row of dots until it is asked for, and no list, no history and no address has it', async ({ page }) => {
    await openApp(page, pageOf('b2a', '?tab=about'), { backend });
    await expect(page.getByText('Door code')).toBeVisible();
    expect(await page.content()).not.toContain('4711-not-real');
    await page.getByRole('button', { name: 'Show Door code' }).click();
    await expect(page.getByText('4711-not-real')).toBeVisible();
    await page.getByRole('button', { name: 'Hide Door code' }).click();
    await expect(page.getByText('4711-not-real')).toHaveCount(0);
    for (const method of ['places.list', 'places.contents', 'places.history', 'places.secret.names']) {
      const answer = await rpc(method, method === 'places.secret.names' ? { ref: campus.places.b2a } : {});
      expect(JSON.stringify(answer), method).not.toContain('not-real');
    }
    expect(page.url()).not.toContain('4711-not-real');
  });

  test('P puts what is selected into another place, and Ctrl+Z takes it back', async ({ page }) => {
    await openApp(page, pageOf('b2a', '?tab=things'), { backend });
    await page.getByRole('row', { name: /SW-01/ }).getByRole('checkbox').click();
    await page.getByRole('row', { name: /SW-03/ }).getByRole('checkbox').click();
    await page.keyboard.press('p');
    await dialog(page).getByRole('combobox').fill('Building C');
    await page.getByRole('option', { name: /Building C/ }).first().click();
    await dialog(page).getByRole('button', { name: /^Place/ }).click();
    await expect(page.getByRole('link', { name: 'SW-01' })).toHaveCount(0);
    const placeOf = async (name: string) => (await contents(rpc)).find((row) => row.name === name)?.place?.name;
    expect([await placeOf('SW-01'), await placeOf('SW-02'), await placeOf('SW-03')]).toEqual(['Building C', 'Closet 2A', 'Building C']);
    await expect(dialog(page)).toHaveCount(0);
    await page.keyboard.press('ControlOrMeta+z');
    await expect(page.getByRole('link', { name: 'SW-01' })).toBeVisible();
    expect(await placeOf('SW-03')).toBe('Closet 2A');
    expect(console.messages).toEqual([]);
  });

  test('the history shows a step before and after, and takes back everything from one on in one place only', async ({ page }) => {
    await rpc('places.apply', { title: 'Rename it', ops: [{ op: 'place.save', ref: campus.places.b2a, name: 'Closet 2.14' }] });
    await rpc('places.apply', { title: 'Elsewhere', ops: [{ op: 'place.save', ref: campus.places.c, name: 'House C' }] });
    await rpc('places.apply', { title: 'Note it', ops: [{ op: 'place.save', ref: campus.places.b2a, notes: 'New lock' }] });
    await openApp(page, pageOf('b2a', '?tab=history'), { backend });
    await expect(page.getByText('Elsewhere')).toHaveCount(0);
    await page.getByRole('button', { name: /Rename it/, expanded: false }).first().click();
    const file = page.waitForEvent('download');
    await page.getByRole('button', { name: 'Save as CSV' }).click();
    const text = await readFile(await (await file).path(), 'utf8');
    expect(text).toContain('Step,When,Who,What,How,Records,Taken back by step');
    expect(text).toContain('Rename it');
    expect(text).not.toContain('Elsewhere');

    const record = page.getByRole('region', { name: /Closet 2/ });
    await expect(record.getByRole('row', { name: /Name Closet 2A Closet 2\.14/ })).toBeVisible();

    await page.getByRole('button', { name: 'What can be done with “Rename it”' }).click();
    await page.getByRole('menuitem', { name: 'Undo everything from here on in this place…' }).click();
    await expect(dialog(page)).toContainText('Take back 2 steps?');
    await dialog(page).getByRole('button', { name: 'Take back' }).click();
    await expect(toast(page, '2 steps taken back')).toBeVisible();
    const { places } = await rpc<{ places: { ref: string; name: string }[] }>('places.list');
    const nameOf = (tmp: string) => places.find((one) => one.ref === campus.places[tmp])?.name;
    expect([nameOf('b2a'), nameOf('c')]).toEqual(['Closet 2A', 'House C']);
    expect(console.messages).toEqual([]);
  });

  test('a form says that somebody was faster, and keeps what was typed', async ({ page }) => {
    await openApp(page, pageOf('b2a', '?tab=about&edit=yes'), { backend });
    const number = dialog(page).getByRole('textbox', { name: 'Number' });
    await expect(number).toHaveValue('2.14');
    await rpc('places.apply', { ops: [{ op: 'place.save', ref: campus.places.b2a, number: '2.15' }] });
    await expect(page.getByRole('main').getByText('2.15').first()).toBeAttached();
    await expect(number).toHaveValue('2.14');
    await dialog(page).getByLabel('Short').fill('2A');
    await dialog(page).getByRole('button', { name: 'Save' }).click();
    await expect(page.getByRole('heading', { name: /somebody was faster/i })).toBeVisible();
  });

  test('a list marks what nobody is to touch', async ({ page }) => {
    await openApp(page, pageOf('b2a', '?tab=things'), { backend });
    await expect(page.getByRole('row', { name: /SW-02/ }).getByTitle('Do not touch')).toBeVisible();
    await expect(page.getByRole('row', { name: /SW-01/ }).getByTitle('Do not touch')).toHaveCount(0);
  });

  test('a place is made, renamed and removed in the tree with the keyboard', async ({ page }) => {
    await openApp(page, pageOf('c'), { backend });
    const tree = page.getByRole('tree');
    await tree.focus();
    await page.keyboard.press('n');
    await page.keyboard.type('Cellar');
    await page.keyboard.press('Enter');
    await expect(tree.getByRole('treeitem', { name: /Cellar/ })).toBeVisible();
    // What was made is where the cursor is, and its old name is selected.
    await expect(tree).toBeFocused();
    await page.keyboard.press('F2');
    await expect(page.getByRole('textbox', { name: 'Name of Cellar' })).toBeFocused();
    await page.keyboard.type('Basement');
    await page.keyboard.press('Enter');
    await expect(tree.getByRole('treeitem', { name: /Basement/ })).toBeVisible();
    await expect(tree.getByRole('treeitem', { name: /Cellar/ })).toHaveCount(0);
    // The field stays open until the name is saved; then the keys are the tree's.
    await expect(tree).toBeFocused();
    await page.keyboard.press('Shift+F10');
    await page.getByRole('menuitem', { name: /^Remove/ }).click();
    await expect(tree.getByRole('treeitem', { name: /Basement/ })).toHaveCount(0);
    expect(console.messages).toEqual([]);
  });

  test('a place with things and a code is removed in two answers, and the code goes only when that was said', async ({ page }) => {
    await openApp(page, pageOf('b2a'), { backend });
    await page.getByRole('tree').focus();
    await page.keyboard.press('Shift+F10');
    await page.getByRole('menuitem', { name: /^Remove/ }).click();
    await dialog(page).getByRole('button', { name: /^Remove it; the things go to/ }).click();
    await expect(dialog(page)).toContainText('“Door code” of Closet 2A');
    expect((await contents(rpc)).find((row) => row.name === 'SW-01')?.place?.name).toBe('Closet 2A');
    await dialog(page).getByRole('button', { name: 'Do it' }).click();
    await expect(toast(page, 'Remove Closet 2A')).toBeVisible();
    await expect(dialog(page)).toHaveCount(0);
    expect((await contents(rpc)).find((row) => row.name === 'SW-01')?.place).toBeUndefined();
    await page.getByRole('button', { name: 'Undo' }).first().click();
    await expect(toast(page, 'Taken back')).toBeVisible();
    expect((await contents(rpc)).find((row) => row.name === 'SW-01')?.place?.name).toBe('Closet 2A');
    expect(console.messages).toEqual([]);
  });

  test('Undo of a step that wrote a code says that it goes for good, and does nothing until somebody agrees', async ({ page }) => {
    await openApp(page, '/places/history', { backend });
    const names = async () =>
      (await rpc<{ rows: { name: string; of?: unknown }[] }>('places.secret.names', { ref: campus.places.b2a })).rows.filter((one) => !one.of);
    const step = page.getByRole('listitem').filter({ hasText: 'Door code' }).first();
    await step.getByRole('button', { name: 'Undo' }).click();
    await expect(dialog(page)).toContainText('This goes for good');
    await dialog(page).getByRole('button', { name: 'Cancel' }).click();
    await expect(dialog(page)).toHaveCount(0);
    expect(await names()).toHaveLength(1);

    await step.getByRole('button', { name: 'Undo' }).click();
    await dialog(page).getByRole('button', { name: 'Take it back' }).click();
    await expect(toast(page, 'Taken back')).toBeVisible();
    expect(await names()).toEqual([]);
    expect(console.messages).toEqual([]);
  });

  test('a field of one’s own made in Settings stands in the form of a place', async ({ page }) => {
    await openApp(page, '/settings/places', { backend });
    await page.getByRole('button', { name: 'Add a field' }).click();
    await dialog(page).getByLabel('Name').fill('Cost centre');
    await dialog(page).getByRole('button', { name: 'Save' }).click();
    await expect(page.getByRole('list', { name: 'Fields of your own' })).toContainText('Cost centre');
    await openApp(page, pageOf('b', '?tab=about&edit=yes'), { backend });
    await dialog(page).getByLabel('Cost centre').fill('4200');
    await dialog(page).getByRole('button', { name: 'Save' }).click();
    await expect(dialog(page)).toHaveCount(0);
    await expect(page.getByText('4200')).toBeVisible();
    expect(console.messages).toEqual([]);
  });

  test('on a telephone every page fits its width, and one comes back to the tree', async ({ page }) => {
    await page.setViewportSize({ width: 360, height: 780 });
    for (const route of ['/places', pageOf('b2a'), pageOf('b', '?tab=things'), pageOf('b2a', '?tab=about'), '/places/history', '/places/set', '/settings/places']) {
      await openApp(page, route, { backend, navCollapsed: true });
      await page.waitForTimeout(300);
      const over = await page.getByRole('main').evaluate((main) => {
        const edge = document.documentElement.clientWidth;
        return [...main.querySelectorAll<HTMLElement>('button, input, a, h2, h3, p')]
          .filter((one) => one.offsetParent !== null && !one.closest('table, [role=tablist], [role=tree]'))
          .filter((one) => one.getBoundingClientRect().right > edge + 1)
          .map((one) => one.outerHTML.slice(0, 120));
      });
      expect(over, route).toEqual([]);
    }
    // What stands in front of a page is no wider than the telephone either.
    await openApp(page, pageOf('b2a', `?tab=things&thing=gear:dev:${campus.devices['SW-02']}`), { backend, navCollapsed: true });
    await expect(dialog(page).getByRole('button', { name: 'Place…' })).toBeVisible();
    const sides = await dialog(page).getByRole('button').evaluateAll((all) => all.map((one) => one.getBoundingClientRect()).map(({ left, right }) => [left, right]));
    expect(Math.min(...sides.map(([left]) => left ?? 0))).toBeGreaterThanOrEqual(0);
    expect(Math.max(...sides.map(([, right]) => right ?? 0))).toBeLessThanOrEqual(360);
    const box = await dialog(page).boundingBox();
    expect(Math.min(...sides.map(([left]) => left ?? 0))).toBeGreaterThan(box?.x ?? 0);
  });
});
