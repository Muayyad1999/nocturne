/**
 * `pnpm shots` — PNGs of the radio links: the list, a link's page and the
 * questions behind its buttons, in both themes and at the widths the screens
 * change shape at.
 *
 * Unlike the other screens' pictures these are not of a real engine: the
 * radio feature is built at the same time, so the backend is the contract's
 * own shapes (`support/radio.ts`). They exist to be looked at before a change
 * ships, and prove nothing about a radio.
 */

import { mkdir } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { test, type Page } from '@playwright/test';
import { openApp, settle, type Theme } from './support/app';
import type { LedgerGuard } from '../src/api/types/radio';
import { channel, evaluation, ladder, link, manyLinks, NOW, proof, RadioWorld, Refusal, SEEN_WITH_MORE, unprepared } from './support/radio';

test.describe.configure({ timeout: 240_000 });

const SHOTS = resolve(fileURLToPath(new URL('./shots', import.meta.url)));
const FOLDER: Record<Theme, string> = { dark: 'night', light: 'day' };

/** A link's page, once everything on it was read. */
async function linkPage(page: Page): Promise<void> {
  await page.getByRole('heading', { name: 'Recommendation' }).waitFor();
  await page.getByTestId('week-readout').waitFor();
}

/** The page is as tall as what is on it, so that a picture holds all of it. */
async function shoot(page: Page, theme: Theme, name: string, height = 900): Promise<void> {
  const width = page.viewportSize()?.width ?? 1440;
  await page.setViewportSize({ width, height });
  await settle(page);
  const folder = join(SHOTS, FOLDER[theme]);
  await mkdir(folder, { recursive: true });
  await page.screenshot({ path: join(folder, `radio-${name}.png`) });
}

for (const theme of ['dark', 'light'] as const) {
  test(`the list of links, ${theme}`, async ({ page }) => {
    const world = new RadioWorld();
    const backend = await world.serve(page);
    await openApp(page, '/monitoring/radio', { backend, theme });
    await page.getByRole('link', { name: 'TOWER-A – TOWER-B' }).waitFor();
    await shoot(page, theme, 'list-1440', 1000);
    await page.setViewportSize({ width: 1100, height: 900 });
    await shoot(page, theme, 'list-1100', 1000);
  });

  test(`a link's page, ${theme}`, async ({ page }) => {
    const world = new RadioWorld();
    const backend = await world.serve(page);
    await openApp(page, '/monitoring/radio?link=rl-tower', { backend, theme });
    await linkPage(page);
    await shoot(page, theme, 'link-1440', 3400);
    await page.setViewportSize({ width: 760, height: 900 });
    await shoot(page, theme, 'link-760', 4800);
  });
}

test('a phone', async ({ page }) => {
  await page.setViewportSize({ width: 420, height: 900 });
  const world = new RadioWorld();
  const backend = await world.serve(page);
  await openApp(page, '/monitoring/radio?link=rl-tower', { backend, theme: 'dark', navCollapsed: true });
  await linkPage(page);
  await shoot(page, 'dark', 'link-420', 6400);
  await openApp(page, '/monitoring/radio', { backend, theme: 'dark', navCollapsed: true });
  await page.getByRole('link', { name: 'TOWER-A – TOWER-B' }).waitFor();
  await shoot(page, 'dark', 'list-420', 1400);
});

test('the other links', async ({ page }) => {
  const world = new RadioWorld();
  world.status = {
    ...world.status,
    planned: [{ link_id: 'rl-tower', change_id: 'ch-90', what: 'move TOWER-A back to 5755/40', why: 'On 5795/40 the link did worse in 3 of 3 comparable busy hours' }],
    refused: [{ link_id: 'rl-school', what: 'move MAST-2 back to 5570/40', why: '5570/40 is a radar channel, and Nocturne plans no return to one', what_to_do: 'Set the frequency of MAST-2 back to 5560 by hand' }],
    alerts: [{ link_id: 'rl-school', severity: 'high', text: 'The link moved by itself from 5570/40 to 5510/40', at: NOW - 3 * 3_600_000 }],
  };
  // One reason a person can answer, beside one that only a change of the radio takes away.
  const school = world.find('rl-school').detail.link;
  school.held_by.push(SEEN_WITH_MORE);
  school.pairing.seen_many_at = NOW - 26 * 3_600_000;
  const backend = await world.serve(page);
  for (const [id, name] of [
    ['rl-barn', 'master-only'],
    ['rl-school', 'held'],
    ['rl-depot', 'settled'],
    ['rl-lab', 'lab'],
  ] as const) {
    await openApp(page, `/monitoring/radio?link=${id}`, { backend, theme: 'dark' });
    await linkPage(page);
    await shoot(page, 'dark', `link-${name}`, 3200);
  }
  await openApp(page, '/monitoring/radio', { backend, theme: 'dark' });
  await page.getByRole('link', { name: 'TOWER-A – TOWER-B' }).first().waitFor();
  await shoot(page, 'dark', 'list-notices', 1100);
});

