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
import { channel, evaluation, link, manyLinks, NOW, RadioWorld } from './support/radio';

const SHOTS = resolve(fileURLToPath(new URL('./shots', import.meta.url)));
const FOLDER: Record<Theme, string> = { dark: 'night', light: 'day' };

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
    await page.getByRole('link', { name: 'TOWER-A to TOWER-B' }).waitFor();
    await shoot(page, theme, 'list-1440', 1000);
    await page.setViewportSize({ width: 1100, height: 900 });
    await shoot(page, theme, 'list-1100', 1000);
  });

  test(`a link's page, ${theme}`, async ({ page }) => {
    const world = new RadioWorld();
    const backend = await world.serve(page);
    await openApp(page, '/monitoring/radio?link=rl-tower', { backend, theme });
    await page.getByRole('heading', { name: 'TOWER-A to TOWER-B' }).waitFor();
    await shoot(page, theme, 'link-1440', 3400);
    await page.setViewportSize({ width: 760, height: 900 });
    await shoot(page, theme, 'link-760', 4800);
  });
}

test('a link seen on a phone', async ({ page }) => {
  await page.setViewportSize({ width: 420, height: 900 });
  const world = new RadioWorld();
  const backend = await world.serve(page);
  await openApp(page, '/monitoring/radio?link=rl-tower', { backend, theme: 'dark', navCollapsed: true });
  await page.getByRole('heading', { name: 'TOWER-A to TOWER-B' }).waitFor();
  await shoot(page, 'dark', 'link-420', 6400);
});

test('the other links', async ({ page }) => {
  const world = new RadioWorld();
  world.status = {
    ...world.status,
    planned: [{ link_id: 'rl-tower', change_id: 'ch-90', what: 'move TOWER-A back to 5745/40', why: 'On 5795/40 the link did worse in 3 of 3 comparable busy hours' }],
    refused: [{ link_id: 'rl-school', what: 'move MAST-2 back to 5560/40', why: '5560 MHz is a radar channel, and Nocturne plans no return to one', what_to_do: 'Set the frequency of MAST-2 back to 5560 by hand' }],
    alerts: [{ link_id: 'rl-school', severity: 'high', text: 'The link moved by itself from 5560/40 to 5500/40', at: NOW - 3 * 3_600_000 }],
  };
  const backend = await world.serve(page);
  for (const [id, name] of [
    ['rl-barn', 'master-only'],
    ['rl-school', 'held'],
    ['rl-depot', 'settled'],
    ['rl-lab', 'lab'],
  ] as const) {
    await openApp(page, `/monitoring/radio?link=${id}`, { backend, theme: 'dark' });
    await page.getByRole('heading', { name: 'Recommendation' }).waitFor();
    await shoot(page, 'dark', `link-${name}`, 3200);
  }
  await openApp(page, '/monitoring/radio', { backend, theme: 'dark' });
  await page.getByRole('link', { name: 'TOWER-A to TOWER-B' }).first().waitFor();
  await shoot(page, 'dark', 'list-notices', 1100);
});

test('the questions behind the buttons', async ({ page }) => {
  const world = new RadioWorld();
  world.ledger = [
    { device_id: 'd-tower-b', mac: '48:8f:5a:00:00:02', name: 'nocturne-guard-7f3a', change_id: 'ch-70', restores: [{ property: 'scan-list', value: 'default,5745' }], armed_at: NOW - 26 * 3_600_000, due_at: NOW - 26 * 3_600_000 + 180_000, open: true },
  ];
  const backend = await world.serve(page);
  const open = async () => {
    await openApp(page, '/monitoring/radio?link=rl-tower', { backend, theme: 'light' });
    await page.getByRole('heading', { name: 'Recommendation' }).waitFor();
  };
  for (const [button, name] of [
    ['Survey this end…', 'survey'],
    ['Test the revert…', 'drill'],
    ['Remove the leftover revert…', 'remove'],
    ['Move to another channel…', 'move'],
    ['Settings…', 'settings'],
  ] as const) {
    await open();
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
  await list('thousand');
  await openApp(page, '/monitoring/radio?link=rl-long', { backend, theme: 'dark' });
  await page.getByRole('heading', { name: 'Recommendation' }).waitFor();
  await shoot(page, 'dark', 'link-long-names', 1600);

  world.overrides['radio.links'] = () => {
    throw new Error('unreachable');
  };
});
