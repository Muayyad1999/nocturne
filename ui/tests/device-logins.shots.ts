/**
 * `pnpm shots` — logins and certificates of cameras, photographed in every
 * state a person meets them in. A real engine, and cameras of our own that
 * really refuse, lock and change their certificates.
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
import { CAMERA_LOGIN, startCamera, type Camera } from './support/camera';
import { rpcFor, type Rpc } from './support/seed';

const run = promisify(execFile);
const UI_DIR = resolve(fileURLToPath(new URL('..', import.meta.url)));
const SHOTS = resolve(fileURLToPath(new URL('./shots/device-logins', import.meta.url)));
const THEME_FOLDER: Record<Theme, string> = { dark: 'night', light: 'day' };
const LONG = 'parking-garage-level-minus-2-ramp-north-camera-07.campus-east.example.net';

test.describe.configure({ mode: 'serial', timeout: 900_000 });
test.use({ actionTimeout: 60_000 });

let backend: Backend;
let uiDir: string;
const cameras: Record<string, Camera & { id: string }> = {};

const attempt = (rpc: Rpc, name: string, more: object = {}) =>
  rpc('logins.try', { device_id: cameras[name]!.id, port: cameras[name]!.port, ...more }).catch(() => undefined);

test.beforeAll(async () => {
  test.setTimeout(900_000);
  uiDir = await mkdtemp(join(tmpdir(), 'nocturne-ui-'));
  await run('pnpm', ['exec', 'vite', 'build', '--outDir', uiDir, '--emptyOutDir'], { cwd: UI_DIR, timeout: 240_000 });
  backend = await startBackend({ uiDir });
});

test.afterAll(async () => {
  for (const camera of Object.values(cameras)) await camera.close();
  await backend?.stop();
  if (uiDir) await rm(uiDir, { recursive: true, force: true });
});

async function shoot(page: Page, theme: Theme, name: string): Promise<void> {
  const directory = join(SHOTS, THEME_FOLDER[theme]);
  await mkdir(directory, { recursive: true });
  await settle(page);
  await page.screenshot({ path: join(directory, `${name}.png`), animations: 'disabled' });
}

/** A desk's window, the smallest of the desktop application, a phone, and from right to left. */
async function everywhere(page: Page, theme: Theme, name: string, also: () => Promise<void> = async () => undefined): Promise<void> {
  await also();
  await shoot(page, theme, name);
  for (const [width, height] of [[1100, 700], [390, 760]] as const) {
    await page.setViewportSize({ width, height });
    await also();
    await shoot(page, theme, `${name}-${width}`);
  }
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.evaluate(() => (document.documentElement.dir = 'rtl'));
  await also();
  await shoot(page, theme, `${name}-rtl`);
  await page.evaluate(() => (document.documentElement.dir = 'ltr'));
}

test('before there is anything', async ({ page }) => {
  await openApp(page, '/settings/security', { backend });
  await page.getByText('No certificate yet').scrollIntoViewIfNeeded();
  await shoot(page, 'dark', 'empty');
  await page.getByRole('button', { name: 'Try a login…' }).click();
  await shoot(page, 'dark', 'empty-drawer');
});

test('the cameras', async ({ request }) => {
  const rpc = rpcFor(request, backend);
  const { id: credential_id } = await rpc<{ id: string }>('credentials.create', { name: 'Cameras', ...CAMERA_LOGIN });
  for (const [at, name] of ['Gate', 'Yard', 'Lobby', 'Barn', LONG].entries()) {
    // Each at an address of its own, as they are: what is tried at one counts for all that are there.
    const host = `127.0.0.${at + 2}`;
    const camera = await startCamera({ tls: name !== 'Barn', host });
    const { id } = await rpc<{ id: string }>('devices.create', {
      name,
      address: host,
      transport: 'none',
      profile: 'uniview_camera',
      credential_id,
    });
    cameras[name] = { ...camera, id };
  }
  for (let number = 1; number <= 40; number += 1) {
    await rpc('devices.create', {
      name: `Hall ${number}`,
      address: `192.0.2.${number}`,
      transport: 'none',
      profile: 'uniview_camera',
      credential_id,
    });
  }
  for (const name of ['Gate', 'Lobby', LONG]) await attempt(rpc, name);
  for (const password of ['one', 'two']) await attempt(rpc, 'Yard', { username: 'guard', password });
  await attempt(rpc, LONG, { username: 'guard', password: 'one' });
});

for (const theme of ['dark', 'light'] as const) {
  test(`${THEME_FOLDER[theme]}: the lists, one login, a try and a question`, async ({ page, request }) => {
    const rpc = rpcFor(request, backend);
    await openApp(page, '/settings/security', { backend, theme });
    const logins = page.getByRole('table', { name: 'Logins at cameras and recorders' });
    const heading = page.getByRole('heading', { name: 'Logins at cameras and recorders' });
    await logins.getByText('Refused or locked').first().waitFor();
    const up = () => heading.evaluate((node) => node.scrollIntoView({ block: 'start' }));
    await everywhere(page, theme, 'lists', up);

    await logins.getByRole('button', { name: 'Look at it… Yard, Typed by hand' }).click();
    const drawer = page.getByRole('dialog', { name: 'Login at Yard' });
    await drawer.getByText('One more wrong try could lock').waitFor();
    await everywhere(page, theme, 'refused');
    await drawer.getByRole('button', { name: 'Close' }).click();

    await logins.getByRole('button', { name: 'Look at it… Gate, Cameras' }).click();
    const gate = page.getByRole('dialog', { name: 'Login at Gate' });
    await gate.getByRole('button', { name: 'Try it' }).click();
    await gate.getByText('The login works').waitFor();
    await everywhere(page, theme, 'worked', () => gate.getByText('The login works').scrollIntoViewIfNeeded());
    await gate.getByRole('button', { name: 'Close' }).click();

    await logins.getByRole('button', { name: 'Look at it… Barn, Cameras' }).click();
    const barn = page.getByRole('dialog', { name: 'Login at Barn' });
    await barn.getByText('Where and how').click();
    await barn.getByLabel('Way in').selectOption('rtsp');
    await shoot(page, theme, 'typed-where');
    await barn.getByLabel('Way in').selectOption('');
    await barn.getByRole('textbox', { name: 'Port' }).fill(String(cameras.Barn!.port));
    await barn.getByRole('button', { name: 'Try it' }).click();
    const http = barn.getByRole('button', { name: /^Ask over HTTP/ });
    await http.waitFor();
    await everywhere(page, theme, 'no-https', () => http.scrollIntoViewIfNeeded());
    await barn.getByRole('button', { name: 'Close' }).click();

    for (const name of [LONG, 'Lobby']) {
      await cameras[name]!.resets();
      await attempt(rpc, name);
    }
    const question = page.getByRole('dialog', { name: /shows another certificate than before/ });
    await question.waitFor();
    await everywhere(page, theme, 'question');
    await question.getByRole('button', { name: /see all$/ }).click();
    const certificates = page.getByRole('heading', { name: 'Certificates of devices' });
    await everywhere(page, theme, 'certificates', () => certificates.evaluate((node) => node.scrollIntoView({ block: 'start' })));
    for (const { device_id, port, presented } of await rpc<
      { device_id: string; port: number; presented: { sha256: string } }[]
    >('certificates.refused')) {
      await rpc('certificates.trust', { device_id, port, sha256: presented.sha256 });
    }
  });
}
