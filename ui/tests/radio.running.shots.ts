/**
 * `pnpm shots` — PNGs of the radio links in the running application, in every
 * state it can be in today: no device, devices of types that read no radio, a
 * device type of one's own before and after its first read, a link, a read
 * that failed, a link in a lab, a deleted lab and a locked vault.
 *
 * `radio.shots.ts` has the states that only a later version can be in, from
 * answers that were made up for it.
 */

import { execFile } from 'node:child_process';
import { mkdir, mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { test, type Page } from '@playwright/test';
import { openApp, settle, type Theme } from './support/app';
import { startBackend, type Backend } from './support/backend';
import { masterRows, radioConsole, radioLab, radioType, readRadios, slaveRows, type RadioConsole } from './support/radioDevice';
import { rpcFor } from './support/seed';

// One after the other, so that the interface is built once.
test.describe.configure({ mode: 'serial', timeout: 300_000 });

const UI_DIR = resolve(fileURLToPath(new URL('..', import.meta.url)));
/** An interface built beforehand, for going through these quickly. */
const prebuilt = process.env.NOCTURNE_UI_DIST;
let uiDir: string;

test.beforeAll(async () => {
  test.setTimeout(300_000);
  uiDir = prebuilt ?? (await mkdtemp(join(tmpdir(), 'nocturne-ui-')));
  if (prebuilt) return;
  await promisify(execFile)('pnpm', ['exec', 'vite', 'build', '--outDir', uiDir, '--emptyOutDir'], {
    cwd: UI_DIR,
    timeout: 180_000,
  });
});

test.afterAll(async () => {
  if (uiDir && !prebuilt) await rm(uiDir, { recursive: true, force: true });
});

const SHOTS = resolve(fileURLToPath(new URL('./shots', import.meta.url)));
const FOLDER: Record<Theme, string> = { dark: 'night', light: 'day' };

async function shoot(page: Page, theme: Theme, name: string, height = 900, width = 1440): Promise<void> {
  await page.setViewportSize({ width, height });
  await settle(page);
  const folder = join(SHOTS, FOLDER[theme]);
  await mkdir(folder, { recursive: true });
  await page.screenshot({ path: join(folder, `radio-running-${name}.png`) });
}

for (const theme of ['dark', 'light'] as const) {
  test(`the radio links of a real engine, ${theme}`, async ({ page, request }) => {
    const backend: Backend = await startBackend({ uiDir });
    const rpc = rpcFor(request, backend);
    const consoles: RadioConsole[] = [];
    const open = async (route = '/monitoring/radio', until = 'What was read') => {
      await openApp(page, route, { backend, theme });
      await page.getByText(until).first().waitFor();
    };
    try {
      await open(undefined, 'This version of Nocturne cannot read radios yet');
      await shoot(page, theme, 'no-device');
      await rpc('devices.create', { name: 'MikroTik roof', address: '192.0.2.7', profile: 'mikrotik_routeros' });
      await rpc('devices.create', { name: 'Switch', address: '192.0.2.8', profile: 'cisco_ios' });
      await open();
      await shoot(page, theme, 'no-type');
      await shoot(page, theme, 'no-type-760', 900, 760);

      const ends = (await rpc<{ id: string }[]>('devices.list', {})).map(({ id }) => ({ device_id: id, interface: 'wlan1' }));
      const pair = await rpc<{ id: string }>('radio.link.save', { ends });
      await open();
      await shoot(page, theme, 'by-hand');
      await openApp(page, `/monitoring/radio?link=${pair.id}`, { backend, theme });
      await page.getByText('keeps no record of the hours').waitFor();
      await shoot(page, theme, 'by-hand-link', 1600);
      await rpc('radio.link.delete', { id: pair.id });

      await radioType(rpc);
      await open();
      await shoot(page, theme, 'no-radio-device');
      const found = await rpc<{ id: string }>('devices.create', { name: 'Found by a scan', address: '192.0.2.9' });
      await open();
      await shoot(page, theme, 'type-not-known');
      await rpc('devices.delete', { ids: [found.id] });
      const tower = await radioConsole(rpc, 'TOWER-A', masterRows());
      const house = await radioConsole(rpc, 'HOUSE-7', slaveRows());
      consoles.push(tower, house);
      await open();
      await shoot(page, theme, 'never');
      await readRadios(rpc);
      await open();
      await shoot(page, theme, 'read-once');
      await readRadios(rpc, 2);
      await open();
      await shoot(page, theme, 'paired');
      await page.getByRole('link', { name: 'TOWER-A – HOUSE-7' }).click();
      await page.getByText('keeps no record of the hours').waitFor();
      await shoot(page, theme, 'link', 3000);
      await shoot(page, theme, 'link-760', 3800, 760);

      house.refuses = '% the radio is busy';
      await readRadios(rpc);
      await open();
      await shoot(page, theme, 'failed');

      const lab = await radioLab(rpc);
      await readRadios(rpc, 3);
      await open();
      await shoot(page, theme, 'lab');
      await page.getByRole('link', { name: 'Hill/R1 – Hill/R2' }).click();
      await page.getByText('keeps no record of the hours').waitFor();
      await rpc('labs.delete', { id: lab });
      await page.getByText('This link is no longer there').waitFor();
      await shoot(page, theme, 'lab-deleted');

      const credential = await rpc<{ id: string }>('credentials.create', { name: 'radios', username: 'admin', password: 'not-a-real-password' });
      for (const { id } of consoles) await rpc('devices.update', { id, credential_id: credential.id });
      await rpc('vault.set_password', { new: 'correct horse battery' });
      await rpc('vault.lock');
      await readRadios(rpc);
      await open();
      await page.getByRole('button', { name: 'Carry on without it' }).click();
      await shoot(page, theme, 'vault-locked');
      await open('/settings/device-types', 'Radio console');
      await shoot(page, theme, 'device-types');
    } finally {
      for (const console of consoles) await console.stop();
      await backend.stop();
    }
  });
}