test('the questions behind the buttons', async ({ page }) => {
  const world = new RadioWorld();
  const leftover: LedgerGuard[] = [
    { device_id: 'd-tower-b', mac: '48:8f:5a:00:00:02', name: 'nocturne-guard-7f3a', change_id: 'ch-70', restores: [{ property: 'scan-list', value: 'default,5745' }], armed_at: NOW - 26 * 3_600_000, due_at: NOW - 26 * 3_600_000 + 180_000, open: true },
  ];
  // One end more is ready for everything: the reasons of the tower link are on its own pictures.
  world.links.push(
    link({
      id: 'rl-ready',
      state: 'proposal',
      master: { name: 'HILL-1', device_id: 'd-hill1', mac: '48:8f:5a:00:00:11' },
      slave: { name: 'HILL-2', device_id: 'd-hill2', mac: '48:8f:5a:00:00:12' },
      evaluation: unprepared('rl-ready'),
      ladder: ladder(null, null, null, 'no move has been made through Nocturne'),
      proofs: [
        proof('pr-7', { device_id: 'd-hill1' }),
        proof('pr-8', { device_id: 'd-hill2', role: 'slave' }),
      ],
    }),
  );
  const backend = await world.serve(page);
  const open = async (id = 'rl-tower') => {
    await openApp(page, `/monitoring/radio?link=${id}`, { backend, theme: 'light' });
    await linkPage(page);
  };
  for (const [id, button, name] of [
    ['rl-tower', 'Survey this end…', 'survey'],
    ['rl-tower', 'Test the revert…', 'drill'],
    ['rl-tower', 'Remove the leftover revert…', 'remove'],
    ['rl-ready', 'Add 5785 MHz to the slave’s list…', 'prepare'],
    ['rl-ready', 'Move to another channel…', 'move'],
    ['rl-tower', 'Settings…', 'settings'],
  ] as const) {
    // It stops every other request of its link, so it is there for its own question only.
    world.ledger = name === 'remove' ? leftover : [];
    await open(id);
    if (name === 'remove') await shoot(page, 'light', 'link-leftover', 1800);
    await page.getByRole('button', { name: button }).first().click();
    await shoot(page, 'light', `ask-${name}`);
  }
  await open();
  await page.getByRole('button', { name: /^\d{4}-\d\d-\d\d/ }).first().click();
  await shoot(page, 'light', 'survey-drawer');
  await openApp(page, '/monitoring/radio', { backend, theme: 'light' });
  await page.getByRole('button', { name: 'Pair by hand…' }).click();
  await page.getByRole('button', { name: 'Pair them' }).click();
  await shoot(page, 'light', 'pair-drawer', 1000);

  world.links = [];
  await openApp(page, '/monitoring/radio', { backend, theme: 'light' });
  await shoot(page, 'light', 'no-link-and-a-radio', 1000);
  await page.getByRole('row', { name: /DEPOT/ }).getByRole('button', { name: 'Row actions' }).click();
  await page.getByRole('menuitem', { name: 'Pair by hand…' }).click();
  await page.getByRole('button', { name: 'Use this radio' }).waitFor();
  await shoot(page, 'light', 'pair-offer', 1000);
});

test('what could not be read beside a link', async ({ page }) => {
  const world = new RadioWorld();
  for (const method of ['radio.status', 'changes.guards', 'metrics.series']) {
    world.overrides[method] = () => {
      throw new Refusal('internal', 'the store is busy');
    };
  }
  const backend = await world.serve(page);
  await openApp(page, '/monitoring/radio?link=rl-tower', { backend, theme: 'light' });
  await linkPage(page);
  await shoot(page, 'light', 'link-unread', 1800);
  await page.setViewportSize({ width: 320, height: 900 });
  await openApp(page, '/monitoring/radio?link=rl-tower', { backend, theme: 'light', navCollapsed: true });
  await linkPage(page);
  await shoot(page, 'light', 'link-unread-320', 4200);
});

test('empty, failing and very full', async ({ page }) => {
  const world = new RadioWorld();
  const backend = await world.serve(page);
  const list = async (name: string, height = 900) => {
    await openApp(page, '/monitoring/radio', { backend, theme: 'dark' });
    await page.getByRole('tab', { name: 'Radio links' }).waitFor();
    await page.waitForTimeout(400);
    await shoot(page, 'dark', name, height);
  };

  world.links = [];
  world.sectors = [];
  world.unpaired = [];
  await list('empty-no-pair');
  world.coverage = world.coverage.filter((entry) => entry.state === 'unsupported');
  await list('empty-unsupported');
  world.coverage = [{ device_id: 'd-tower-a', state: 'failed', at: NOW, unverified: false, error: 'the login was refused' }];
  await list('empty-failed');

  world.links = manyLinks(1_000);
  world.links.unshift(
    link({
      id: 'rl-long',
      name: 'the-very-long-name-of-a-link-somebody-typed-in-full-between-the-water-tower-and-the-old-mill',
      state: 'proposal',
      evaluation: evaluation('rl-long', { best: channel(5785) }),
      master: { name: 'WATER-TOWER-NORTH-RIDGE-SECTOR-3-BACKHAUL-PRIMARY', device_id: 'd-tower-a', mac: '48:8f:5a:00:00:01' },
      slave: { name: 'OLD-MILL-ROOFTOP-RECEIVER-BEHIND-THE-CHIMNEY', device_id: 'd-tower-b', mac: '48:8f:5a:00:00:02' },
    }),
  );
  world.devices = world.devices.map((entry) =>
    entry.id === 'd-tower-a'
      ? { ...entry, name: 'WATER-TOWER-NORTH-RIDGE-SECTOR-3-BACKHAUL-PRIMARY' }
      : entry.id === 'd-tower-b'
        ? { ...entry, name: 'OLD-MILL-ROOFTOP-RECEIVER-BEHIND-THE-CHIMNEY' }
        : entry,
  );
  await list('thousand');
  await openApp(page, '/monitoring/radio?link=rl-long', { backend, theme: 'dark' });
  await linkPage(page);
  await shoot(page, 'dark', 'link-long-names', 1600);
});
