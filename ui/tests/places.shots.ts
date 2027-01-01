/**
 * `pnpm shots` — Places, in both themes, at 1440×900, 1280×720 and on a
 * phone, against a real engine with a small campus in it. The pictures are
 * there to be looked at; nothing is compared.
 */

import { mkdir } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { test, type Page } from '@playwright/test';
import { openApp, settle, type Theme } from './support/app';
import { type Backend, startBackend } from './support/backend';
import { type Campus, seedCampus, seedSwitches } from './support/places';
import { rpcFor } from './support/seed';

const SHOTS = resolve(fileURLToPath(new URL('./shots', import.meta.url)));
const FOLDER: Record<Theme, string> = { dark: 'night', light: 'day' };

test.describe.configure({ mode: 'serial', timeout: 300_000 });

let backend: Backend;
let first: Backend;
let campus: Campus;
const id = (tmp: string) => (campus.places[tmp] ?? '').replace('place:', '');

test.beforeAll(async ({ request }) => {
  test.setTimeout(600_000);
  backend = await startBackend({ uiDir: 'dist' });
  campus = await seedCampus(rpcFor(request, backend));
  first = await startBackend({ uiDir: 'dist' });
  const rpc = rpcFor(request, first);
  await seedSwitches(rpc, 20, { site: 'HQ' });
});

test.afterAll(async () => {
  await backend?.stop();
  await first?.stop();
});

async function shoot(page: Page, theme: Theme, name: string): Promise<void> {
  const directory = join(SHOTS, FOLDER[theme]);
  await mkdir(directory, { recursive: true });
  await settle(page);
  await page.screenshot({ path: join(directory, `${name}.png`), animations: 'disabled' });
}

const SIZES = [
  { name: '1440', width: 1440, height: 900 },
  { name: '1280', width: 1280, height: 720 },
  { name: '390', width: 390, height: 844 },
] as const;

for (const theme of ['dark', 'light'] as const) {
  for (const size of SIZES) {
    test(`places, ${theme}, ${size.name}`, async ({ page }) => {
      await page.setViewportSize(size);
      const navCollapsed = size.width < 600;
      const pages: [string, string, string?][] = [
        ['overview', '/places'],
        ['now', `/places/p/${id('b')}`],
        ['closet', `/places/p/${id('b2a')}`],
        ['things', `/places/p/${id('b')}?tab=things`],
        ['about', `/places/p/${id('b2a')}?tab=about`],
        ['edit', `/places/p/${id('b')}?tab=about&edit=yes`],
        ['history', '/places/history?step=2'],
        ['without', '/places/without'],
        ['set', '/places/set'],
        ['thing', `/places/p/${id('b2a')}?tab=things&thing=gear:dev:${campus.devices['SW-02']}`],
        ['settings', '/settings/places'],
      ];
      for (const [name, route] of pages) {
        await openApp(page, route, { backend, theme, navCollapsed });
        await page.waitForTimeout(400);
        await shoot(page, theme, `places-${name}-${size.name}`);
      }
      await openApp(page, '/places', { backend: first, theme, navCollapsed });
      await page.getByRole('link', { name: 'Set buildings' }).waitFor();
      await shoot(page, theme, `places-first-${size.name}`);
    });
  }
}
