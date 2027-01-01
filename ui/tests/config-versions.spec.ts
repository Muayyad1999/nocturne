/**
 * The history of a configuration, against a real engine and real simulated
 * switches: what a version changed, whose doing it was, what is not saved,
 * how two switches differ, where a hit of the search leads, and what a
 * deletion takes.
 *
 * The changes are made the two ways they are made in a network. Somebody
 * types at the console; or a change of ours is planned, approved and applied,
 * and saves the configuration itself. Nothing here is stubbed.
 */

import { expect, test, type Page } from '@playwright/test';
import {
  applyChange,
  atTheConsole,
  backUp,
  CONFIGURED,
  startLab,
  startStage,
  typeAt,
  type Lab,
  type Stage,
} from './config-support';
import { openApp, watchConsole } from './support/app';
import type { Backend } from './support/backend';
import { rpcFor, type Rpc } from './support/seed';

test.describe.configure({ mode: 'serial', timeout: 180_000 });

let stage: Stage;
let backend: Backend;

test.beforeAll(async () => {
  // Where no built server is named (NOCTURNE_SERVER_BIN), this builds it first.
  test.setTimeout(600_000);
  stage = await startStage();
  backend = stage.backend;
});

test.afterAll(async () => {
  await stage?.stop();
});

const versionsOf = (rpc: Rpc, device: string, kind = 'running') =>
  rpc<{ id: number; number: number }[]>('config.versions', { device_id: device, kind });

const rows = (page: Page) => page.getByTestId('version-row');
const lines = (page: Page) => page.getByTestId('diff-line');

/** `SW1` as in `CONFIGURED`, or another switch that does the same job. */
const switchText = (name: string, address: string, vlan: number) =>
  CONFIGURED.replace('hostname SW1', `hostname ${name}`)
    .replace(' no ip address\n shutdown', ` ip address ${address} 255.255.255.0`)
    .replace(' description reception desk', ` description reception desk\n switchport access vlan ${vlan}`);

test('a version opens on what changed, with the lines counted as they are shown', async ({
  page,
  request,
}) => {
  const console = watchConsole(page);
  const rpc = rpcFor(request, backend);
  const lab = await startLab(rpc, 'Past', ['SW1', 'SW2']);
  const device = lab.devices.SW1!;
  await atTheConsole(rpc, lab.id, 'SW1', CONFIGURED);
  await backUp(rpc, [device]);
  // Another device in between, so that the ids run on and the numbers do not.
  await backUp(rpc, [lab.devices.SW2!]);
  // One line edited in place: the text is as long as before.
  await typeAt(rpc, device, [
    'configure terminal',
    'interface FastEthernet0/2',
    'description guest desk',
    'end',
  ]);
  await backUp(rpc, [device]);

  const stored = await versionsOf(rpc, device);
  expect(stored.map((version) => version.number)).toEqual([2, 1]);
  expect(stored[0]!.id - stored[1]!.id).toBeGreaterThan(1);

  await openApp(page, `/config/history?device=${device}`, { backend });
  await expect(rows(page)).toHaveCount(2);
  await expect(rows(page).first()).toContainText('Version 2');
  await expect(rows(page).first().getByTestId('version-delta')).toContainText('+1');
  await expect(rows(page).first().getByTestId('version-delta')).toContainText('−1');

  // It opens on the change, and says against what.
  await expect(page.getByRole('heading', { level: 2, name: /^Version 2/ })).toBeVisible();
  await expect(page.getByRole('tab', { name: /What it changed/, selected: true })).toBeVisible();
  await expect(page.getByText('Against version 1, which it replaced.')).toBeVisible();
  await expect(lines(page).filter({ hasText: 'description guest desk' })).toHaveAttribute('data-kind', 'add');
  await expect(lines(page).filter({ hasText: 'description reception desk' })).toHaveAttribute(
    'data-kind',
    'remove',
  );

  // Two secrets are in the configuration, and none in these lines: both are said.
  await expect(page.getByTestId('redaction-note')).toContainText('none in the lines shown here');
  await page.getByRole('tab', { name: 'Whole text' }).click();
  await expect(page.getByTestId('redaction-note')).toContainText('2 secrets taken out in 2 places');
  await expect(
    page.getByRole('textbox', { name: 'Running configuration, version 2' }),
  ).toContainText('description guest desk');

  // Reading whole texts goes on to the next version; Back undoes one step at a time.
  await page.getByRole('button', { name: /^Version 1/ }).click();
  await expect(
    page.getByRole('textbox', { name: 'Running configuration, version 1' }),
  ).toContainText('description reception desk');
  await page.goBack();
  await expect(page.getByRole('heading', { level: 2, name: /^Version 2/ })).toBeVisible();
  await page.goBack();
  await expect(page.getByRole('tab', { name: /What it changed/, selected: true })).toBeVisible();

  // When it came and until when it was the newest are two different things.
  await expect(page.getByTestId('version-meta')).toContainText('First seen');
  const seen = page
    .getByTestId('version-meta')
    .getByRole('definition')
    .filter({ hasText: 'now, last seen' })
    .locator('time');
  const before = await seen.getAttribute('datetime');
  // A backup that finds nothing new adds no version, and has seen this one again.
  await backUp(rpc, [device]);
  await expect(seen).not.toHaveAttribute('datetime', before!);
  await expect(rows(page)).toHaveCount(2);

  expect(console.messages).toEqual([]);
});

