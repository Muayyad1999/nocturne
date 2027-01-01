/**
 * `pnpm shots`: cameras on a network that really runs, in both themes.
 *
 * Two switches that can be asked, two small ones that cannot, and the list of
 * forty that was pasted: twelve have a port of their own, fourteen hang on a
 * box the list names, nine behind one nobody has named, five nowhere. An
 * empty or an all-green list would show nothing of what this screen is for.
 */

import { execFile } from 'node:child_process';
import { mkdir, mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { expect, test, type Page } from '@playwright/test';
import { openApp, settle, type Theme } from './support/app';
import { jobDone, readSwitches, SHEET, startNetwork, type World } from './support/cameras';

const run = promisify(execFile);
const UI_DIR = resolve(fileURLToPath(new URL('..', import.meta.url)));
const SHOTS = resolve(fileURLToPath(new URL('./shots/cameras', import.meta.url)));
const FOLDER: Record<Theme, string> = { dark: 'night', light: 'day' };

test.describe.configure({ mode: 'serial', timeout: 900_000 });

let world: World;
let uiDir: string;

test.beforeAll(async () => {
  test.setTimeout(900_000);
  uiDir = await mkdtemp(join(tmpdir(), 'nocturne-ui-'));
  await run('pnpm', ['exec', 'vite', 'build', '--outDir', uiDir, '--emptyOutDir', '--logLevel', 'error'], {
    cwd: UI_DIR,
    shell: process.platform === 'win32',
  });
  world = await startNetwork({ uiDir });
});
test.afterAll(async () => {
  await world?.stop();
  if (uiDir) await rm(uiDir, { recursive: true, force: true });
});

const SIZES = { wide: [1440, 900], low: [1280, 720], phone: [390, 844] } as const;

async function shoot(page: Page, theme: Theme, name: string, size: keyof typeof SIZES = 'wide') {
  const [width, height] = SIZES[size];
  await page.setViewportSize({ width, height });
  await settle(page);
  await mkdir(join(SHOTS, FOLDER[theme]), { recursive: true });
  await page.screenshot({ path: join(SHOTS, FOLDER[theme], `${name}-${size}.png`) });
}

const both = async (page: Page, route: string, act: (theme: Theme) => Promise<void>) => {
  for (const theme of ['dark', 'light'] as const) {
    await page.setViewportSize({ width: 1440, height: 900 });
    await openApp(page, route, { backend: world.backend, theme });
    await act(theme);
  }
};

test('the first steps', async ({ page }) => {
  await both(page, '/cameras', async (theme) => {
    await expect(page.getByRole('heading', { name: 'Your switches' })).toBeVisible();
    await shoot(page, theme, 'first');
    await shoot(page, theme, 'first', 'phone');
  });
});

test('a list that was just pasted', async ({ page }) => {
  await both(page, '/cameras', async (theme) => {
    await page.getByRole('button', { name: 'Paste, import or type' }).click();
    await page.getByLabel('The list').fill(SHEET);
    await expect(page.getByRole('button', { name: 'Add 40 cameras' })).toBeVisible();
    await shoot(page, theme, 'paste');
    await shoot(page, theme, 'paste', 'phone');
    // Lines out of a head: what stands behind the address may be a login.
    await page.getByRole('textbox', { name: 'The list' }).fill(
      'Gate 3 192.0.2.14 admin word\nYard 192.0.2.15 north door\nRoof 192.0.2.16',
    );
    await expect(page.getByRole('button', { name: 'Add 3 cameras' })).toBeVisible();
    await shoot(page, theme, 'paste-held');
  });
});

test('the list, a camera and what can be done', async ({ page }) => {
  const { rpc, switches } = world;
  await rpc('devices.update', { id: switches['SW-CORE'], site: 'Main building' });
  await rpc('devices.update', { id: switches['SW-B2'], site: 'Building B' });
  await readSwitches(world);
  const read = await rpc<{ rows: unknown[] }>('cameras.import.read', { text: SHEET });
  await jobDone(
    rpc,
    await rpc('cameras.add', {
      rows: read.rows,
      how: 'import',
      boxes: [{ name: 'ATTIC-B', building: 'Building B', hangs_on: 'SW-B2 Gi1/0/20' }],
    }),
  );
  const { rows } = await rpc<{ rows: { device_id: string }[] }>('cameras.list', { q: 'Hall 1' });
  await both(page, '/cameras', async (theme) => {
    await expect(page.getByRole('table', { name: 'Cameras' })).toBeVisible();
    await shoot(page, theme, 'list');
    await shoot(page, theme, 'list', 'low');
    await shoot(page, theme, 'list', 'phone');
  });
  // Alone on a port of a switch that can be asked: a small one may stand between.
  await both(page, '/cameras', async (theme) => {
    await page.getByRole('button', { name: /hang on a port directly or through something/ }).click();
    await expect(page.getByRole('button', { name: /^A small switch stands between/ }).first()).toBeVisible();
    await shoot(page, theme, 'small-switch');
  });
  await both(page, '/cameras?place=Building+B&by=state', async (theme) => {
    await page.getByRole('checkbox').nth(2).click();
    await shoot(page, theme, 'selected');
    await page.getByRole('button', { name: 'Name…' }).click();
    await shoot(page, theme, 'names');
  });
  await both(page, '/cameras?q=hall', async (theme) => {
    await page.getByRole('table').getByRole('button', { name: /SW-CORE/ }).first().click();
    await shoot(page, theme, 'door');
  });
  await both(page, `/cameras?box=${switches['SW-CORE']}&port=Gi1/0/8`, (theme) => shoot(page, theme, 'name-box'));
  await both(page, `/cameras/c/${rows[0]?.device_id}`, async (theme) => {
    await expect(page.getByText('Where it hangs')).toBeVisible();
    await shoot(page, theme, 'camera');
    await shoot(page, theme, 'camera', 'phone');
    await page.goto(`${page.url()}?edit=1`);
    await shoot(page, theme, 'edit');
  });
  // Written from right to left, with a name and a building nobody made short.
  const long = await rpc<{ rows: { device_id: string; rev: number }[] }>('cameras.list', { q: 'Attic 3' });
  await rpc('cameras.save', {
    rows: [
      {
        device_id: long.rows[0]?.device_id,
        rev: long.rows[0]?.rev,
        set: { name: 'الكاميرا فوق المدخل الشمالي للمبنى الإداري القديم بجانب موقف السيارات', looks_at: 'البوابة ٣' },
      },
    ],
  });
  await both(page, '/cameras', async (theme) => {
    await page.evaluate(() => document.documentElement.setAttribute('dir', 'rtl'));
    await shoot(page, theme, 'rtl');
  });
  await both(page, '/cameras/first', async (theme) => {
    await shoot(page, theme, 'first-later');
  });
  await both(page, '/settings/cameras', (theme) => shoot(page, theme, 'settings'));
  await both(page, '/', async (theme) => {
    await page.keyboard.press('ControlOrMeta+k');
    await page.keyboard.type('14');
    await expect(page.getByRole('group', { name: 'Cameras' })).toBeVisible();
    await shoot(page, theme, 'palette');
  });
});
