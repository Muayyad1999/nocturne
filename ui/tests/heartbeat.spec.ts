/**
 * A page whose connection died without a word, against a real engine.
 *
 * The browser reaches the engine through a relay (`support/relay.ts`) that
 * stops passing bytes and keeps every connection open. Nobody closes anything,
 * so only the missing sign of life tells the page that it hears nothing.
 */

import { execFile } from 'node:child_process';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { expect, test, type Page, type Request } from '@playwright/test';
import { openApp } from './support/app';
import { startBackend, type Backend } from './support/backend';
import { startRelay, type Relay } from './support/relay';

const run = promisify(execFile);
const UI_DIR = resolve(fileURLToPath(new URL('..', import.meta.url)));

test.describe.configure({ mode: 'serial', timeout: 150_000 });

let backend: Backend;
let relay: Relay;
let uiDir: string;

/** Calls the engine directly, past the relay. */
async function rpc<T = unknown>(method: string, params?: unknown): Promise<T> {
  const response = await fetch(`${backend.url}/api/rpc`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${backend.token}` },
    body: JSON.stringify({ method, params: params ?? null }),
  });
  const body = (await response.json()) as
    | { ok: true; result: T }
    | { ok: false; error: { code: string; message: string } };
  if (!body.ok) throw new Error(`${method} failed: ${body.error.code}: ${body.error.message}`);
  return body.result;
}

const raise = (title: string) =>
  rpc('alerts.raise', { rule: 'Night watch', severity: 'critical', title, dedup_key: title });

const statusBar = (page: Page) => page.getByRole('contentinfo', { name: 'Status bar' });
const online = (page: Page) => statusBar(page).getByText('Engine online', { exact: true });
const offline = (page: Page) => statusBar(page).getByText('Engine offline', { exact: true });

/** Notes every word the status bar says of the engine from now on, however briefly. */
async function listenToStatusBar(page: Page): Promise<() => Promise<string[]>> {
  await page.evaluate(() => {
    const said: string[] = [];
    Object.defineProperty(window, '__said', { value: said, configurable: true });
    const bar = document.querySelector('footer[aria-label="Status bar"]');
    if (!bar) throw new Error('there is no status bar');
    const note = () => {
      const word = /Engine (?:online|offline)|Connecting to engine/.exec(bar.textContent ?? '')?.[0];
      if (word && word !== said.at(-1)) said.push(word);
    };
    note();
    new MutationObserver(note).observe(bar, { childList: true, subtree: true, characterData: true });
  });
  return () => page.evaluate(() => [...(window as unknown as { __said: string[] }).__said]);
}

test.beforeAll(async () => {
  test.setTimeout(420_000);
  // Built outside `ui/dist`: the server crate embeds that directory, so
  // writing to it would make cargo rebuild the whole binary first.
  uiDir = await mkdtemp(join(tmpdir(), 'nocturne-ui-'));
  await run('pnpm', ['exec', 'vite', 'build', '--outDir', uiDir, '--emptyOutDir'], {
    cwd: UI_DIR,
    timeout: 240_000,
  });
  backend = await startBackend({ uiDir });
});

test.beforeEach(async () => {
  relay = await startRelay(backend.url);
});

test.afterEach(async () => {
  await relay?.stop();
});

test.afterAll(async () => {
  await backend?.stop();
  if (uiDir) await rm(uiDir, { recursive: true, force: true });
});

test('a dead connection is noticed within seconds, and what was missed is on the screen afterwards', async ({ page }) => {
  await openApp(page, '/monitoring/alerts', { backend: { ...backend, url: relay.url } });
  await expect(online(page)).toBeVisible();
  const said = await listenToStatusBar(page);

  // Longer than the silence that is the end of a stream: an engine with
  // nothing to tell is not taken for a dead one.
  await page.waitForTimeout(16_000);
  await raise('Uplink of AS1 is down');
  await expect(page.getByText('Uplink of AS1 is down').first()).toBeVisible();
  expect(await said()).toEqual(['Engine online']);

  relay.freeze();
  const cut = Date.now();
  await raise('Uplink of AS2 is down');
  await expect(offline(page)).toBeVisible({ timeout: 20_000 });
  const noticed = Date.now() - cut;
  // 12.5 s of silence; the rest is this machine's to spend.
  expect(noticed).toBeGreaterThan(5_000);
  expect(noticed).toBeLessThan(17_000);
  await expect(statusBar(page).locator('[title^="Nothing has arrived since"]')).toBeVisible();
  await expect(page.getByText('Uplink of AS2 is down')).toHaveCount(0);

  // It stays away for as long as the wire is cut, whatever is tried meanwhile.
  await page.waitForTimeout(12_000);
  await expect(offline(page)).toBeVisible();

  relay.thaw();
  await expect(online(page)).toBeVisible({ timeout: 30_000 });
  await expect(page.getByText('Uplink of AS2 is down').first()).toBeVisible();
  expect(await said()).toEqual(['Engine online', 'Engine offline', 'Engine online']);

  // And the stream that replaced the dead one brings what happens next.
  await raise('Uplink of AS3 is down');
  await expect(page.getByText('Uplink of AS3 is down').first()).toBeVisible();
});

test('what was missed is read over a connection that lives, and not over one the browser kept', async ({ page }) => {
  await openApp(page, '/monitoring/alerts', { backend: { ...backend, url: relay.url } });
  await expect(online(page)).toBeVisible();
  // The page has read its list, so the browser keeps connections to read it over.
  await raise('Uplink of AS6 is down');
  await expect(page.getByText('Uplink of AS6 is down').first()).toBeVisible();
  // A call under way when the wire is cut takes its connection with it when it
  // is given up. This is about the idle ones, which nobody gives up.
  await page.waitForTimeout(2_000);
  const unanswered = new Set<Request>();
  page.on('request', (request) => unanswered.add(request));
  page.on('requestfinished', (request) => unanswered.delete(request));
  page.on('requestfailed', (request) => unanswered.delete(request));

  relay.freeze();
  await raise('Uplink of AS4 is down');
  await expect(offline(page)).toBeVisible({ timeout: 20_000 });
  relay.forget();
  await expect(online(page)).toBeVisible({ timeout: 30_000 });
  // Three seconds to find out which of the kept connections are dead. Which
  // call would have been sent over a dead one is chance, so none may be stuck.
  await expect(page.getByText('Uplink of AS4 is down').first()).toBeVisible({ timeout: 6_000 });
  await expect.poll(() => unanswered.size, { timeout: 6_000 }).toBe(0);
});

test('a wire that is cut for a moment goes unmentioned', async ({ page }) => {
  await openApp(page, '/monitoring/alerts', { backend: { ...backend, url: relay.url } });
  await expect(online(page)).toBeVisible();
  const said = await listenToStatusBar(page);

  relay.freeze();
  await page.waitForTimeout(6_000);
  await raise('Uplink of DS1 is down');
  relay.thaw();
  await expect(page.getByText('Uplink of DS1 is down').first()).toBeVisible();
  await page.waitForTimeout(8_000);
  expect(await said()).toEqual(['Engine online']);
});

test('a change is made once, although the browser sends it again when its connection breaks', async ({ page }) => {
  await openApp(page, '/devices', { backend: { ...backend, url: relay.url } });
  await expect(online(page)).toBeVisible();
  await page.getByRole('button', { name: 'Add device' }).first().click();
  const drawer = page.getByRole('dialog');
  await drawer.getByRole('textbox', { name: 'Name', exact: true }).fill('once-only');
  await drawer.getByRole('textbox', { name: 'Address', exact: true }).fill('192.0.2.11');

  relay.holdAnswers();
  await drawer.getByRole('button', { name: 'Add device', exact: true }).click();
  // The engine has done it, and the browser has not heard of it.
  const devices = () => rpc<{ name: string }[]>('devices.list');
  await expect.poll(async () => (await devices()).map((device) => device.name)).toEqual(['once-only']);
  relay.cut();

  // The page gets the answer of the first, whichever request it came back on.
  await expect(drawer).toBeHidden({ timeout: 20_000 });
  await expect(page.getByRole('link', { name: 'once-only' })).toBeVisible();
  await expect(page.getByText(/may have been done or not|already/)).toHaveCount(0);
  expect((await devices()).map((device) => device.name)).toEqual(['once-only']);
});

test('a change whose answer never comes is not called undone, and nobody is told to try again', async ({ page }) => {
  await openApp(page, '/devices', { backend: { ...backend, url: relay.url } });
  await expect(online(page)).toBeVisible();
  await page.getByRole('button', { name: 'Add device' }).first().click();
  const drawer = page.getByRole('dialog');
  await drawer.getByRole('textbox', { name: 'Name', exact: true }).fill('done-unseen');
  await drawer.getByRole('textbox', { name: 'Address', exact: true }).fill('192.0.2.12');

  relay.holdAnswers();
  await drawer.getByRole('button', { name: 'Add device', exact: true }).click();
  const names = async () => (await rpc<{ name: string }[]>('devices.list')).map((device) => device.name);
  await expect.poll(names).toContain('done-unseen');
  // Now everything breaks, and nobody listens any more: the browser's second try fails, too.
  await relay.stop();

  await expect(drawer.getByText(/may have been done or not/)).toBeVisible();
  await expect(offline(page)).toBeVisible();
  // Nor does a list that cannot be read now take the form and its message away.
  await page.waitForTimeout(1_000);
  await expect(drawer.getByText(/may have been done or not/)).toBeVisible();
  await expect(page.getByText(/not reachable/)).toHaveCount(0);
  expect((await names()).filter((name) => name === 'done-unseen')).toHaveLength(1);
});

test('a line that is slow and busy is not taken for a dead one', async ({ page }) => {
  // What a list of alerts weighs after a bad night.
  const words = (n: number) => Array.from({ length: 700 }, (_, i) => ((i * 7919 + n * 104_729) % 99_991).toString(36)).join(' ');
  for (let n = 0; n < 25; n += 1) {
    await rpc('alerts.raise', { rule: 'Night watch', severity: 'low', title: `Port ${n}`, dedup_key: `slow-${n}`, detail: words(n) });
  }
  await openApp(page, '/monitoring/alerts', { backend: { ...backend, url: relay.url } });
  await expect(online(page)).toBeVisible();
  await expect(page.getByText('Port 24', { exact: true }).first()).toBeVisible();
  const said = await listenToStatusBar(page);

  // A kilobyte in a second, and the alert makes the page read the whole list again.
  relay.slow(1_000, 300);
  await raise('Uplink of AS5 is down');
  await page.waitForTimeout(80_000);
  expect(await said()).toEqual(['Engine online']);
  relay.slow(1_000_000, 20);
  await expect(page.getByText('Uplink of AS5 is down').first()).toBeVisible();
  expect(await said()).toEqual(['Engine online']);
});
