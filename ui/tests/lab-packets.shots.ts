/**
 * `pnpm shots`: packets being followed, one that died, traffic, faults and
 * their marks, in both themes, at the sizes the screen has to work at and on a
 * phone.
 */

import { execFile } from 'node:child_process';
import { mkdir, mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { expect, test, type Page } from '@playwright/test';
import type { LabView } from '../src/api/types/lab';
import { openApp, settle, type Theme } from './support/app';
import { startBackend, type Backend } from './support/backend';
import { rpcFor } from './support/seed';

const run = promisify(execFile);
const UI_DIR = resolve(fileURLToPath(new URL('..', import.meta.url)));
const SHOTS = resolve(fileURLToPath(new URL('./shots/lab-packets', import.meta.url)));
const FOLDER: Record<Theme, string> = { dark: 'night', light: 'day' };

const SIZES = {
  wide: { width: 1440, height: 900 },
  small: { width: 1280, height: 720 },
  phone: { width: 390, height: 844 },
} as const;

test.describe.configure({ mode: 'serial', timeout: 180_000 });

let backend: Backend;
let uiDir: string;

test.beforeAll(async () => {
  test.setTimeout(420_000);
  uiDir = await mkdtemp(join(tmpdir(), 'nocturne-ui-'));
  await run('pnpm', ['exec', 'vite', 'build', '--outDir', uiDir, '--emptyOutDir'], {
    cwd: UI_DIR,
    timeout: 300_000,
  });
  backend = await startBackend({ uiDir });
});

test.afterAll(async () => {
  await backend?.stop();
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

for (const theme of ['dark', 'light'] as const) {
  test(`packets, traffic and faults, ${theme}`, async ({ page, request }) => {
    const rpc = rpcFor(request, backend);
    const made = await rpc<LabView>('labs.create', { example: 'demo' });
    const route = `/lab/${made.id}`;
    await openApp(page, `${route}?mode=packets`, { theme, backend });
    await shoot(page, theme, 'stopped');
    const lab = await rpc<LabView>('labs.start', { id: made.id });
    const panel = page.getByRole('region', { name: 'Packets' });
    const form = page.getByRole('form', { name: 'Send a test packet' });
    const send = async (to: string) => {
      await form.getByLabel('From').selectOption('Staff-PC1');
      await form.getByLabel('To').fill(to);
      await form.getByRole('button', { name: 'Send' }).click();
      await expect(panel.getByText(/^It (arrived|did not arrive)/)).toBeVisible({ timeout: 30_000 });
    };
    await expect(panel.getByText('Recording', { exact: true })).toBeVisible({ timeout: 30_000 });
    await shoot(page, theme, 'recording');
    await send('SRV1');
    await send('SRV1');
    await page.getByRole('listbox', { name: 'Recorded packets' }).getByRole('option').filter({ hasText: 'Came in' }).nth(3).click();
    await shoot(page, theme, 'on-its-way');
    await send('203.0.113.77');
    await panel.getByRole('button', { name: 'Show where' }).click();
    await shoot(page, theme, 'dropped');

    const id = (name: string) => lab.snapshot.nodes.find((node) => node.name === name)?.id;
    const link = lab.snapshot.links.find((one) => one.a === id('AS1') && one.b === id('DS1')) ??
      lab.snapshot.links.find((one) => one.a === id('DS1') && one.b === id('AS1'));
    const broken = [
      { packet_loss: { link: link?.id, percent: 35 } },
      { high_cpu: { node: id('DS2'), percent: 90 } },
      { power_off: { node: id('AS2') } },
    ];
    for (const fault of broken) await rpc('labs.fault.inject', { lab_id: lab.id, fault });
    await openApp(page, `${route}?panel=faults`, { theme, backend });
    await expect(page.getByText('35 % of what crosses it is lost', { exact: true })).toBeVisible();
    await shoot(page, theme, 'faults');
    await page.getByRole('dialog').getByRole('button', { name: 'Close' }).click();
    await page.locator(`[data-cable-id="${link?.id}"] [data-fault]`).click();
    await shoot(page, theme, 'broken-cable');
    await page.getByRole('button', { name: /^DS2,/ }).click({ button: 'right' });
    await shoot(page, theme, 'menu');
    await openApp(page, `${route}?panel=traffic`, { theme, backend });
    await expect(page.getByText('Offered').first()).toBeVisible();
    await page.waitForTimeout(2_500);
    await shoot(page, theme, 'traffic');
    await rpc('labs.stop', { id: lab.id });
  });
}
