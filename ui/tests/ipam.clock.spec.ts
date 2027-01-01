/**
 * A clock that contradicts what is on record, on the screen and in a real
 * engine.
 *
 * Nobody can turn the clock of the machine a test runs on. What a wrong clock
 * leaves behind is the same either way round: times on record that are not
 * here yet. So the engine reads a real (simulated) router, is stopped, and
 * finds its own readings forty days later when it starts again, as after a
 * month of a wrong date. What happens then is the engine's and the screen's.
 */

import { execFile } from 'node:child_process';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { expect, test } from '@playwright/test';
import type { AddressHistory, Summary } from '../src/api/types/ipam';
import { openApp, watchConsole } from './support/app';
import { startBackend, type Backend } from './support/backend';

test.describe.configure({ mode: 'serial', timeout: 300_000 });

const run = promisify(execFile);
const UI_DIR = resolve(fileURLToPath(new URL('..', import.meta.url)));
const FORTY_DAYS = 40 * 24 * 60 * 60 * 1000;
/** The address of the router that is read. */
const ADDRESS = '10.10.10.2';

let backend: Backend;
/** The interface that is served, and the data that outlives a restart. */
let uiDir = '';
let dataDir = '';
let scope = '';

async function rpc<T>(method: string, params?: unknown): Promise<T> {
  const response = await fetch(`${backend.url}/api/rpc`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${backend.token}` },
    body: JSON.stringify({ method, params: params ?? null }),
  });
  const envelope = (await response.json()) as
    | { ok: true; result: T }
    | { ok: false; error: { code: string; message: string } };
  if (!envelope.ok) throw new Error(`${method}: ${envelope.error.code} — ${envelope.error.message}`);
  return envelope.result;
}

const since = async () =>
  (await rpc<AddressHistory>('ipam.address.history', { address: ADDRESS, scope })).holders[0]
    ?.first_seen ?? 0;

test.beforeAll(async () => {
  test.setTimeout(900_000);
  uiDir = await mkdtemp(join(tmpdir(), 'nocturne-ui-'));
  await run('pnpm', ['exec', 'vite', 'build', '--outDir', uiDir, '--emptyOutDir'], {
    cwd: UI_DIR,
    timeout: 300_000,
  });
  dataDir = await mkdtemp(join(tmpdir(), 'nocturne-clock-'));
  backend = await startBackend({ uiDir, dataDir });
  const lab = await rpc<{ id: string }>('labs.create', { name: 'Campus', example: 'demo' });
  scope = `lab:${lab.id}`;
  await rpc('labs.start', { id: lab.id });
  const devices = await rpc<{ id: string; name: string }[]>('devices.list');
  const router = devices.find((device) => device.name.endsWith('/DS1'));
  await rpc('collect.run', { device_ids: [router?.id] });
  await expect.poll(since, { timeout: 120_000 }).toBeGreaterThan(0);
  await backend.stop();

  const database = new DatabaseSync(join(dataDir, 'nocturne.db'));
  for (const [table, columns] of [
    ['ipam_look', ['from_at', 'to_at']],
    ['ipam_holder', ['first_seen', 'last_seen', 'until', 'absent_at']],
  ] as const) {
    const later = columns.map((column) => `${column} = ${column} + ${FORTY_DAYS}`).join(', ');
    database.exec(`UPDATE ${table} SET ${later}`);
  }
  database.close();
  backend = await startBackend({ uiDir, dataDir });
});

test.afterAll(async () => {
  await backend?.stop();
  for (const made of [uiDir, dataDir]) {
    if (made !== '') await rm(made, { recursive: true, force: true });
  }
});

test('times from after today are moved when somebody says so, and back again', async ({ page }) => {
  const console_ = watchConsole(page);
  const ahead = await since();
  expect(ahead).toBeGreaterThan(Date.now());

  await openApp(page, '/ipam', { backend });
  const strip = page.getByRole('region', { name: 'The clock of this computer' });
  await expect(strip.getByRole('status')).toHaveText('The clock may be wrong');

  // Somebody who is not sure changes nothing.
  const right = strip.getByRole('button', { name: 'The clock is right now' });
  await right.click();
  const question = page.getByRole('alertdialog');
  await question.getByRole('button', { name: 'Cancel' }).click();
  expect(await since()).toBe(ahead);

  await right.click();
  await question.getByRole('button', { name: 'The clock is right now' }).click();
  await expect(strip.getByRole('status')).toHaveText('Times were moved');
  expect(await since()).toBeLessThanOrEqual(Date.now());
  expect((await rpc<Summary>('ipam.summary')).clock_moved).toBeTruthy();

  await strip.getByRole('button', { name: 'Take it back' }).click();
  await expect(strip.getByRole('status')).toHaveText('The clock may be wrong');
  expect(await since()).toBe(ahead);
  expect(console_.messages).toEqual([]);
});