test('unsaved lines open as the lines a restart would lose, and are gone once they are saved', async ({
  page,
  request,
}) => {
  const console = watchConsole(page);
  const rpc = rpcFor(request, backend);
  const lab = await startLab(rpc, 'Unsaved', ['SW1']);
  const device = lab.devices.SW1!;
  await atTheConsole(rpc, lab.id, 'SW1', CONFIGURED);
  await typeAt(rpc, device, [
    'configure terminal',
    'interface FastEthernet0/3',
    'description printer',
    'end',
  ]);
  await backUp(rpc, [device]);

  await openApp(page, '/config/backups', { backend });
  await page.getByRole('button', { name: 'Show the unsaved lines of Unsaved/SW1' }).click();
  await expect(page.getByRole('heading', { name: 'What Unsaved/SW1 has not saved' })).toBeVisible();
  await expect(page.getByTestId('unsaved-sentence')).toContainText(
    /If it restarted now, Unsaved\/SW1 would lose \d+ lines?/,
  );
  const added = page.locator('[data-testid="diff-line"][data-kind="add"]');
  await expect(added.filter({ hasText: 'description printer' })).toBeVisible();
  // As many as the list counted.
  const report = await rpc<{ devices: { device_id: string; added: number; removed: number }[] }>(
    'config.unsaved',
    { device_ids: [device] },
  );
  await expect(added).toHaveCount(report.devices[0]!.added);

  // Somebody saves it. The next backup knows, and so does what is on screen.
  await typeAt(rpc, device, ['write memory']);
  await backUp(rpc, [device]);
  await expect(page.getByText('Everything Unsaved/SW1 runs is saved')).toBeVisible({ timeout: 30_000 });

  expect(console.messages).toEqual([]);
});

