/**
 * The alert strip where it has little room, against a real engine: what only a
 * browser can say, since it is the style sheet's. However narrow the window
 * and however long a device's name, what is wrong can be read, no button lies
 * on another, and the dialog that answers an alert shows all of its name. What
 * the strip does is the unit tests' (`src/app/LocalAlerts/`).
 */

import { execFile } from 'node:child_process';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { expect, test, type Locator, type Page } from '@playwright/test';
import { openApp, settle, watchConsole } from './support/app';
import { startBackend, type Backend } from './support/backend';

const run = promisify(execFile);
const UI_DIR = resolve(fileURLToPath(new URL('..', import.meta.url)));
/** As long as an inventory takes, and with no place to break it. */
const LONG_NAME = 'BLDG_07_FLOOR_03_CLOSET_B_ACCESS_SWITCH_'.repeat(5);

/**
 * Sound waits for a click, as in most people's browsers, so the strip also has
 * the button that turns it on. A headless browser lets it play at once.
 */
async function soundWaitsForAClick(page: Page): Promise<void> {
  await page.addInitScript(() => {
    window.AudioContext = class extends AudioContext {
      constructor(options?: AudioContextOptions) {
        super(options);
        void this.suspend();
      }
    };
  });
}

// Serial: one engine, set up once.
test.describe.configure({ mode: 'serial', timeout: 60_000 });

let backend: Backend;
let uiDir: string;

