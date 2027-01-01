/**
 * `pnpm shots` — a pasted list, Place in the other screens, and the phone, in
 * both themes, at 1440×900, 1280×720 and on a phone, against a real engine.
 */

import { mkdir } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { test, type Page } from '@playwright/test';
import { goTo, openApp, settle, type Theme } from './support/app';
import { type Backend, startBackend } from './support/backend';
import { type Campus, listOfTheAttics, seedCampus } from './support/places';
import { rpcFor } from './support/seed';

const SHOTS = resolve(fileURLToPath(new URL('./shots', import.meta.url)));
const FOLDER: Record<Theme, string> = { dark: 'night', light: 'day' };

test.describe.configure({ mode: 'serial', timeout: 120_000 });

let backend: Backend;
let campus: Campus;
let list = '';

test.beforeAll(async ({ request }) => {
  test.setTimeout(600_000);
  backend = await startBackend({ uiDir: 'dist' });
  const rpc = rpcFor(request, backend);
  campus = await seedCampus(rpc);
  // Cables between what is in the inventory, so that *Hangs on* has something to say.
  await rpc('places.apply', {
    title: 'Uplinks',
    ops: ['SW-04', 'SW-05', 'SW-06', 'SW-08'].map((name, n) => ({
      op: 'cable.connect',
      a: `${name} Gi1/0/48`,
      b: `SW-01 Gi1/0/${n + 1}`,
    })),
  });
  list = (await rpc<{ id: string }>('places.read', { text: listOfTheAttics() })).id;
});
test.afterAll(async () => {
  await backend?.stop();
});

async function shoot(page: Page, theme: Theme, name: string): Promise<void> {
  const directory = join(SHOTS, FOLDER[theme]);
  await mkdir(directory, { recursive: true });
  await settle(page);
  await page.waitForTimeout(400);
  await page.screenshot({ path: join(directory, `${name}.png`), animations: 'disabled' });
}

const SIZES = [
  { name: '1440', width: 1440, height: 900 },
  { name: '1280', width: 1280, height: 720 },
  { name: '390', width: 390, height: 844 },
] as const;

for (const theme of ['dark', 'light'] as const) {
  for (const size of SIZES) {
    test(`a pasted list, ${theme}, ${size.name}`, async ({ page }) => {
      await page.setViewportSize(size);
      const open = (route: string) => openApp(page, route, { backend, theme, navCollapsed: size.width < 600 });
      const shot = (name: string) => shoot(page, theme, `paste-${name}-${size.name}`);
      await open('/places/paste');
      await shot('start');
      await open(`/places/paste?list=${list}`);
      await page.getByRole('heading', { name: /new/ }).waitFor();
      await shot('list');
      await page.getByRole('button', { name: /^Show all/ }).click();
      await page.getByRole('grid').scrollIntoViewIfNeeded();
      await shot('all');
      await open('/devices');
      await shot('devices');
      await open(`/devices/${campus.devices['SW-04']}`);
      await shot('device');
      await page.getByRole('button', { name: 'Change the place' }).click();
      await shot('device-place');
      await open('/devices');
      await page.getByRole('button', { name: 'Add device' }).first().click();
      await page.getByRole('combobox', { name: 'Place' }).scrollIntoViewIfNeeded();
      await page.getByRole('combobox', { name: 'Place' }).fill('closet');
      await shot('add-device');
      await open('/devices');
      await page.getByRole('button', { name: 'Import' }).first().click();
      await page
        .getByRole('textbox', { name: 'Devices to import' })
        .fill('name,address,place\nSW-31,10.20.0.41,Building B / Closet 2A\nSW-32,10.20.0.42,Building D\nSW-33,10.20.0.43,Floor 1\n');
      await page.getByRole('button', { name: 'Import 3 devices' }).waitFor();
      await shot('import');
    });
  }

  test(`the phone, ${theme}`, async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await openApp(page, '/places', { backend, theme, navCollapsed: true });
    await goTo(page, '/go/find');
    await shoot(page, theme, 'go-find');
    await page.getByRole('searchbox').fill('sw-0');
    await shoot(page, theme, 'go-find-things');
    await page.getByRole('searchbox').fill('00:11:22:33:44:55');
    await shoot(page, theme, 'go-find-address');
    await page.getByRole('searchbox').fill('sw-20');
    await page.getByRole('button', { name: 'Set' }).click();
    await shoot(page, theme, 'go-find-set');
    await goTo(page, `/go/p/${(campus.places.b2a ?? '').replace('place:', '')}`);
    await page.getByRole('heading', { name: 'Closet 2A' }).waitFor();
    await shoot(page, theme, 'go-place');
  });
}