test.describe('two switches that do the same job', () => {
  let lab: Lab;

  test('two devices are compared without their own names', async ({ page, request }) => {
    const console = watchConsole(page);
    const rpc = rpcFor(request, backend);
    lab = await startLab(rpc, 'Pair', ['SW1', 'SW2', 'SW3']);
    await atTheConsole(rpc, lab.id, 'SW1', switchText('SW1', '10.0.99.11', 10));
    await atTheConsole(rpc, lab.id, 'SW2', switchText('SW2', '10.0.99.12', 20));
    await backUp(rpc, [lab.devices.SW1!, lab.devices.SW2!]);

    await openApp(page, '/config/backups', { backend });
    const table = page.getByRole('table', { name: 'Backup coverage' });
    for (const name of ['Pair/SW1', 'Pair/SW2']) {
      await table.getByRole('row').filter({ hasText: name }).getByRole('checkbox').check();
    }
    await page.getByRole('button', { name: 'Compare Pair/SW1 with Pair/SW2' }).click();
    await expect(page.getByTestId('compared-as-of')).toContainText('Pair/SW1');
    await expect(lines(page).filter({ hasText: 'hostname SW2' })).toHaveAttribute('data-kind', 'add');
    await expect(page.getByTestId('diff-counts')).toContainText('+ only on Pair/SW2');

    // Hidden, the names are counted and the one difference that matters stays.
    await page.getByRole('checkbox', { name: /Hide what is only the other’s name or address/ }).check();
    await expect(page.getByTestId('own-lines')).toContainText('differ only in their own names and addresses');
    await expect(page.locator('[data-testid="diff-line"][data-kind="add"]')).toHaveText([
      /switchport access vlan 20/,
    ]);
    await expect(page.locator('[data-testid="diff-line"][data-kind="remove"]')).toHaveText([
      /switchport access vlan 10/,
    ]);
    await page.getByTestId('own-lines').getByRole('button', { name: 'Show them' }).click();
    await expect(page.getByTestId('own-lines')).toContainText('ip address 10.0.99.12 255.255.255.0');

    // What is on screen is in the address, so it can be handed on.
    expect(page.url()).toContain('own=hide');
    expect(page.url()).toContain(`with=${lab.devices.SW2}`);
    await page.reload();
    await expect(page.getByTestId('own-lines')).toBeVisible();

    expect(console.messages).toEqual([]);
  });

  test('and one that was never captured has a way out', async ({ page }) => {
    await openApp(page, `/config/history?device=${lab.devices.SW1}`, { backend });
    await page.getByRole('button', { name: 'Compare with another device…' }).click();
    await page.getByRole('combobox', { name: 'Compare with' }).fill('Pair/SW3');
    await page.getByRole('option', { name: /Pair\/SW3/ }).click();
    await expect(page.getByText('No running configuration of Pair/SW3 is stored')).toBeVisible();
    await page.getByRole('button', { name: 'Back up Pair/SW3 now' }).click();
    await page.getByRole('dialog').getByRole('button', { name: 'Back it up' }).click();
    await expect(page.getByTestId('compared-as-of')).toContainText('Pair/SW3', { timeout: 60_000 });
  });

  test('a search hit opens at its line', async ({ page }) => {
    const console = watchConsole(page);
    await openApp(page, '/config/search', { backend });
    await page.getByRole('searchbox', { name: "Search every device's configuration" }).fill('description');
    const group = page.getByTestId('search-group').filter({ hasText: 'Pair/SW2' });
    const hit = group.getByTestId('search-hit').filter({ hasText: 'reception desk' });
    await hit.getByRole('link').click();

    await expect(page.getByRole('tab', { name: 'Whole text', selected: true })).toBeVisible();
    const field = page.getByRole('searchbox', { name: 'Find in this configuration' });
    await expect(field).toHaveValue('description');
    await expect(page.getByTestId('find-count')).toHaveText('2 of 2');
    // The line is marked, and it is on the screen.
    const marked = page.locator('.ncfg-line');
    await expect(marked).toHaveText(/description reception desk/);
    await expect(marked).toBeInViewport();

    // By key, and round the end.
    await page.keyboard.press('F3');
    await expect(page.getByTestId('find-count')).toHaveText('1 of 2');
    await field.press('Enter');
    await expect(page.getByTestId('find-count')).toHaveText('2 of 2');

    // One step back is the result again, with its search.
    await page.goBack();
    await expect(page.getByRole('searchbox', { name: "Search every device's configuration" })).toHaveValue(
      'description',
    );
    expect(console.messages).toEqual([]);
  });
});

test('switches whose names differ only at the end can be told apart in the table', async ({ page, request }) => {
  const rpc = rpcFor(request, backend);
  for (const number of [1, 2]) {
    await rpc('devices.create', {
      name: `campus-north-access-sw-${number}`,
      address: `198.51.100.${20 + number}`,
      profile: 'cisco_ios',
    });
  }
  await openApp(page, '/config/backups', { backend });
  const table = page.getByRole('table', { name: 'Backup coverage' });
  const name = table.getByText('campus-north-access-sw-2', { exact: true });
  await expect(name).toBeVisible();
  // Nothing of the name is cut off, and the room for it was not taken from the last columns.
  expect(await name.evaluate((element) => element.scrollWidth - element.clientWidth)).toBe(0);
  expect(await table.evaluate((element) => element.scrollWidth - element.parentElement!.clientWidth)).toBe(0);
});

