/**
 * `pnpm shots` — what the lab says of itself: the three things to try, a twin
 * being built and its report, a copy beside its device, a stopped lab, in
 * both themes, at the sizes the screen has to work at and on a phone.
 */

import { execFile } from 'node:child_process';
import { mkdir, mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { expect, test, type Page } from '@playwright/test';
import { openApp, settle, type Theme } from './support/app';
import { startBackend, type Backend } from './support/backend';
import { rpcFor } from './support/seed';
import { realSwitches } from './support/switches';

const run = promisify(execFile);
const UI_DIR = resolve(fileURLToPath(new URL('..', import.meta.url)));
const SHOTS = resolve(fileURLToPath(new URL('./shots/lab-truth', import.meta.url)));
const FOLDER: Record<Theme, string> = { dark: 'night', light: 'day' };

const SIZES = {
  wide: { width: 1440, height: 900 },
  small: { width: 1280, height: 720 },
  phone: { width: 390, height: 844 },
} as const;

test.describe.configure({ mode: 'serial', timeout: 420_000 });

let backend: Backend;
let uiDir: string;

test.beforeAll(async () => {
  test.setTimeout(420_000);
  uiDir = await mkdtemp(join(tmpdir(), 'nocturne-ui-'));
  await run('pnpm', ['exec', 'vite', 'build', '--outDir', uiDir, '--emptyOutDir'], {
    cwd: UI_DIR,
    timeout: 300_000,
  });
});

// Each theme tells the whole story from an empty application.
test.beforeEach(async () => {
  backend = await startBackend({ uiDir });
});

test.afterEach(async () => {
  await backend?.stop();
});

test.afterAll(async () => {
  if (uiDir) await rm(uiDir, { recursive: true, force: true });
});

/** The page as it is, at every size. */
async function shoot(page: Page, theme: Theme, name: string): Promise<void> {
  const directory = join(SHOTS, FOLDER[theme]);
  await mkdir(directory, { recursive: true });
  for (const [size, viewport] of Object.entries(SIZES)) {
    await page.setViewportSize(viewport);
    await settle(page);
    await page.screenshot({ path: join(directory, `${name}-${size}.png`), animations: 'disabled' });
  }
  await page.setViewportSize(SIZES.wide);
}

const node = (page: Page, name: string) =>
  page.getByRole('button', { name: new RegExp(`^${name},`) });

for (const theme of ['dark', 'light'] as const) {
  test(`what the lab says of itself — ${theme}`, async ({ page, request }) => {
    const rpc = rpcFor(request, backend);

    await openApp(page, '/', { theme, backend });
    await page.getByRole('button', { name: 'Start the demo network' }).click();
    const tips = page.getByRole('region', { name: /Three things to try now/ });
    await expect(tips).toBeVisible({ timeout: 60_000 });
    await shoot(page, theme, 'demo-reading');
    await expect(tips.getByRole('link')).toHaveCount(3, { timeout: 120_000 });
    await shoot(page, theme, 'demo-ready');
    await tips.getByRole('link', { name: /Ask where/ }).click();
    await expect(page.getByText('The port it decided on')).toBeVisible({ timeout: 30_000 });
    await shoot(page, theme, 'demo-where');
    await openApp(page, '/', { theme, backend });
    await tips.getByRole('link', { name: /Cut the cable/ }).click();
    await expect(page.getByRole('button', { name: 'Remove cable' })).toBeVisible();
    await shoot(page, theme, 'demo-cable');
    await node(page, 'DS2').click();
    await page.getByRole('button', { name: 'Cable…' }).click();
    await shoot(page, theme, 'cable-dialog');
    await page.keyboard.press('Escape');
    await page.getByRole('button', { name: 'Stop' }).click();
    // Nothing was typed into it, so nothing is asked.
    await expect(page.getByText('Stopped', { exact: true })).toBeVisible({ timeout: 30_000 });
    await shoot(page, theme, 'stopped');

    await realSwitches(rpc);
    await rpc('devices.create', {
      name: 'a-switch-with-a-rather-long-name-in-building-seven',
      address: '127.0.0.1',
      port: 1,
      profile: 'cisco_ios',
    });
    for (const name of ['branch-1', 'branch-2', 'branch-3', 'branch-4']) {
      await rpc('devices.create', { name, address: '127.0.0.1', port: 1, profile: 'mikrotik_routeros' });
    }
    await openApp(page, '/lab', { theme, backend });
    await shoot(page, theme, 'list');
    await page.getByRole('button', { name: 'New lab' }).first().click();
    await page.getByRole('radio', { name: /Campus/ }).click();
    await shoot(page, theme, 'new-lab');
    await page.keyboard.press('Escape');

    await page.getByRole('button', { name: 'Twin the real network…' }).click();
    const drawer = page.getByRole('dialog', { name: 'Build a lab from the real network' });
    await expect(drawer.getByText(/Cisco IOS/).first()).toBeVisible();
    await shoot(page, theme, 'twin-pick');
    for (const box of await drawer.getByRole('checkbox').all()) await box.check();
    await expect(drawer.getByText(/This will not be a twin of that network/)).toBeVisible();
    await shoot(page, theme, 'twin-chosen');
    for (const box of await drawer.getByRole('checkbox', { name: /branch-/ }).all()) await box.uncheck();
    await drawer.getByRole('button', { name: 'Build the twin' }).click();
    await expect(drawer.getByRole('list', { name: 'Building the twin' })).toBeVisible();
    const directory = join(SHOTS, FOLDER[theme]);
    await page.screenshot({ path: join(directory, 'twin-steps.png') });
    await expect(drawer.getByText(/2 devices, 1 cable/)).toBeVisible({ timeout: 180_000 });
    await shoot(page, theme, 'twin-report');
    await drawer
      .getByRole('region', { name: 'south-core' })
      .getByRole('button', { name: 'Show both side by side' })
      .click();
    await expect(drawer.getByRole('region', { name: 'show vlan brief' })).toBeVisible();
    await shoot(page, theme, 'twin-beside');
    await drawer.getByRole('button', { name: /^Open / }).click();
    await node(page, 'SOUTH-CORE').click();
    await shoot(page, theme, 'copy');
    await page.getByRole('button', { name: 'Beside south-core…' }).click();
    await expect(page.getByRole('region', { name: 'show ip interface brief' })).toBeVisible();
    await shoot(page, theme, 'copy-beside');
  });
}