async function rpc<T>(method: string, params: unknown): Promise<T> {
  const response = await fetch(`${backend.url}/api/rpc`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${backend.token}` },
    body: JSON.stringify({ method, params }),
  });
  const body = (await response.json()) as { ok: true; result: T } | { ok: false; error: { message: string } };
  if (!body.ok) throw new Error(`${method} failed: ${body.error.message}`);
  return body.result;
}

test.beforeAll(async () => {
  test.setTimeout(600_000);
  uiDir = await mkdtemp(join(tmpdir(), 'nocturne-ui-'));
  // `shell` for Windows, where pnpm is a script.
  await run('pnpm', ['exec', 'vite', 'build', '--outDir', uiDir, '--emptyOutDir'], {
    cwd: UI_DIR,
    shell: process.platform === 'win32',
  });
  backend = await startBackend({ uiDir });
  // Nothing is polled: the addresses are documentation's, and nobody answers there.
  await rpc('settings.set', { section: 'monitoring', value: { enabled: false } });
  for (const [name, severity] of [[LONG_NAME, 'critical'], ['CORE-SW1', 'critical']] as const) {
    const device = await rpc<{ id: string }>('devices.create', { name, address: '192.0.2.1', profile: 'cisco_ios' });
    await rpc('alerts.raise', { title: `Device down — ${name}`, dedup_key: name, severity, rule: 'Device down', device_id: device.id });
  }
});

test.afterAll(async () => {
  await backend?.stop();
  if (uiDir) await rm(uiDir, { recursive: true, force: true });
});

interface Box {
  name: string;
  left: number;
  top: number;
  right: number;
  bottom: number;
}

/** Every button within `place`, where it is drawn. */
function buttonsOf(place: Locator): Promise<Box[]> {
  return place.getByRole('button').evaluateAll((buttons) =>
    buttons.map((button) => {
      const { left, top, right, bottom } = button.getBoundingClientRect();
      return { name: button.textContent ?? '', left, top, right, bottom };
    }),
  );
}

/** The pairs of buttons that lie on each other. */
function overlapping(boxes: Box[]): string[] {
  return boxes.flatMap((a, index) =>
    boxes
      .slice(index + 1)
      .filter((b) => a.left < b.right - 1 && b.left < a.right - 1 && a.top < b.bottom - 1 && b.top < a.bottom - 1)
      .map((b) => `"${a.name}" and "${b.name}"`),
  );
}

for (const width of [360, 390, 640, 800, 1366]) {
  test(`at ${width} pixels the strip and its list say what is wrong, and their buttons are beside each other`, async ({ page }) => {
    const console = watchConsole(page);
    await page.setViewportSize({ width, height: 768 });
    await soundWaitsForAClick(page);
    await openApp(page, '/monitoring/alerts', { backend, navCollapsed: width < 700 });
    const strip = page.getByRole('region', { name: 'Alerts that need attention' });
    await expect(strip.getByRole('button', { name: '1 more needs attention' })).toBeVisible();
    const turnOn = strip.locator('button', { hasText: 'Turn on sound here' });
    await expect(turnOn).toBeVisible();
    await settle(page);

    const withinWindow = (boxes: Box[]) => boxes.filter((box) => box.left < 0 || box.right > width).map((box) => box.name);
    const onStrip = await buttonsOf(strip);
    expect(onStrip.map((box) => box.name)).toEqual(expect.arrayContaining(['Acknowledge…', 'Silence here', 'Open', 'Mute here']));
    expect(overlapping(onStrip)).toEqual([]);
    expect(withinWindow(onStrip)).toEqual([]);
    // The press that turns sound on takes this button away while it is still down: no other may move from under it.
    await turnOn.evaluate((button) => (button.style.display = 'none'));
    const moved = (await buttonsOf(strip)).filter((box) => {
      const before = onStrip.find((one) => one.name === box.name);
      return box.right > box.left && (Math.abs(before!.left - box.left) > 1 || Math.abs(before!.top - box.top) > 1);
    });
    expect(moved.map((box) => box.name)).toEqual([]);
    await turnOn.evaluate((button) => (button.style.display = ''));
    const title = strip.getByText('Device down — CORE-SW1', { exact: true });
    expect((await title.boundingBox())?.width).toBeGreaterThan(150);
    const severity = await strip.getByText('Critical', { exact: true }).boundingBox();
    expect(severity?.width).toBeGreaterThan(40);
    expect((severity?.x ?? 0) + (severity?.width ?? 0)).toBeLessThanOrEqual((await title.boundingBox())!.x);

    await strip.getByRole('button', { name: '1 more needs attention' }).click();
    const list = page.getByRole('dialog', { name: 'Ringing on this screen' });
    const rows = list.getByRole('listitem');
    await expect(rows).toHaveCount(2);
    await settle(page);
    for (const row of await rows.all()) {
      const boxes = await buttonsOf(row);
      expect(overlapping(boxes)).toEqual([]);
      expect(withinWindow(boxes)).toEqual([]);
      const words = await row.getByText(/^Device down — /).boundingBox();
      expect(words?.width).toBeGreaterThan(150);
      // Beside or below the words, never on them.
      expect(boxes.every((box) => box.left >= words!.x + words!.width || box.top >= words!.y + words!.height)).toBe(true);
    }

    // The dialog shows all of a name that has nowhere to break.
    await page.waitForTimeout(600);
    await rows.filter({ hasText: LONG_NAME }).getByRole('button', { name: 'Acknowledge…' }).click();
    const dialog = page.getByRole('dialog', { name: 'Acknowledge this alert?' });
    await settle(page);
    const frame = (await dialog.boundingBox())!;
    for (const words of [`Device down — ${LONG_NAME}`, LONG_NAME]) {
      const box = (await dialog.getByText(words, { exact: true }).boundingBox())!;
      expect(box.x).toBeGreaterThanOrEqual(frame.x);
      expect(box.x + box.width).toBeLessThanOrEqual(frame.x + frame.width);
    }
    // Words can also run out of a box that stays within its frame.
    const runOut = await dialog.evaluate((frame) =>
      [...frame.querySelectorAll<HTMLElement>('p, p *')].filter((box) => box.scrollWidth > box.clientWidth + 1 && box.clientWidth > 1).map((box) => box.textContent),
    );
    expect(runOut).toEqual([]);
    expect(console.messages).toEqual([]);
  });
}

test('on a phone the page is no wider than the glass, so the strip stays on it, and its buttons answer the first touch', async ({ browser }) => {
  // `isMobile`: a phone's browser lays the page out as wide as what sticks out of it.
  const context = await browser.newContext({ viewport: { width: 390, height: 800 }, isMobile: true, hasTouch: true });
  const page = await context.newPage();
  const console = watchConsole(page);
  await soundWaitsForAClick(page);
  await openApp(page, '/monitoring/alerts', { backend, navCollapsed: true });
  const strip = page.getByRole('region', { name: 'Alerts that need attention' });
  await expect(strip.getByRole('button', { name: 'Turn on sound here' })).toBeVisible();
  await settle(page);
  expect(await page.evaluate(() => [window.innerWidth, window.innerHeight])).toEqual([390, 800]);
  // A press in the half second after the strip has come does nothing, by design.
  await page.waitForTimeout(600);
  await strip.getByRole('button', { name: 'Acknowledge…' }).tap();
  await expect(page.getByRole('dialog', { name: 'Acknowledge this alert?' })).toContainText('Device down — CORE-SW1');
  expect(console.messages).toEqual([]);
  await context.close();
});