test('the copy a change of ours saved belongs to that change and is no news', async ({
  page,
  request,
}) => {
  const rpc = rpcFor(request, backend);
  const lab = await startLab(rpc, 'Ours', ['SW1']);
  const device = lab.devices.SW1!;
  await atTheConsole(rpc, lab.id, 'SW1', CONFIGURED);
  await backUp(rpc, [device]);
  const id = await applyChange(rpc, 'Describe the uplink', device, [
    'interface FastEthernet0/1',
    'description uplink to dist-2',
    'exit',
  ]);

  // The change recorded its result itself; the next backup finds nothing new.
  await openApp(page, '/config/backups', { backend });
  await page
    .getByRole('table', { name: 'Backup coverage' })
    .getByRole('row')
    .filter({ hasText: 'Ours/SW1' })
    .getByRole('checkbox')
    .check();
  await page.getByRole('button', { name: 'Back up 1 device…' }).click();
  await page.getByRole('dialog').getByRole('button', { name: 'Back it up' }).click();
  const outcome = page.getByTestId('backup-outcome').filter({ hasText: 'Ours/SW1' });
  await expect(outcome).toContainText('Unchanged', { timeout: 60_000 });
  await expect(outcome).not.toContainText('new version');

  await openApp(page, `/config/history?device=${device}`, { backend });
  await expect(rows(page).first()).toContainText('After “Describe the uplink”');
  await page.getByRole('combobox', { name: 'Which configuration' }).selectOption('startup');
  await expect(rows(page).first()).toContainText('Saved by “Describe the uplink”');
  await page.getByTestId('version-row').first().getByRole('link', { name: '“Describe the uplink”' }).click();
  await expect(page).toHaveURL(new RegExp(`/changes/${id}`));
  await expect(page.getByRole('heading', { level: 1, name: 'Describe the uplink' })).toBeVisible();
});

test('on a phone what is opened is what is seen', async ({ page, request }) => {
  const rpc = rpcFor(request, backend);
  const devices = await rpc<{ id: string; name: string }[]>('devices.list', {});
  const device = devices.find((entry) => entry.name === 'Past/SW1')!.id;
  await page.setViewportSize({ width: 390, height: 844 });
  await openApp(page, `/config/history?device=${device}`, { backend, navCollapsed: true });

  // The version, and not the list it was picked from.
  const title = page.getByRole('heading', { level: 2, name: /^Version 1/ });
  await page.getByRole('button', { name: /^Version 1/ }).click();
  await expect.poll(async () => (await title.boundingBox())?.y ?? Infinity).toBeLessThan(250);

  // What is not about one of the versions does without the list of them.
  const list = page.getByRole('list', { name: 'Stored versions' });
  await expect(list).toBeVisible();
  await page.getByRole('button', { name: 'Compare with another device…' }).click();
  await expect(page.getByRole('combobox', { name: 'Compare with' })).toBeInViewport();
  await expect(list).toBeHidden();
  await page.getByRole('button', { name: 'Stop comparing' }).click();
  await expect(list).toBeVisible();
});

