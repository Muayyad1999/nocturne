/**
 * What every screen of cameras owes, walked over all of them: no camera is
 * named without its place, no password of a list stands anywhere, and the
 * sixteen tasks take as few presses as was promised.
 *
 * Each delivery of cameras puts a file of its own into `tests/cameras/` with
 * the screens and the tasks it completes; nothing here has to be edited.
 */

import { execFile } from 'node:child_process';
import { mkdtemp, readdir, readFile, rm, stat } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { expect, test, type Page } from '@playwright/test';
import { openApp, watchConsole } from './support/app';
import {
  FORTY,
  MARKED,
  SHEET,
  jobDone,
  readSwitches,
  startNetwork,
  type Hands,
  type Stop,
  type Task,
  type World,
} from './support/cameras';

const run = promisify(execFile);
const UI_DIR = resolve(fileURLToPath(new URL('..', import.meta.url)));
const WALKS = resolve(UI_DIR, 'tests/cameras');

test.describe.configure({ mode: 'serial', timeout: 300_000 });
test.use({ actionTimeout: 10_000 });

let world: World;
let uiDir: string;
let walks: { stops: Stop[]; tasks: Task[] }[];

test.beforeAll(async () => {
  test.setTimeout(600_000);
  uiDir = await mkdtemp(join(tmpdir(), 'nocturne-ui-'));
  await run('pnpm', ['exec', 'vite', 'build', '--outDir', uiDir, '--emptyOutDir', '--logLevel', 'error'], {
    cwd: UI_DIR,
    shell: process.platform === 'win32',
  });
  walks = await Promise.all(
    (await readdir(WALKS))
      .filter((file) => file.endsWith('.ts'))
      .map((file) => import(`./cameras/${file.replace(/\.ts$/, '')}`) as Promise<(typeof walks)[number]>),
  );
  world = await startNetwork({ uiDir });
  const { rpc, switches } = world;
  await rpc('devices.update', { id: switches['SW-CORE'], site: 'Main building' });
  await rpc('devices.update', { id: switches['SW-B2'], site: 'Building B' });
  await readSwitches(world);
  const read = await rpc<{ rows: unknown[]; logins: string }>('cameras.import.read', { text: SHEET });
  await jobDone(
    rpc,
    await rpc('cameras.add', {
      rows: read.rows,
      logins: read.logins,
      how: 'import',
      boxes: [{ name: 'ATTIC-B', building: 'Building B', hangs_on: 'SW-B2 Gi1/0/20' }],
    }),
  );
});

test.afterAll(async () => {
  await world?.stop();
  if (uiDir) await rm(uiDir, { recursive: true, force: true });
});

/** Does what a person does, and counts it. */
function handsOf(page: Page): Hands & { presses: () => number } {
  let presses = 0;
  return {
    presses: () => presses,
    click: async (name, role = 'button') => {
      presses += 1;
      await page.getByRole(role, { name }).first().click();
    },
    key: async (key) => {
      presses += 1;
      await page.keyboard.press(key);
    },
    write: async (text, field) => {
      presses += 1;
      // What opens takes the focus; typing begins when it has.
      await expect(page.locator('input:focus, textarea:focus, select:focus')).toBeVisible();
      if (field) await page.getByLabel(field).fill(text);
      else await page.keyboard.type(text);
    },
  };
}

test('no camera is named without its place', async ({ page }) => {
  const complaints = watchConsole(page);
  const { rows } = await world.rpc<{ rows: { name: string; number?: number; where: { line: string } }[] }>(
    'cameras.list',
    { limit: 1_000 },
  );
  expect(rows).toHaveLength(FORTY.length);
  await openApp(page, '/cameras/first', { backend: world.backend });
  for (const { stops } of walks) {
    for (const stop of stops) {
      await page.setViewportSize({ width: 1280, height: 800 });
      await stop.open(page, world);
      // The frame of a page stands there before what it has read.
      await expect(page.locator(stop.each).first()).toBeAttached();
      // Not the inner text: what is not in sight is laid out only when it is.
      const parts = await page.locator(stop.each).allTextContents();
      expect(parts.length, stop.name).toBeGreaterThan(0);
      for (const part of parts) {
        const flat = part.replace(/\s+/g, ' ');
        const named = rows.filter((row) => flat.includes(row.name));
        // The longest name that stands there: `Gate` is in `Gate north` too.
        const row = named.sort((a, b) => b.name.length - a.name.length)[0];
        expect(row, `${stop.name}: "${flat}" names no camera of the list`).toBeDefined();
        expect(flat, `${stop.name} names ${row?.name} without its place`).toContain(
          // A page says it in a whole sentence, a list in the short line.
          stop.each === 'main' ? 'Where it hangs' : row?.where.line.replace(/\s+/g, ' ') ?? '',
        );
      }
      await page.keyboard.press('Escape');
    }
  }
  expect(complaints.messages).toEqual([]);
});

test('the password of a list stands on no screen, in no log and in no file', async ({ page }) => {
  // It was put into the vault, so this is not passed by throwing it away.
  const kept = await world.rpc<unknown[]>('credentials.list');
  expect(kept.length).toBeGreaterThan(0);
  await openApp(page, '/cameras/first', { backend: world.backend });
  for (const { stops } of walks) {
    for (const stop of stops) {
      await stop.open(page, world);
      expect(await page.content(), stop.name).not.toContain(MARKED.password);
      await page.keyboard.press('Escape');
    }
  }
  expect(world.backend.log()).not.toContain(MARKED.password);
  const files = (await readdir(world.backend.dataDir, { recursive: true, withFileTypes: true }))
    // `-shm` holds locks and numbers of pages, never a page, and Windows does
    // not let it be read while the program runs.
    .filter((file) => file.isFile() && !file.name.endsWith('-shm'));
  expect(files.some((file) => file.name.endsWith('-wal'))).toBe(true);
  for (const file of files) {
    const path = join(file.parentPath, file.name);
    // What keeps a second instance away is locked as well; it is empty.
    if ((await stat(path)).size === 0) continue;
    const bytes = await readFile(path);
    expect(bytes.includes(MARKED.password), file.name).toBe(false);
  }
});

test('the tasks take as few presses as was promised', async ({ page }) => {
  const complaints = watchConsole(page);
  for (const { tasks } of walks) {
    for (const task of tasks) {
      await openApp(page, '/', { backend: world.backend });
      const hands = handsOf(page);
      await task.run(hands, page, world);
      await task.done(page, world);
      expect(hands.presses(), task.name).toBeLessThanOrEqual(task.presses);
    }
  }
  expect(complaints.messages).toEqual([]);
});
