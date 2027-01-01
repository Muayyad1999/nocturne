/**
 * `pnpm shots` — a locked vault and a refused host key, photographed wherever
 * a person meets them: the question over a page, the band it leaves, the
 * settings page, and the rows on other screens that wait for the vault.
 *
 * All of it is a real engine: a real master password, real SSH servers whose
 * keys really changed, a channel, a forwarder and a schedule that really wait.
 */

import { execFile } from 'node:child_process';
import { mkdir, mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { request as requests, test, type APIRequestContext, type Page } from '@playwright/test';
import { goTo, openApp, settle, type Theme } from './support/app';
import { startBackend, type Backend } from './support/backend';
import { rpcFor, type Rpc } from './support/seed';
import { sshDevice, type SshDevice } from './support/ssh';

const run = promisify(execFile);
const UI_DIR = resolve(fileURLToPath(new URL('..', import.meta.url)));
const SHOTS = resolve(fileURLToPath(new URL('./shots/way-back-in', import.meta.url)));
const THEME_FOLDER: Record<Theme, string> = { dark: 'night', light: 'day' };
const THEMES: readonly Theme[] = ['dark', 'light'];
const MASTER = 'correct horse battery';
const LONG = 'access-switch-building-c-floor-03-rack-12.campus-east.example.net';

test.describe.configure({ mode: 'serial', timeout: 900_000 });
test.use({ actionTimeout: 60_000 });

let backend: Backend;
/** Outlives the tests, as the devices do, whose keys are replaced through it. */
let calls: APIRequestContext;
let uiDir: string;
let dataDir: string;

/** The devices the host key questions are about, by name. */
const devices: Record<string, SshDevice> = {};

const reach = (rpc: Rpc, name: string) => rpc('devices.test', { id: devices[name]!.id });
const forget = (rpc: Rpc, name: string) => rpc('hostkeys.forget', { host: '127.0.0.1', port: devices[name]!.port });

test.beforeAll(async () => {
  test.setTimeout(900_000);
  uiDir = process.env.NOCTURNE_UI_DIST ?? (await mkdtemp(join(tmpdir(), 'nocturne-ui-')));
  dataDir = await mkdtemp(join(tmpdir(), 'nocturne-way-back-'));
  if (process.env.NOCTURNE_UI_DIST === undefined) {
    await run('pnpm', ['exec', 'vite', 'build', '--outDir', uiDir, '--emptyOutDir'], { cwd: UI_DIR, timeout: 240_000 });
  }
  backend = await startBackend({ uiDir, dataDir });
  calls = await requests.newContext();
  const rpc = rpcFor(calls, backend);
  await rpc('settings.set', { section: 'insights', value: { auto_scan: false } });
  await rpc('settings.set', { section: 'monitoring', value: { default_interval_s: 3600 } });
  await rpc('credentials.create', { name: 'Read over SNMP', username: 'x', snmp_version: 'v2c', snmp_community: 'not-a-real-one' });
  for (const name of ['Night shift', 'Duty phone', 'Provider']) {
    await rpc('notify.channels.save', { name, kind: 'webhook', url: 'http://127.0.0.1:9/hook', own_network: true, enabled: true });
  }
  await rpc('logs.forward.save', {
    name: 'Data lake',
    kind: 'https_json',
    url: 'https://127.0.0.1:9/services/collector/event',
    token: 'a-test-token-that-is-on-no-screen',
    streams: ['syslog', 'trap', 'event', 'audit'],
  });
  for (const name of ['EDGE-1', LONG, 'EDGE-3']) {
    devices[name] = await sshDevice(rpc, name);
    await reach(rpc, name);
  }
  await rpc('schedules.save', {
    name: 'Nightly backup',
    when: { type: 'daily', at: '02:30' },
    action: { method: 'config.backup', params: { device_ids: [devices['EDGE-1']!.id], kinds: ['running'] } },
  });
  await rpc('vault.set_password', { new: MASTER });
  await rpc('alerts.raise', { severity: 'critical', title: 'Core switch unreachable', dedup_key: 'shots:core' });
});

test.afterAll(async () => {
  await calls?.dispose();
  await backend?.stop();
  for (const directory of [process.env.NOCTURNE_UI_DIST ? '' : uiDir, dataDir]) {
    if (directory) await rm(directory, { recursive: true, force: true });
  }
});

async function shoot(page: Page, theme: Theme, name: string): Promise<void> {
  const directory = join(SHOTS, THEME_FOLDER[theme]);
  await mkdir(directory, { recursive: true });
  await settle(page);
  await page.screenshot({ path: join(directory, `${name}.png`), animations: 'disabled' });
}

/** At the sizes a window really has: a desk's, the smallest of the desktop application, half a screen, a phone. */
async function atEverySize(page: Page, theme: Theme, name: string): Promise<void> {
  await shoot(page, theme, name);
  for (const [width, height] of [[1100, 700], [700, 900], [390, 760]] as const) {
    await page.setViewportSize({ width, height });
    await shoot(page, theme, `${name}-${width}`);
  }
  await page.setViewportSize({ width: 1440, height: 900 });
}

for (const theme of THEMES) {
  test(`${THEME_FOLDER[theme]}: the question for the master password`, async ({ page, request }) => {
    const rpc = rpcFor(request, backend);
    await rpc('vault.lock');
    await openApp(page, '/devices', { backend, theme });
    const gate = page.getByRole('dialog', { name: 'Unlock Nocturne' });
    await gate.getByRole('alert').waitFor();
    await atEverySize(page, theme, 'gate');

    const field = gate.getByRole('textbox', { name: 'Master password' });
    await field.fill('correct horse batter');
    await field.press('Enter');
    await gate.getByText('That is not the master password.').waitFor();
    await gate.getByRole('button', { name: 'Show the password' }).click();
    await field.dispatchEvent('keyup', { key: 'A', modifierCapsLock: true });
    await shoot(page, theme, 'gate-wrong');
    for (let tries = 0; tries < 4; tries += 1) {
      await field.press('Enter');
      await gate.getByRole('button', { name: 'Unlock', exact: true, disabled: false }).waitFor();
      await gate.getByText('That is not the master password.').waitFor();
    }
    await gate.getByText(/the next one is looked at in/).waitFor();
    await atEverySize(page, theme, 'gate-slowed');
  });

  test(`${THEME_FOLDER[theme]}: the band, and what waits on other screens`, async ({ page, request }) => {
    const rpc = rpcFor(request, backend);
    await rpc('vault.lock');
    const due = await rpc<{ id: string }>('schedules.save', {
      name: 'Backup of the edge',
      when: { type: 'interval', every_s: 10 },
      action: { method: 'config.backup', params: { device_ids: [devices['EDGE-1']!.id], kinds: ['running'] } },
    });
    await openApp(page, '/devices', { backend, theme });
    await page.getByRole('button', { name: 'Carry on without it' }).click();
    const band = page.getByRole('status').filter({ hasText: 'The vault is locked:' });
    await band.waitFor();
    await atEverySize(page, theme, 'band-devices');
    for (const [route, name] of [
      ['/', 'overview'],
      ['/terminal', 'terminal'],
      ['/topology', 'topology'],
      ['/monitoring', 'monitoring'],
      ['/monitoring/logs?pane=forwarding', 'forwarding'],
      ['/lab', 'lab'],
      ['/assistant', 'assistant'],
      ['/settings/security', 'security-locked'],
    ] as const) {
      await goTo(page, route);
      await band.waitFor();
      await page.waitForTimeout(700);
      await shoot(page, theme, `band-${name}`);
    }
    await page.setViewportSize({ width: 390, height: 760 });
    await shoot(page, theme, 'band-security-locked-390');
    await page.setViewportSize({ width: 1440, height: 900 });

    await goTo(page, '/automation/schedules');
    await page.getByText('Waits for the vault').waitFor();
    await atEverySize(page, theme, 'band-schedules');
    await rpc('schedules.delete', { id: due.id });

    await goTo(page, '/monitoring/rules');
    // The lists of this page arrive one after the other, and the channels are
    // the last: what is scrolled to before that is a row that is replaced.
    await page.getByText('Waits for the vault').last().waitFor();
    await settle(page);
    await page.getByText('Waits for the vault').last().scrollIntoViewIfNeeded();
    await shoot(page, theme, 'band-channels');
    await page.getByText('Night shift').last().dblclick();
    await page.getByRole('dialog').getByRole('button', { name: 'Unlock the vault…' }).waitFor();
    await shoot(page, theme, 'channel-locked');

    // Why a device was not reached, where a person tries it.
    await goTo(page, `/devices/${devices['EDGE-1']!.id}`);
    await page.getByRole('button', { name: 'Test', exact: true }).click();
    await page.getByRole('button', { name: 'Unlock the vault…' }).waitFor();
    await shoot(page, theme, 'test-locked');
  });

  test(`${THEME_FOLDER[theme]}: a host key that changed, and one nobody has confirmed`, async ({ page, request }) => {
    const rpc = rpcFor(request, backend);
    await rpc('vault.unlock', { password: MASTER });
    // Each theme starts with every key known and none refused: what the one
    // before left refused would be asked about first, in an order of its own.
    for (const name of Object.keys(devices)) {
      await forget(rpc, name);
      await reach(rpc, name);
    }
    const changed = ['EDGE-1', LONG, 'EDGE-3'];
    await openApp(page, '/settings/security', { backend, theme });
    await page.getByText('No key is refused').waitFor();
    await shoot(page, theme, 'security-unlocked');
    for (const name of changed) await devices[name]!.replace();

    await reach(rpc, 'EDGE-1');
    const question = page.getByRole('dialog', { name: 'EDGE-1 shows another key than before' });
    await question.waitFor();
    // One after the other: of two that are met at once the newer is asked first.
    await reach(rpc, LONG);
    await question.getByRole('button', { name: /^1 more host waits/ }).waitFor();
    await reach(rpc, 'EDGE-3');
    await question.getByRole('button', { name: /^2 more hosts wait/ }).waitFor();
    await atEverySize(page, theme, 'key-changed');

    await question.getByRole('textbox', { name: /to trust it$/ }).fill('EDGE-1');
    await question.getByRole('textbox', { name: /Nocturne compares/ }).fill('256 MD5:43:91:80:e6:6b:1f:e3:48:5a:19:e7:b3:67:57:39:41 root@edge-1');
    await shoot(page, theme, 'key-compared');
    await question.getByRole('button', { name: 'Keep refusing' }).click();
    await page.getByRole('dialog', { name: new RegExp(`^${LONG}`) }).waitFor();
    await atEverySize(page, theme, 'key-long-name');
    await page.keyboard.press('Escape');
    await page.keyboard.press('Escape');
    await page.getByRole('button', { name: /^Notifications/ }).click();
    await shoot(page, theme, 'key-in-the-bell');
    await page.keyboard.press('Escape');

    await rpc('settings.set', { section: 'connections', value: { host_key_policy: 'strict' } });
    devices['SW-7'] ??= await sshDevice(rpcFor(calls, backend), 'SW-7');
    await forget(rpc, 'SW-7');
    await reach(rpc, 'SW-7');
    await page.getByRole('button', { name: 'Look at it…', exact: true }).waitFor();
    await shoot(page, theme, 'security-refused');
    await page.setViewportSize({ width: 700, height: 900 });
    await shoot(page, theme, 'security-refused-700');
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.getByRole('button', { name: 'Look at it… SW-7' }).click();
    await page.getByRole('dialog', { name: 'SW-7 shows a key nobody has confirmed' }).waitFor();
    await atEverySize(page, theme, 'key-unknown');
    await page.keyboard.press('Escape');

    // Where a person tries a device whose key is refused.
    await goTo(page, `/devices/${devices['EDGE-3']!.id}`);
    await page.getByRole('button', { name: 'Test', exact: true }).click();
    await page.getByRole('button', { name: 'Look at the key…' }).waitFor();
    await shoot(page, theme, 'test-refused');
    await rpc('settings.set', { section: 'connections', value: { host_key_policy: 'tofu' } });
  });
}