test('old versions go once they have been named, and a pinned one stays', async ({ page, request }) => {
  const console = watchConsole(page);
  const rpc = rpcFor(request, backend);
  const lab = await startLab(rpc, 'Tidy', ['SW1']);
  const device = lab.devices.SW1!;
  await atTheConsole(rpc, lab.id, 'SW1', CONFIGURED);
  await backUp(rpc, [device]);
  for (const desk of ['one', 'two', 'three']) {
    await typeAt(rpc, device, [
      'configure terminal',
      'interface FastEthernet0/2',
      `description desk ${desk}`,
      'end',
    ]);
    await backUp(rpc, [device]);
  }

  await openApp(page, `/config/history?device=${device}`, { backend });
  await expect(rows(page)).toHaveCount(4);
  await page.getByRole('button', { name: /^Version 2/ }).click();
  await page.getByRole('button', { name: 'Pin…', exact: true }).click();
  await page.getByLabel('Why it is kept').fill('before the core swap');
  await page.keyboard.press('Enter');
  await expect(page.getByTestId('pin-reason')).toHaveText('before the core swap');
  await expect(page.getByRole('button', { name: 'Unpin' })).toBeVisible();

  await page.getByRole('button', { name: 'Actions for these versions' }).click();
  await page.getByRole('menuitem', { name: 'Delete old versions…' }).click();
  const dialog = page.getByRole('dialog');
  // Nothing is ninety days old.
  await expect(dialog.getByTestId('deletion-plan')).toHaveText('Nothing would be deleted.');
  const tomorrow = new Date(Date.now() + 86_400_000);
  const two = (value: number) => String(value).padStart(2, '0');
  await dialog
    .getByLabel('Day', { exact: true })
    .fill(`${tomorrow.getFullYear()}-${two(tomorrow.getMonth() + 1)}-${two(tomorrow.getDate())}`);
  await expect(dialog.getByTestId('deletion-plan')).toContainText(
    '2 versions go: versions 1 and 3 of the running configuration',
  );
  await expect(dialog.getByTestId('deletion-plan')).toContainText('Stays: 1 pinned.');
  await dialog.getByRole('button', { name: 'Delete 2 versions' }).click();

  // The numbers of those that stay are the ones somebody may have written down.
  await expect(rows(page)).toHaveCount(2);
  await expect(page.getByText('Version 3 is no longer kept')).toBeVisible();
  await expect(page.getByText('Version 1 is no longer kept').first()).toBeVisible();
  expect((await versionsOf(rpc, device)).map((version) => version.number)).toEqual([4, 2]);
  await page.getByRole('button', { name: /^Version 4/ }).click();
  await expect(
    page.getByText('Version 3 is no longer kept, so this is what both of them changed together.'),
  ).toBeVisible();

  // Everything can go as well, once nothing is pinned. That there was a history is still known.
  await page.getByRole('button', { name: /^Version 2/ }).click();
  await page.getByRole('button', { name: 'Unpin' }).click();
  await expect(page.getByRole('button', { name: 'Pin…', exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Actions for these versions' }).click();
  await page.getByRole('menuitem', { name: 'Delete old versions…' }).click();
  // By its words: the drawn dot lies over the control itself.
  await dialog.getByText('Every version, the newest included').click();
  await expect(dialog.getByRole('radio', { name: /^Every version, the newest included/ })).toBeChecked();
  await dialog.getByRole('checkbox', { name: 'The startup configuration’s too' }).check();
  await expect(dialog.getByTestId('deletion-plan')).toContainText(
    'versions 2 and 4 of the running configuration',
  );
  await dialog.getByRole('button', { name: /^Delete \d+ versions$/ }).click();
  await expect(page.getByText('No running configuration from Tidy/SW1 is stored any more')).toBeVisible();
  await expect(
    page.getByText('All its versions have been deleted; the last one was version 4.'),
  ).toBeVisible();
  await openApp(page, '/config', { backend });
  const row = page
    .getByRole('table', { name: 'Backup coverage' })
    .getByRole('row')
    .filter({ hasText: 'Tidy/SW1' });
  await expect(row.getByText('Deleted', { exact: true })).toBeVisible();
  await expect(row.getByText('deleted', { exact: true })).toBeVisible();
  await expect(row.getByText('never', { exact: true })).toHaveCount(0);

  // What is read next is version 5: the number 1 was given to another text.
  await backUp(rpc, [device]);
  await openApp(page, `/config/history?device=${device}`, { backend });
  await expect(page.getByRole('heading', { name: /^Version 5/ })).toBeVisible();
  await expect(rows(page)).toHaveCount(1);

  expect(console.messages).toEqual([]);
});
