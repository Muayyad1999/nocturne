/**
 * `pnpm shots` — the history of a configuration, photographed in both themes
 * at a desk, on a small notebook and on a phone.
 *
 * The switches are simulated and the history is real: three edits by hand,
 * one change of ours that saved, one edit nobody saved, and a second switch
 * that does the same job with one VLAN different.
 */

import { mkdir } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { expect, test, type Page } from '@playwright/test';
import {
  applyChange,
  atTheConsole,
  backUp,
  CONFIGURED,
  startLab,
  startStage,
  typeAt,
  type Stage,
} from './config-support';
import { openApp, settle, type Theme } from './support/app';
import type { Backend } from './support/backend';
import { rpcFor } from './support/seed';

const SHOTS = resolve(fileURLToPath(new URL('./shots/config-versions', import.meta.url)));
const SIZES = {
  desk: { width: 1440, height: 900 },
  notebook: { width: 1280, height: 720 },
  phone: { width: 390, height: 844 },
} as const;
const THEMES: readonly Theme[] = ['dark', 'light'];

test.describe.configure({ mode: 'serial', timeout: 900_000 });

let stage: Stage;
let backend: Backend;
let device = '';
let other = '';

const text = (name: string, address: string, vlan: number) =>
  CONFIGURED.replace('hostname SW1', `hostname ${name}`)
    .replace(' no ip address\n shutdown', ` ip address ${address} 255.255.255.0`)
    .replace(' description reception desk', ` description reception desk\n switchport access vlan ${vlan}`);

test.beforeAll(async ({ request }) => {
  test.setTimeout(900_000);
  stage = await startStage();
  backend = stage.backend;
  const rpc = rpcFor(request, backend);
  const lab = await startLab(rpc, 'Campus', ['access-sw-1', 'access-sw-2']);
  device = lab.devices['access-sw-1']!;
  other = lab.devices['access-sw-2']!;
  await atTheConsole(rpc, lab.id, 'access-sw-1', text('access-sw-1', '10.0.99.11', 10));
  await atTheConsole(rpc, lab.id, 'access-sw-2', text('access-sw-2', '10.0.99.12', 20));
  await backUp(rpc, [device, other]);
  for (const words of ['guest desk', 'visitors and couriers', 'reception']) {
    await typeAt(rpc, device, [
      'configure terminal',
      'interface FastEthernet0/2',
      `description ${words}`,
      'end',
      'write memory',
    ]);
    await backUp(rpc, [device]);
  }
  await applyChange(rpc, 'Printer on the second floor gets its own port', device, [
    'interface FastEthernet0/3',
    'description printer, second floor',
    'switchport access vlan 30',
    'exit',
  ]);
  await typeAt(rpc, device, [
    'configure terminal',
    'interface FastEthernet0/4',
    'description somebody was in a hurry',
    'end',
  ]);
  await backUp(rpc, [device]);
});

test.afterAll(async () => {
  await stage?.stop();
});

for (const theme of THEMES) {
  for (const [size, viewport] of Object.entries(SIZES)) {
    test(`history — ${theme}, ${size}`, async ({ page }) => {
      test.setTimeout(300_000);
      await page.setViewportSize(viewport);
      const shoot = async (name: string, whole = false) => {
        const directory = join(SHOTS, size, theme === 'dark' ? 'night' : 'day');
        await mkdir(directory, { recursive: true });
        await settle(page);
        await page.screenshot({
          path: join(directory, `${name}.png`),
          animations: 'disabled',
          fullPage: whole,
        });
      };
      const open = (route: string) => openApp(page, route, { backend, theme, navCollapsed: size === 'phone' });
      const line = (part: Page) => part.getByTestId('diff-line').first();

      await open('/config/backups');
      await expect(page.getByTestId('compare-pair')).toHaveCount(0);
      await expect(page.getByRole('table', { name: 'Backup coverage' })).toBeVisible();
      await shoot('backups');

      await open(`/config/history?device=${device}`);
      await expect(line(page)).toBeVisible();
      await shoot('version');

      await page.getByRole('tab', { name: 'Whole text' }).click();
      await expect(page.getByRole('textbox', { name: /Running configuration, version/ })).toBeVisible();
      await shoot('whole-text');

      await open(`/config/history?device=${device}&kind=startup`);
      await expect(line(page)).toBeVisible();
      await shoot('saved-by-a-change');

      await open(`/config/history?device=${device}&view=unsaved`);
      await expect(page.getByTestId('unsaved-sentence')).toBeVisible();
      await shoot('unsaved');

      await open(`/config/history?device=${device}&view=device`);
      await expect(page.getByText('Choose the device to compare')).toBeVisible();
      await shoot('compare-which');
      await open(`/config/history?device=${device}&view=device&with=${other}`);
      await expect(line(page)).toBeVisible();
      await shoot('compare-devices');
      await open(`/config/history?device=${device}&view=device&with=${other}&own=hide`);
      await page.getByTestId('own-lines').getByRole('button', { name: 'Show them' }).click();
      await shoot('compare-devices-own');

      await open('/config/search?q=description');
      await page.getByTestId('search-hit').filter({ hasText: 'somebody was in a hurry' }).getByRole('link').click();
      await expect(page.locator('.ncfg-line')).toBeVisible();
      await shoot('search-hit');

      await open(`/config/history?device=${device}`);
      await page.getByRole('button', { name: 'Actions for these versions' }).click();
      await shoot('menu');
      await page.getByRole('menuitem', { name: 'Delete old versions…' }).click();
      await page.getByRole('radio', { name: /Every version/ }).check({ force: true });
      await expect(page.getByTestId('deletion-plan')).toContainText('go');
      await shoot('delete');
      await page.keyboard.press('Escape');
    });
  }
}
