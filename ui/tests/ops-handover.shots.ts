/**
 * `pnpm shots`: handing a shift over, photographed in both themes, on a desk's
 * screen, on a laptop's and on a phone.
 *
 * The night in the pictures happened: a lab building with one aggregation
 * switch and eight access switches behind it, polled by the real monitor,
 * loses its uplink, comes back, is worked on inside a maintenance window that
 * was longer than agreed, and one switch is changed by hand. Two people wrote
 * lines, took alerts and handed over. It is all over in a minute, so its
 * times stand close together; nothing else about it is arranged.
 */

import { execFile } from 'node:child_process';
import { mkdir, mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { expect, test, type Page } from '@playwright/test';
import type { SavedHandover } from '../src/api/types/ops';
import { goTo, openApp, settle, type Theme } from './support/app';
import { startBackend, type Backend } from './support/backend';
import { rpcFor, type Rpc } from './support/seed';

const run = promisify(execFile);
const UI_DIR = resolve(fileURLToPath(new URL('..', import.meta.url)));
const SHOTS = resolve(fileURLToPath(new URL('./shots/ops-handover', import.meta.url)));
const THEME_FOLDER: Record<Theme, string> = { dark: 'night', light: 'day' };
const SIZES = {
  desk: { width: 1440, height: 900 },
  laptop: { width: 1280, height: 720 },
  phone: { width: 390, height: 844 },
} as const;

const SITE = 'Building B';
const ACCESS = Array.from({ length: 8 }, (_each, index) => `B-SW0${index + 1}`);

test.describe.configure({ mode: 'serial', timeout: 900_000 });

let backend: Backend;
let uiDir: string | undefined;
let hasan: SavedHandover;

async function finished(rpc: Rpc, job: { job_id: string }): Promise<void> {
  await expect
    .poll(async () => (await rpc<{ state: string }>('jobs.get', { id: job.job_id })).state, {
      timeout: 180_000,
      intervals: [250, 500, 1_000],
    })
    .not.toBe('running');
}

test.beforeAll(async ({ request }) => {
  test.setTimeout(900_000);
  let served = process.env.NOCTURNE_UI_DIST;
  if (!served) {
    uiDir = await mkdtemp(join(tmpdir(), 'nocturne-ui-'));
    await run('pnpm', ['exec', 'vite', 'build', '--outDir', uiDir, '--emptyOutDir'], {
      cwd: UI_DIR,
      timeout: 240_000,
    });
    served = uiDir;
  }
  backend = await startBackend({ uiDir: served });
  const rpc = rpcFor(request, backend);
  // Nothing moves between the night and its pictures.
  await rpc('settings.set', { section: 'monitoring', value: { enabled: false, down_after: 1 } });
  await rpc('settings.set', { section: 'insights', value: { auto_scan: false } });

  const began = Date.now();
  const lab = await rpc<{ id: string }>('labs.import', {
    spec: {
      name: 'BldB',
      description: 'Building B: one aggregation switch and eight access switches behind it.',
      nodes: [
        { name: 'B-AGG', model: 'switch-l3', x: 400, y: 60, startup_config: 'hostname B-AGG\n' },
        ...ACCESS.map((name, index) => ({
          name,
          model: 'switch',
          x: 60 + index * 110,
          y: 260,
          startup_config: `hostname ${name}\n`,
        })),
      ],
      links: ACCESS.map((name, index) => ({
        a: { node: 'B-AGG', interface: `GigabitEthernet1/0/${index + 1}` },
        b: { node: name, interface: 'GigabitEthernet0/1' },
      })),
    },
  });
  await rpc('labs.start', { id: lab.id });
  const devices = await rpc<{ id: string; name: string }[]>('devices.list');
  for (const device of devices) await rpc('devices.update', { id: device.id, site: SITE });
  const all = devices.map((device) => device.id);
  const id = (node: string) => devices.find((device) => device.name === `BldB/${node}`)?.id ?? '';
  const poll = async () => finished(rpc, await rpc<{ job_id: string }>('monitor.poll_now', { device_ids: all }));
  const power = async (nodes: string[], powered: boolean) => {
    for (const node of nodes) await rpc('labs.node.update', { lab_id: lab.id, node, powered });
    await poll();
  };
  await poll();
  await finished(rpc, await rpc<{ job_id: string }>('config.backup', { device_ids: all, kinds: ['running'] }));

  // The evening shift, which had one thing to say.
  await rpc('ops.log.add', { text: 'the pump in the cellar is loud, the caretaker knows', author: 'Hasan' });
  hasan = await rpc<SavedHandover>('handover.save', {
    since: began,
    notes: 'Quiet. The caretaker comes at six for the pump.',
    author: 'Hasan',
  });

  // The night.
  await rpc('alerts.rules.save', {
    name: 'Switch does not answer',
    severity: 'critical',
    for_s: 0,
    scope: { include_lab: true },
    condition: { type: 'device_down' },
  });
  const building = ['B-AGG', ...ACCESS];
  await power(building, false);
  const incident = await rpc<{ id: string }>('incidents.create', {
    title: 'Building B dark: fibre to B-AGG cut',
    severity: 'sev2',
    device_ids: [id('B-AGG')],
    author: 'Sara',
  });
  await rpc('ops.log.add', {
    text: 'they splice until five, the guard opens gate 2 for them',
    called: 'CampusFibre',
    author: 'Sara',
    device_id: id('B-AGG'),
  });
  const open = await rpc<{ id: string; device_id: string }[]>('alerts.list', { state: 'open' });
  for (const alert of open.filter((entry) => entry.device_id === id('B-AGG'))) {
    await rpc('alerts.ack', { id: alert.id, note: 'fibre cut at gate 2, CampusFibre is on the way' });
  }
  await power(building, true);
  await rpc('incidents.resolve', {
    id: incident.id,
    root_cause: 'A digger cut the fibre at gate 2; CampusFibre spliced it.',
    author: 'Sara',
  });
  await rpc('labs.node.config_set', {
    lab_id: lab.id,
    node: 'B-SW05',
    startup: 'hostname B-SW05\nvlan 40\n name Cameras\ninterface FastEthernet0/5\n switchport access vlan 40\n',
  });
  await finished(
    rpc,
    await rpc<{ job_id: string }>('config.backup', { device_ids: [id('B-SW05')], kinds: ['running'] }),
  );

  // Only the switches behind it: the break of a moment ago would otherwise be
  // taken for the beginning of the work, and the pictures would lack one.
  const scope = { device_ids: ACCESS.map(id), include_lab: true };
  const now = Date.now();
  const window = await rpc<{ id: string }>('maintenance.save', {
    name: 'CampusFibre cleans the fibre',
    note: 'They have the key to the cabinet.',
    scope,
    starts_at: now - 1_000,
    ends_at: now + 3_000,
  });
  await power(ACCESS, false);
  await rpc('maintenance.save', {
    id: window.id,
    name: 'CampusFibre cleans the fibre',
    note: 'They have the key to the cabinet.',
    scope,
    starts_at: now - 1_000,
    ends_at: now + 20 * 60_000,
  });
  await power(ACCESS, true);
  await power(['B-SW04'], false);
  const late = (await rpc<{ id: string; device_id: string }[]>('alerts.list', { state: 'open' })).find(
    (alert) => alert.device_id === id('B-SW04'),
  );
  if (late) await rpc('alerts.ack', { id: late.id, note: 'power supply, Ali brings one at seven' });
  await rpc('ops.log.add', {
    text: 'fan alarm in the server room, reset by the guard',
    called: 'the guard at gate 2',
    author: 'Sara',
  });
});

test.afterAll(async () => {
  await backend?.stop();
  if (uiDir) await rm(uiDir, { recursive: true, force: true });
});

async function shoot(page: Page, theme: Theme, name: string, whole = false): Promise<void> {
  const directory = join(SHOTS, THEME_FOLDER[theme]);
  await mkdir(directory, { recursive: true });
  await settle(page);
  await page.screenshot({ path: join(directory, `${name}.png`), animations: 'disabled', fullPage: whole });
}

/** On a phone nobody keeps the navigation unfolded: it leaves 174 pixels. */
async function sized(page: Page, viewport: { width: number; height: number }): Promise<void> {
  await page.setViewportSize(viewport);
  const fold = page.getByRole('button', { name: viewport.width < 600 ? /^Collapse/ : /^Expand/ });
  if (await fold.count()) await fold.first().click();
}

const notesBox = (page: Page) => page.getByRole('textbox', { name: 'Notes for the next shift' });

for (const theme of ['dark', 'light'] as const) {
  test(`writing, reading and taking over: ${theme}`, async ({ page, request }) => {
    test.setTimeout(600_000);
    const rpc = rpcFor(request, backend);
    await openApp(page, '/ops/handover', { backend, theme });
    await expect(page.locator('[data-section="planned"]')).toBeVisible({ timeout: 60_000 });
    await notesBox(page).fill(
      'Fibre to Building B was cut at gate 2 and spliced. The second break was CampusFibre, planned, and ran over.\nB-SW04 is dead: power supply, Ali brings one at seven.',
    );
    for (const [size, viewport] of Object.entries(SIZES)) {
      await sized(page, viewport);
      await shoot(page, theme, `write-${size}`);
    }
    await sized(page, SIZES.phone);
    await page.getByTestId('handover-sheet').scrollIntoViewIfNeeded();
    await shoot(page, theme, 'write-phone-sheet');
    await sized(page, SIZES.desk);

    // An event with the devices in it.
    await page.locator('[data-section="happened"] button').first().click();
    await shoot(page, theme, 'write-an-event-open');

    // Saved by somebody who gave no name.
    await page.getByRole('textbox', { name: 'Your name' }).last().fill('');
    await page.getByRole('button', { name: 'Save handover' }).click();
    await expect(page.getByText('A handover belongs to somebody. Say who.')).toBeVisible();
    await shoot(page, theme, 'write-without-a-name');
    await page.getByRole('textbox', { name: 'Your name' }).last().fill('Sara');
    await page.getByRole('button', { name: 'Save handover' }).click();
    await expect(page.getByRole('heading', { name: 'Handover from Sara' })).toBeVisible({ timeout: 60_000 });
    const [saved] = (await rpc<{ handovers: { id: string }[] }>('handover.list', { limit: 1 })).handovers;
    const id = saved?.id ?? '';
    for (const [size, viewport] of Object.entries(SIZES)) {
      await sized(page, viewport);
      await shoot(page, theme, `read-${size}`);
    }

    await sized(page, SIZES.desk);
    await goTo(page, '/');
    await expect(page.getByText(/^Handover from Sara/).first()).toBeVisible({ timeout: 60_000 });
    for (const [size, viewport] of Object.entries(SIZES)) {
      await sized(page, viewport);
      await shoot(page, theme, `overview-${size}`);
    }
    await sized(page, SIZES.desk);

    // Two people change it at once.
    await goTo(page, `/ops/handover?saved=${id}&change=1`);
    await notesBox(page).fill('The key to the cabinet is with me now.');
    const seen = await rpc<SavedHandover>('handover.get', { id });
    await rpc('handover.save', {
      id,
      seen_at: seen.updated_at,
      notes: `${seen.notes}\nAnd the pump is still loud.`,
      author: 'Sara',
    });
    await page.getByRole('button', { name: 'Save the change' }).click();
    await expect(page.getByTestId('handover-conflict')).toBeVisible({ timeout: 60_000 });
    for (const [size, viewport] of Object.entries(SIZES)) {
      await sized(page, viewport);
      await shoot(page, theme, `conflict-${size}`);
    }
    await sized(page, SIZES.desk);
    await page.getByRole('button', { name: 'Leave it as it was' }).click();

    // Taken over, and the paper of it.
    await page.getByRole('form', { name: 'Take this handover over' }).getByRole('textbox').fill('Omar');
    await page.getByRole('button', { name: 'I have taken over' }).click();
    await expect(page.getByTestId('handover-facts')).toContainText('taken over by Omar', { timeout: 60_000 });
    await shoot(page, theme, 'taken-over');
    await page.getByRole('button', { name: 'Export' }).click();
    const dialog = page.getByRole('dialog', { name: 'Export this handover' });
    await dialog.getByRole('combobox').first().selectOption('html');
    await expect(page.frameLocator('iframe[title$="(preview)"]').locator('body')).toContainText('Taken over by', {
      timeout: 60_000,
    });
    await shoot(page, theme, 'export');
    await page.keyboard.press('Escape');

    // One line, from the page it is about.
    await goTo(page, `/ops/audit?device=${seen.data.devices?.went_down[0]?.id ?? ''}`);
    await page.keyboard.press('ControlOrMeta+Shift+H');
    await expect(page.getByRole('dialog', { name: 'Note for the shift' })).toBeVisible({ timeout: 60_000 });
    for (const [size, viewport] of Object.entries(SIZES)) {
      // Behind the dialog the navigation cannot be folded.
      await page.setViewportSize(viewport);
      await shoot(page, theme, `note-for-the-shift-${size}`);
    }
    await page.keyboard.press('Escape');
    await sized(page, SIZES.desk);

    // An older one, which nobody has signed for, and an address that is gone.
    await goTo(page, `/ops/handover?saved=${hasan.id}`);
    await expect(page.getByRole('heading', { name: 'Handover from Hasan' })).toBeVisible({ timeout: 60_000 });
    await shoot(page, theme, 'read-an-older-one');
    await goTo(page, '/ops/handover?saved=nosuchhandover00');
    await expect(page.getByText('That handover is not here any more')).toBeVisible({ timeout: 60_000 });
    await shoot(page, theme, 'gone');

    // The next theme begins where this one did.
    await rpc('handover.delete', { id });
  });
}
