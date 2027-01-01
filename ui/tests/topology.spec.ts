/**
 * The Topology screen, against a real engine with a real network behind it.
 *
 * Nothing here is mocked. A `nocturne-server` runs on a fresh data directory,
 * the UI is the production bundle it serves, and the network is the demo
 * campus lab: sixteen simulated devices whose CDP neighbour tables, interface
 * addresses, MAC tables and routing tables the collectors really read. The
 * drawing is then built from that, which is the only way to prove this screen
 * — a drawing of nothing says nothing.
 *
 * The seed deliberately produces all three kinds of link:
 *
 * * `confirmed`  — both ends reported it (DS1 ↔ AS1 and the rest of the core)
 * * `one_sided`  — a cable added after one end was last collected from, so
 *                  only the end that was collected again knows about it
 * * `inferred`   — the layer-3 view's shared subnets, and a host found in a
 *                  MAC table on an access port
 *
 * plus a link drawn by a person, and a node that is not in the inventory.
 *
 * `use_lab_links` is turned off on purpose: with it on, the lab's own wiring
 * is authoritative and every link is `confirmed`, which would never exercise
 * the thing this screen exists to get right.
 *
 * The last tests have an engine of their own, with a real network beside the
 * lab that has the same names and addresses.
 */

import { execFile } from 'node:child_process';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { expect, test, type Page } from '@playwright/test';
import { openApp, pageLoaded, watchConsole } from './support/app';
import { startBackend, type Backend } from './support/backend';

const run = promisify(execFile);
const UI_DIR = resolve(fileURLToPath(new URL('..', import.meta.url)));

test.describe.configure({ mode: 'serial', timeout: 300_000 });

let backend: Backend;
let uiDir: string;

async function rpc<T>(method: string, params?: unknown, on: Backend = backend): Promise<T> {
  const response = await fetch(`${on.url}/api/rpc`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${on.token}` },
    body: JSON.stringify({ method, params: params ?? null }),
  });
  const envelope = (await response.json()) as
    | { ok: true; result: T }
    | { ok: false; error: { code: string; message: string } };
  if (!envelope.ok) throw new Error(`${method}: ${envelope.error.code} — ${envelope.error.message}`);
  return envelope.result;
}

interface JobRow {
  state: 'running' | 'succeeded' | 'failed' | 'cancelled';
}

async function waitForJob(id: string, on: Backend = backend): Promise<void> {
  for (let attempt = 0; attempt < 120; attempt += 1) {
    const job = await rpc<JobRow>('jobs.get', { id }, on);
    if (job.state !== 'running') return;
    await new Promise((done) => setTimeout(done, 1_000));
  }
  throw new Error(`job ${id} did not finish`);
}

async function collectFrom(ids: string[], on: Backend = backend): Promise<void> {
  const started = await rpc<{ job_id: string }>('collect.run', { device_ids: ids }, on);
  await waitForJob(started.job_id, on);
}

/** The campus, collected from, with one cable only one end knows about. */
async function seedCampus(): Promise<void> {
  const lab = await rpc<{ id: string }>('labs.create', { name: 'Campus', example: 'demo' });
  await rpc('labs.start', { id: lab.id });

  // The graph is to be built from what the devices reported, not from the
  // lab's own wiring: that is the path a real network takes.
  await rpc('settings.set', {
    section: 'topology',
    value: {
      stale_after_hours: 24,
      endpoint_max_macs: 3,
      fold_port_channels: true,
      max_snapshots: 200,
      default_algorithm: 'layered',
      use_lab_links: false,
      use_monitor_utilisation: true,
    },
  });

  const devices = await rpc<{ id: string; name: string }[]>('devices.list');
  await collectFrom(devices.map((device) => device.id));

  // A cable added after both ends were collected from, then only one end
  // collected again: the backend calls that link `one_sided`, and the screen
  // must not draw it like a link both ends reported.
  await rpc('labs.link.add', {
    lab_id: lab.id,
    a: { node: 'AS1', interface: 'FastEthernet0/3' },
    b: { node: 'AS2', interface: 'FastEthernet0/3' },
  });
  const as1 = devices.find((device) => device.name.endsWith('/AS1'));
  if (!as1) throw new Error('the demo lab has no AS1');
  await collectFrom([as1.id]);

  // Something discovery cannot see: the circuit to the internet provider.
  await rpc('topology.manual.save', {
    a: { device: 'Campus/EDGE', interface: 'GigabitEthernet0/0' },
    b: { name: 'ISP uplink', kind: 'cloud' },
    label: '100 Mb/s fibre',
  });

  await seedRates(devices);
}

/**
 * Real interface rates on the links, measured by monitoring from the
 * devices' own counters.
 *
 * Two reads are needed for a rate, and they have to straddle a simulated
 * minute: the simulator reports its uptime in whole minutes, a rate is a
 * counter delta over an *uptime* delta, and two reads inside one minute
 * measure no interval at all and are recorded as a gap. Hence the wait, which
 * is the same one the Monitoring spec pays.
 *
 * The fixture is uneven on purpose, because the four answers this screen has
 * to keep apart are four different states of the data:
 *
 * * the campus switches are polled, so their links carry measured rates, and
 *   the demo lab's traffic flows are asymmetrical, so the two directions of a
 *   link really differ;
 * * EDGE and the ISP router are not monitored at all, so the links at the top
 *   of the drawing have no rate — which must not be drawn as idle;
 * * DS2 is polled and then taken off monitoring with a five-second interval,
 *   so its readings really are older than its own cadence allows and the
 *   screen has to call them stale rather than current;
 * * every device is given a half-hour interval first, so the scheduler does
 *   not re-read the counters in the middle of a test and leave the drawing
 *   showing a different number from the one the test just read.
 */
/**
 * Polls until monitoring has really worked a rate out, rather than assuming
 * that two polls a minute apart did. Each poll is waited for as a job, so the
 * two readings are a whole simulated minute apart and the uptime delta
 * between them is real; if the first pair still measures nothing (a poll that
 * lands at the wrong end of a minute measures no interval at all), it tries
 * again instead of leaving a later test to fail mysteriously.
 */
async function pollUntilMeasured(ids: readonly string[]): Promise<void> {
  const poll = async () => {
    const started = await rpc<{ job_id: string }>('monitor.poll_now', { device_ids: [...ids] });
    await waitForJob(started.job_id);
  };
  const anyRate = async () => {
    const rows = await rpc<{ device_id: string; out_bps: number | null }[]>('monitor.interfaces', {
      limit: 5000,
    });
    return rows.some((row) => ids.includes(row.device_id) && (row.out_bps ?? 0) > 0);
  };

  await poll();
  for (let attempt = 0; attempt < 4; attempt += 1) {
    await new Promise((done) => setTimeout(done, 65_000));
    await poll();
    if (await anyRate()) return;
  }
  throw new Error('monitoring never measured a rate on the campus switches');
}

async function seedRates(devices: readonly { id: string; name: string }[]): Promise<void> {
  const polled = ['Campus/DS1', 'Campus/DS2', 'Campus/AS1', 'Campus/AS2', 'Campus/AS3'];
  const idOf = (name: string) => {
    const device = devices.find((entry) => entry.name === name);
    if (!device) throw new Error(`the demo lab has no ${name}`);
    return device.id;
  };

  for (const device of devices) {
    const monitored = polled.includes(device.name);
    await rpc('devices.update', {
      id: device.id,
      monitor: { enabled: monitored, icmp: monitored, snmp: false, interval_s: 1_800 },
    });
  }

  const ids = polled.map(idOf);
  await pollUntilMeasured(ids);

  // DS2 is now measured, and from here on nothing refreshes it: a device set
  // to be read every five seconds whose last reading is a minute and a half
  // old is not being watched, and its rates are not current.
  await rpc('devices.update', {
    id: idOf('Campus/DS2'),
    monitor: { enabled: false, icmp: false, snmp: true, interval_s: 5 },
  });
}

test.beforeAll(async () => {
  test.setTimeout(600_000);
  // Built outside `ui/dist`: the server crate embeds that directory, so
  // writing to it would make cargo rebuild the whole binary first.
  uiDir = await mkdtemp(join(tmpdir(), 'nocturne-ui-'));
  await run('pnpm', ['exec', 'vite', 'build', '--outDir', uiDir, '--emptyOutDir'], {
    cwd: UI_DIR,
    timeout: 300_000,
  });
  backend = await startBackend({ uiDir });
  await seedCampus();
});

test.afterAll(async () => {
  await backend?.stop();
  if (uiDir) await rm(uiDir, { recursive: true, force: true });
});

// ------------------------------------------------------------------ helpers

/** A node on the canvas: its accessible name starts with the device's name. */
function node(page: Page, name: string) {
  return page.getByRole('button', { name: new RegExp(`^${name},`) });
}

async function openTopology(page: Page, on: Backend = backend): Promise<void> {
  await openApp(page, '/topology', { backend: on });
  await expect(node(page, 'Campus/DS1')).toBeVisible({ timeout: 30_000 });
}

/** Every link on the canvas, with how the backend says it is known. */
async function links(page: Page): Promise<{ confidence: string; source: string }[]> {
  return page.evaluate(() =>
    [...document.querySelectorAll('g[data-confidence][data-source]')].map((element) => ({
      confidence: element.getAttribute('data-confidence') ?? '',
      source: element.getAttribute('data-source') ?? '',
    })),
  );
}

/** The stroke the browser really paints a link's line with. */
async function wireStyle(
  page: Page,
  confidence: string,
): Promise<{ dash: string; colour: string } | null> {
  return page.evaluate((want) => {
    const group = [...document.querySelectorAll('g[data-confidence]')].find(
      (element) => element.getAttribute('data-confidence') === want,
    );
    const wire = group?.querySelector('path:nth-of-type(2)');
    if (!wire) return null;
    const style = window.getComputedStyle(wire);
    return { dash: style.strokeDasharray, colour: style.stroke };
  }, confidence);
}

// -------------------------------------------------------------------- tests

test.describe('the drawing', () => {
  test('draws the campus the devices described, and says what is in it', async ({ page }) => {
    const console_ = watchConsole(page);
    await openTopology(page);

    // Every device the lab created is on the drawing.
    for (const name of ['Campus/EDGE', 'Campus/DS1', 'Campus/DS2', 'Campus/AS1', 'Campus/AS3']) {
      await expect(node(page, name)).toBeVisible();
    }
    // The lab devices are labelled as such wherever they appear.
    await expect(node(page, 'Campus/DS1')).toHaveAttribute('data-lab', 'true');

    // The count under the toolbar is the backend's own stats.
    const stats = await rpc<{ stats: { devices: number; links: number } }>('topology.get', {});
    await expect(page.getByText(/\d+ devices · \d+ links/)).toContainText(
      `${stats.stats.devices} devices · ${stats.stats.links} links`,
    );

    expect(console_.messages).toEqual([]);
  });

  test('tells the three kinds of link apart, and explains them in the legend', async ({ page }) => {
    const console_ = watchConsole(page);
    await openTopology(page);

    const drawn = await links(page);
    expect(drawn.some((link) => link.confidence === 'confirmed')).toBe(true);
    expect(drawn.some((link) => link.confidence === 'one_sided')).toBe(true);
    expect(drawn.some((link) => link.source === 'drawn')).toBe(true);

    // Not just a different attribute: a different line, really painted.
    const confirmed = await wireStyle(page, 'confirmed');
    const oneSided = await wireStyle(page, 'one_sided');
    expect(confirmed).not.toBeNull();
    expect(oneSided).not.toBeNull();
    expect(oneSided?.dash).not.toBe(confirmed?.dash);
    expect(oneSided?.colour).not.toBe(confirmed?.colour);

    // And it says so in words on the line, not only in a pattern.
    await expect(page.locator('svg text', { hasText: 'one end only' }).first()).toBeVisible();
    await expect(page.locator('svg text', { hasText: 'drawn by hand' }).first()).toBeVisible();

    const legend = page.getByRole('region', { name: 'Legend' });
    await expect(legend.getByText('both ends reported the link')).toBeVisible();
    await expect(legend.getByText('only one end reported it')).toBeVisible();
    await expect(legend.getByText('Drawn by a person')).toBeVisible();

    expect(console_.messages).toEqual([]);
  });

  test('the layer-3 view is built of inferred links and subnet groups', async ({ page }) => {
    const console_ = watchConsole(page);
    await openTopology(page);

    await page.getByRole('combobox', { name: 'Layer' }).selectOption('l3');
    await expect
      .poll(async () => (await links(page)).every((link) => link.confidence === 'inferred'), {
        timeout: 15_000,
      })
      .toBe(true);

    // A subnet with three or more devices in it is a group, not a line.
    await expect(page.locator('svg text', { hasText: '10.10.10.0/24' }).first()).toBeVisible();
    const legend = page.getByRole('region', { name: 'Legend' });
    await expect(legend.getByText('derived from addresses or MAC tables')).toBeVisible();

    expect(console_.messages).toEqual([]);
  });

  test('shows the drawing’s own caveats, in the backend’s words', async ({ page }) => {
    const console_ = watchConsole(page);
    await openTopology(page);

    const graph = await rpc<{ warnings: string[] }>('topology.get', {});
    expect(graph.warnings.length).toBeGreaterThan(0);

    const band = page.getByRole('region', { name: 'What this drawing cannot tell you' });
    await band.getByRole('button', { name: /cannot tell you/ }).click();
    // Quoted, not paraphrased.
    for (const warning of graph.warnings) {
      await expect(band.getByText(warning, { exact: true })).toBeVisible();
    }

    expect(console_.messages).toEqual([]);
  });

  test('a real device with the name of one in the lab takes no link off the lab', async ({
    page,
  }) => {
    const console_ = watchConsole(page);
    await openTopology(page);
    const kinds = async () =>
      (await links(page)).map((link) => `${link.confidence} ${link.source}`).sort();
    const before = await kinds();
    expect(before.length).toBeGreaterThan(0);

    // The lab's switches still announce a "DS1", and mean the one beside them.
    const created = await rpc<{ id: string }>('devices.create', {
      name: 'DS1',
      address: '10.255.0.99',
      profile: 'cisco_ios',
    });
    try {
      await openTopology(page);
      await expect(node(page, 'DS1')).toBeVisible();
      await expect(node(page, 'DS1')).not.toHaveAttribute('data-lab');
      expect(await kinds()).toEqual(before);

      const band = page.getByRole('region', { name: 'What this drawing cannot tell you' });
      await band.getByRole('button', { name: /cannot tell you/ }).click();
      await expect(band.getByText(/more than one device answers to that name/)).toHaveCount(0);
      expect(console_.messages).toEqual([]);
    } finally {
      await rpc('devices.delete', { ids: [created.id] });
    }
  });
});

test.describe('one thing at a time', () => {
  test('a node says what it is connected to, and how each link is known', async ({ page }) => {
    const console_ = watchConsole(page);
    await openTopology(page);

    await node(page, 'Campus/DS1').click();
    const panel = page.getByRole('complementary', { name: 'Selection' });
    await expect(panel.getByRole('heading', { name: 'Campus/DS1' })).toBeVisible();
    await expect(panel.getByText('Layer-3 switch')).toBeVisible();

    // The rows are `topology.neighbors`, with the evidence on each one.
    await expect(panel.getByText('Connected to', { exact: false })).toBeVisible();
    await expect(panel.getByRole('button', { name: /Campus\/EDGE/ }).first()).toBeVisible();
    await expect(panel.getByText(/confirmed · CDP/).first()).toBeVisible();

    expect(console_.messages).toEqual([]);
  });

  test('a one-sided link says that only one end reported it, and not which', async ({ page }) => {
    const console_ = watchConsole(page);
    await openTopology(page);

    // The cable added after AS2 was last collected from.
    await page.locator('g[data-confidence="one_sided"] path').first().click({ force: true });
    const panel = page.getByRole('complementary', { name: 'Selection' });
    await expect(panel.getByText('How this link is known')).toBeVisible();
    await expect(panel.getByText(/Only one end reported this link/)).toBeVisible();
    await expect(panel.getByText(/unmanaged, silent, or has never been collected from/)).toBeVisible();
    await expect(panel.getByText('one-sided')).toBeVisible();

    expect(console_.messages).toEqual([]);
  });

  test('a link a person drew is never shown as one the devices reported', async ({ page }) => {
    const console_ = watchConsole(page);
    await openTopology(page);

    await page.locator('g[data-source="drawn"] path').first().click({ force: true });
    const panel = page.getByRole('complementary', { name: 'Selection' });
    await expect(panel.getByText('A person drew this link. No device reported it.')).toBeVisible();
    await expect(panel.getByText('100 Mb/s fibre')).toBeVisible();
    // It can only be changed where it was made, and the button says so.
    await expect(
      panel.getByRole('button', { name: 'Edit it in the list of drawn links…' }),
    ).toBeVisible();

    // And the far end of it is honestly not a device.
    await node(page, 'ISP uplink').click();
    await expect(panel.getByText('Not in the inventory')).toBeVisible();
    await expect(
      panel.getByText(/This end of a link was named by a person, not discovered/),
    ).toBeVisible();

    expect(console_.messages).toEqual([]);
  });
});

test.describe('arranging it', () => {
  test('a node dragged somewhere stays there, through a reload', async ({ page }) => {
    const console_ = watchConsole(page);
    await openTopology(page);

    const target = node(page, 'Campus/AS3');
    const before = await target.boundingBox();
    expect(before).not.toBeNull();
    if (!before) return;

    await page.mouse.move(before.x + before.width / 2, before.y + before.height / 2);
    await page.mouse.down();
    await page.mouse.move(before.x + before.width / 2 + 120, before.y + before.height / 2 - 90, {
      steps: 12,
    });
    await page.mouse.up();

    // The backend was told, so the position survives everything.
    await expect
      .poll(
        async () => {
          const graph = await rpc<{ nodes: { pinned: boolean }[] }>('topology.get', {});
          return graph.nodes.filter((entry) => entry.pinned).length;
        },
        { timeout: 15_000 },
      )
      .toBe(1);

    await page.reload();
    await pageLoaded(page);
    await expect(target).toBeVisible({ timeout: 30_000 });
    const after = await target.boundingBox();
    expect(after).not.toBeNull();
    expect(Math.abs((after?.x ?? 0) - before.x)).toBeGreaterThan(30);

    expect(console_.messages).toEqual([]);
  });

  test('an automatic arrangement leaves no node on top of another', async ({ page }) => {
    const console_ = watchConsole(page);
    await openTopology(page);

    await page.getByRole('button', { name: 'Arrange the nodes' }).click();
    await page.getByRole('menuitem', { name: 'Layered' }).click();
    await expect(page.getByText(/Arranged \d+ nodes/)).toBeVisible({ timeout: 20_000 });

    const graph = await rpc<{ nodes: { x: number; y: number }[] }>('topology.get', {});
    const places = graph.nodes;
    expect(places.length).toBeGreaterThan(5);
    for (let one = 0; one < places.length; one += 1) {
      for (let other = one + 1; other < places.length; other += 1) {
        const a = places[one];
        const b = places[other];
        if (!a || !b) continue;
        // The drawn card is 184 x 52, inside the backend's 190 x 64 box.
        expect(Math.abs(a.x - b.x) >= 184 || Math.abs(a.y - b.y) >= 52).toBe(true);
      }
    }

    expect(console_.messages).toEqual([]);
  });
});

test.describe('named views', () => {
  test('a new view is named in the application’s own dialog, not the browser’s', async ({
    page,
  }) => {
    const console_ = watchConsole(page);
    // What the macOS WebView does with `window.prompt`: it shows nothing and
    // answers `null`. A screen that asks for a name that way saves nothing
    // there and says nothing about it.
    await page.addInitScript(() => {
      window.prompt = () => null;
    });
    await openTopology(page);

    const openDialog = async () => {
      await page.getByRole('button', { name: 'Default', exact: true }).click();
      await page
        .getByRole('menu', { name: 'Views' })
        .getByRole('menuitem', { name: 'Save as a new view…' })
        .click();
    };
    const dialog = page.getByRole('dialog', { name: 'Save as a new view' });

    // Backing out saves nothing.
    await openDialog();
    await expect(dialog).toBeVisible();
    await dialog.getByLabel('Name', { exact: true }).fill('Abandoned');
    await dialog.getByRole('button', { name: 'Cancel' }).click();
    await expect(dialog).toHaveCount(0);
    expect((await rpc<{ name: string }[]>('topology.views')).map((view) => view.name)).not.toContain(
      'Abandoned',
    );

    // A view with no name cannot be saved; one with a name is, by Enter.
    await openDialog();
    const name = dialog.getByLabel('Name', { exact: true });
    await expect(name).toHaveValue('');
    await expect(dialog.getByRole('button', { name: 'Save view' })).toBeDisabled();
    await name.fill('  Core and distribution  ');
    await name.press('Enter');

    await expect(page.getByText('Saved the view “Core and distribution”')).toBeVisible({
      timeout: 20_000,
    });
    await expect(dialog).toHaveCount(0);
    // It is the view being looked at, and the backend has it under that name.
    await expect(
      page.getByRole('button', { name: 'Core and distribution', exact: true }),
    ).toBeVisible();
    const saved = (await rpc<{ id: string; name: string }[]>('topology.views')).find(
      (view) => view.name === 'Core and distribution',
    );
    expect(saved, 'the view is stored, with the name trimmed').toBeTruthy();
    if (saved) await rpc('topology.view_delete', { id: saved.id });

    expect(console_.messages).toEqual([]);
  });
});

test.describe('the questions worth asking', () => {
  test('a path ends where the collected data runs out, and says why', async ({ page }) => {
    const console_ = watchConsole(page);
    await openTopology(page);

    await page.getByRole('tab', { name: 'Path' }).click();
    // An `<input list=…>` is a combobox in the accessibility tree, not a
    // textbox, so these are found by their label.
    await page.getByLabel('From', { exact: true }).fill('Campus/DS1');
    await page.getByLabel('To', { exact: true }).fill('8.8.8.8');
    await page.getByRole('button', { name: 'Trace', exact: true }).click();

    // Two hops that really happened, each with the device's own reasoning.
    await expect(page.getByText('did not arrive')).toBeVisible({ timeout: 20_000 });
    await expect(page.getByText(/default route 0\.0\.0\.0\/0 \(ospf\)/)).toBeVisible();
    await expect(page.getByText('Why it stops here')).toBeVisible();
    await expect(
      page.getByText(/is not an address of any device Nocturne manages/),
    ).toBeVisible();

    // And the stop is on the drawing, not only in the panel.
    await expect(page.locator('svg text', { hasText: 'the path stops here' })).toBeVisible();

    expect(console_.messages).toEqual([]);
  });

  test('a path that is two equal-cost choices says which one it followed', async ({ page }) => {
    const console_ = watchConsole(page);
    await openTopology(page);

    await page.getByRole('tab', { name: 'Path' }).click();
    await page.getByLabel('From', { exact: true }).fill('Campus/EDGE');
    await page.getByLabel('To', { exact: true }).fill('10.10.20.10');
    await page.getByRole('button', { name: 'Trace', exact: true }).click();

    await expect(page.getByText(/equal-cost paths/)).toBeVisible({ timeout: 20_000 });
    expect(console_.messages).toEqual([]);
  });

  test('finding a host names the access port and dismisses the trunk sightings', async ({
    page,
  }) => {
    const console_ = watchConsole(page);
    await openTopology(page);

    // The address of the one endpoint the MAC tables know about.
    const host = await rpc<{ nodes: { address?: string; id: string }[] }>('topology.get', {
      include_endpoints: true,
    });
    const endpoint = host.nodes.find((entry) => entry.id.startsWith('h:'));
    expect(endpoint?.address).toBeTruthy();
    if (!endpoint?.address) return;

    await page
      .getByRole('searchbox', { name: 'Search for a device, an IP or a MAC address' })
      .fill(endpoint.address);
    await page.keyboard.press('Enter');

    const panel = page.getByRole('region', { name: 'Find a host' });
    await expect(panel.getByText('The port it decided on')).toBeVisible({ timeout: 20_000 });
    await expect(panel.getByText('access port', { exact: true })).toBeVisible();
    await expect(
      panel.getByText(/the path frames take, not where it is plugged in/),
    ).toBeVisible();
    // The reasoning, step by step, as the backend wrote it.
    await expect(panel.getByText('How it worked that out')).toBeVisible();
    await expect(panel.getByText(/is in the MAC table of \d+ ports/)).toBeVisible();

    expect(console_.messages).toEqual([]);
  });

  test('a name that is in no drawing is said to be missing, not guessed at', async ({ page }) => {
    const console_ = watchConsole(page);
    await openTopology(page);

    await page
      .getByRole('searchbox', { name: 'Search for a device, an IP or a MAC address' })
      .fill('no-such-switch');
    await page.keyboard.press('Enter');
    await expect(page.getByText(/Nothing in this drawing is called/)).toBeVisible();

    expect(console_.messages).toEqual([]);
  });
});

test.describe('taking it away', () => {
  test('exports in all five formats, with the text on screen first', async ({ page }) => {
    const console_ = watchConsole(page);
    await openTopology(page);

    await page.getByRole('button', { name: 'Export this drawing' }).click();
    const dialog = page.getByRole('dialog', { name: 'Export this drawing' });
    await expect(dialog).toBeVisible();

    const expected: [string, RegExp][] = [
      ['svg', /<svg xmlns=/],
      ['drawio', /<mxfile host="nocturne"/],
      ['mermaid', /graph TD/],
      ['dot', /graph topology \{/],
      ['json', /"nodes": \[/],
    ];
    for (const [format, shape] of expected) {
      await dialog.getByRole('combobox', { name: 'Format' }).selectOption(format);
      await expect(dialog.getByText(shape).first()).toBeVisible({ timeout: 20_000 });
      await expect(dialog.getByText(/topology-physical\./).first()).toBeVisible();
    }

    const download = page.waitForEvent('download');
    await dialog.getByRole('button', { name: 'Download' }).click();
    expect((await download).suggestedFilename()).toBe('topology-physical.json');

    await page.keyboard.press('Escape');
    expect(console_.messages).toEqual([]);
  });

  test('a clipboard that refuses is said to have refused, never answered with “Copied”', async ({
    page,
  }) => {
    const console_ = watchConsole(page);
    // A WebView that will not let a page write to the clipboard, which is
    // also what a browser does outside a secure context.
    await page.addInitScript(() => {
      Object.defineProperty(navigator, 'clipboard', {
        configurable: true,
        value: {
          writeText: () =>
            Promise.reject(new DOMException('Write permission denied.', 'NotAllowedError')),
        },
      });
    });
    await openTopology(page);

    await page.getByRole('button', { name: 'Export this drawing' }).click();
    const dialog = page.getByRole('dialog', { name: 'Export this drawing' });
    await expect(dialog.getByText(/<svg xmlns=/).first()).toBeVisible({ timeout: 20_000 });
    await dialog.getByRole('button', { name: 'Copy', exact: true }).click();

    await expect(page.getByText('Could not copy to the clipboard')).toBeVisible();
    await expect(page.getByText('Copied', { exact: true })).toHaveCount(0);

    await page.keyboard.press('Escape');
    expect(console_.messages).toEqual([]);
  });

  test('a clipboard that takes it holds exactly the text that was on screen', async ({
    page,
    context,
  }) => {
    const console_ = watchConsole(page);
    await context.grantPermissions(['clipboard-read', 'clipboard-write']);
    await openTopology(page);

    await page.getByRole('button', { name: 'Export this drawing' }).click();
    const dialog = page.getByRole('dialog', { name: 'Export this drawing' });
    await dialog.getByRole('combobox', { name: 'Format' }).selectOption('mermaid');
    await expect(dialog.getByText(/graph TD/).first()).toBeVisible({ timeout: 20_000 });
    await dialog.getByRole('button', { name: 'Copy', exact: true }).click();

    await expect(page.getByText('Copied', { exact: true })).toBeVisible();
    const exported = await rpc<{ text: string }>('topology.export', { format: 'mermaid' });
    expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(exported.text);

    await page.keyboard.press('Escape');
    expect(console_.messages).toEqual([]);
  });

  test('the links drawn by hand are listed apart from what was discovered', async ({ page }) => {
    const console_ = watchConsole(page);
    await openTopology(page);

    await page.getByRole('button', { name: 'Links drawn by hand' }).click();
    const drawer = page.getByRole('dialog', { name: 'Links drawn by hand' });
    await expect(drawer.getByText('Campus/EDGE')).toBeVisible();
    await expect(drawer.getByText('ISP uplink')).toBeVisible();
    await expect(drawer.getByText('100 Mb/s fibre')).toBeVisible();

    // Drawing one more, as a person would.
    await drawer.getByRole('button', { name: 'Draw a link' }).click();
    await drawer.getByLabel('Device', { exact: true }).first().fill('Campus/AS3');
    await drawer.getByLabel('Call it', { exact: true }).fill('Cupboard switch');
    await drawer.getByLabel('Label', { exact: true }).fill('no management address');
    await drawer.getByRole('button', { name: 'Draw it', exact: true }).click();
    await expect(drawer.getByText('Cupboard switch')).toBeVisible({ timeout: 20_000 });

    await page.keyboard.press('Escape');
    // It is on the canvas, and marked as something a person put there.
    await expect(node(page, 'Cupboard switch')).toBeVisible({ timeout: 20_000 });
    expect((await links(page)).filter((link) => link.source === 'drawn').length).toBe(2);

    expect(console_.messages).toEqual([]);
  });
});

// -------------------------------------------------------------- the live map

/** One row of the interface table monitoring keeps: the drawing's own source. */
interface IfRow {
  device_id: string;
  name: string;
  in_bps: number | null;
  out_bps: number | null;
  speed_bps: number | null;
  at: number;
}

interface GraphEnd {
  node: string;
  interface?: string;
}

interface GraphLink {
  id: string;
  a: GraphEnd;
  b: GraphEnd;
  speed_bps?: number;
}

interface GraphNode {
  id: string;
  name: string;
  device_id?: string;
}

interface GraphAnswer {
  nodes: GraphNode[];
  links: GraphLink[];
}

/** The rates as the backend has them, by device and interface. */
async function rates(): Promise<Map<string, IfRow>> {
  const rows = await rpc<IfRow[]>('monitor.interfaces', { limit: 5000 });
  return new Map(rows.map((row) => [`${row.device_id}|${row.name.toLowerCase()}`, row]));
}

/** The load bars drawn for one link: the channel per direction and the bar in it. */
function loadOf(page: Page, linkId: string) {
  const group = page.locator(`[data-testid="load-${linkId}"]`);
  return {
    group,
    tracks: group.locator('path[data-kind]'),
    bars: group.locator('path[data-band]'),
  };
}

/** Zoom to 100 %, where both directions' numbers are drawn. */
async function zoomToFull(page: Page): Promise<void> {
  await page.getByRole('button', { name: /Reset to 100%/ }).click();
}

/**
 * Puts the browser's clock `skewMs` away from the server's, as a laptop that
 * has not synchronised for a while is. Only `Date` moves: timers keep running
 * at their own pace, which is what a wrong clock is like.
 */
async function skewBrowserClock(page: Page, skewMs: number): Promise<void> {
  await page.addInitScript((skew) => {
    const Real = Date;
    class Skewed extends Real {
      constructor(...parts: unknown[]) {
        if (parts.length === 0) super(Real.now() + skew);
        else super(...(parts as [number]));
      }

      static override now(): number {
        return Real.now() + skew;
      }
    }
    window.Date = Skewed as unknown as DateConstructor;
  }, skewMs);
}

/** Selects one link by its id, whatever it looks like. */
async function selectLink(page: Page, linkId: string): Promise<void> {
  await page.locator(`g[data-link="${linkId}"] path`).first().click({ force: true });
}

test.describe('the load on the lines', () => {
  test('draws what monitoring measured, in both directions, as the length of the bar', async ({
    page,
  }) => {
    const console_ = watchConsole(page);
    const graph = await rpc<GraphAnswer>('topology.get', {});
    const measured = await rates();
    const deviceOf = new Map(
      graph.nodes.filter((node) => node.device_id).map((node) => [node.id, node.device_id as string]),
    );
    const sampleOf = (end: GraphEnd) => {
      const device = deviceOf.get(end.node);
      return device && end.interface
        ? measured.get(`${device}|${end.interface.toLowerCase()}`)
        : undefined;
    };

    // The DS1–AS1 uplink: both ends are polled, the demo lab's traffic flows
    // up it, and the two cards are a layout rank apart, so the line is long
    // enough on screen to carry what is drawn on it.
    const idOf = (name: string) => graph.nodes.find((entry) => entry.name === name)?.id;
    const ds1 = idOf('Campus/DS1');
    const as1 = idOf('Campus/AS1');
    const link = graph.links.find(
      (entry) =>
        (entry.a.node === ds1 && entry.b.node === as1) ||
        (entry.a.node === as1 && entry.b.node === ds1),
    );
    expect(link, 'the fixture must have a DS1–AS1 link').toBeTruthy();
    if (!link) return;
    // …and monitoring must really have measured both of its ends, or the
    // assertions below would be about nothing.
    expect(sampleOf(link.a)?.out_bps, 'DS1 or AS1 was not measured').not.toBeNull();
    expect(sampleOf(link.b)?.out_bps).not.toBeNull();

    await openTopology(page);

    const drawn = loadOf(page, link.id);
    // One channel per direction, and a bar in each: both were measured.
    await expect(drawn.tracks).toHaveCount(2);
    await expect(drawn.bars).toHaveCount(2);

    // The bar's length *is* the number: `pathLength` is 100, so the first
    // figure of the dash pattern is the percentage, and it has to agree with
    // the rate the backend measured over the speed the port reported.
    const sample = sampleOf(link.a);
    // The link's own speed first, then the port's: the same order the screen
    // works it out in, and for this link the same number either way.
    const speed = link.speed_bps ?? sample?.speed_bps ?? 0;
    const expected = Math.max(1.6, ((sample?.out_bps ?? 0) / speed) * 100);
    const pattern = await drawn.bars.first().getAttribute('stroke-dasharray');
    expect(pattern, `dash pattern for ${link.id}`).toBeTruthy();
    expect(Number(pattern?.split(' ')[0])).toBeCloseTo(expected, 1);

    // And the panel says where each number came from, per direction.
    await selectLink(page, link.id);
    const panel = page.getByRole('complementary', { name: 'Selection' });
    await expect(panel.getByRole('heading', { name: 'Load' })).toBeVisible();
    await expect(panel.getByText(/sent by/).first()).toBeVisible();
    await expect(panel.getByText(/ of \d/).first()).toBeVisible();
    await expect(panel.getByText(/Measured/).first()).toBeVisible();

    expect(console_.messages, backend.log()).toEqual([]);
  });

  test('a link nothing has measured says so, and is never drawn as idle', async ({ page }) => {
    const console_ = watchConsole(page);
    const graph = await rpc<GraphAnswer>('topology.get', {});
    const measured = await rates();
    const deviceOf = new Map(
      graph.nodes.filter((node) => node.device_id).map((node) => [node.id, node.device_id as string]),
    );
    const known = (end: GraphEnd) => {
      const device = deviceOf.get(end.node);
      const row =
        device && end.interface
          ? measured.get(`${device}|${end.interface.toLowerCase()}`)
          : undefined;
      return row?.in_bps != null || row?.out_bps != null;
    };

    // EDGE and the ISP router are not monitored, so neither end of the link
    // between them has ever been measured.
    const link = graph.links.find((entry) => !known(entry.a) && !known(entry.b));
    expect(link, 'the fixture must have a link neither end of which is measured').toBeTruthy();
    if (!link) return;

    await openTopology(page);

    // The layer is on and drawing bars elsewhere, so what follows is not a
    // test that passes because nothing is drawn at all.
    await expect(page.locator('[data-testid^="load-"] path[data-band]').first()).toBeAttached();

    const drawn = loadOf(page, link.id);
    // Nothing on this one: no channel and no bar. An empty channel would say
    // monitoring looked and found nothing moving, a different claim.
    await expect(drawn.tracks).toHaveCount(0);
    await expect(drawn.bars).toHaveCount(0);

    await selectLink(page, link.id);
    const panel = page.getByRole('complementary', { name: 'Selection' });
    await expect(panel.getByText('no rate has been measured for this direction')).toHaveCount(2);
    await expect(
      panel.getByText(/monitoring has not read these ports/),
    ).toBeVisible();
    // And the one number this screen must never show here.
    await expect(panel.getByText('0%')).toHaveCount(0);
    await expect(panel.getByText('idle')).toHaveCount(0);

    // In writing on the line, too, once the zoom leaves room for it.
    await zoomToFull(page);
    await expect(page.locator('svg text', { hasText: 'no rate' }).first()).toBeAttached();

    expect(console_.messages, backend.log()).toEqual([]);
  });

  test('a reading older than its device’s own cadence is drawn stale, not live', async ({
    page,
  }) => {
    const console_ = watchConsole(page);
    const graph = await rpc<GraphAnswer>('topology.get', {});
    const ds2 = graph.nodes.find((node) => node.name === 'Campus/DS2');
    const edge = graph.nodes.find((node) => node.name === 'Campus/EDGE');
    expect(ds2 && edge).toBeTruthy();
    if (!ds2 || !edge) return;
    // The only measurement this link has is DS2's, taken before DS2 was
    // taken off monitoring: EDGE is not monitored, so there is nothing
    // fresher to prefer.
    const link = graph.links.find(
      (entry) =>
        (entry.a.node === ds2.id && entry.b.node === edge.id) ||
        (entry.a.node === edge.id && entry.b.node === ds2.id),
    );
    expect(link, 'the fixture must have an EDGE–DS2 link').toBeTruthy();
    if (!link) return;

    await openTopology(page);

    // The reading ages while the page is open; the drawing re-reckons it on
    // its own, without a refetch, because time passing is not an event.
    await expect
      .poll(async () => loadOf(page, link.id).group.locator('path[data-age="stale"]').count(), {
        message: 'waiting for DS2’s reading to pass its own cadence',
        timeout: 150_000,
      })
      .toBeGreaterThan(0);

    await selectLink(page, link.id);
    const panel = page.getByRole('complementary', { name: 'Selection' });
    await expect(panel.getByText('Stale').first()).toBeVisible();
    // It still says what was measured and when — stale is not unknown.
    await expect(panel.getByText(/Measured/).first()).toBeVisible();

    expect(console_.messages, backend.log()).toEqual([]);
  });

  test('a browser whose clock runs two hours fast still draws current readings as current', async ({
    page,
  }) => {
    const console_ = watchConsole(page);
    const graph = await rpc<GraphAnswer>('topology.get', {});
    const idOf = (name: string) => graph.nodes.find((entry) => entry.name === name)?.id;
    const ds1 = idOf('Campus/DS1');
    const as1 = idOf('Campus/AS1');
    const link = graph.links.find(
      (entry) =>
        (entry.a.node === ds1 && entry.b.node === as1) ||
        (entry.a.node === as1 && entry.b.node === ds1),
    );
    expect(link, 'the fixture must have a DS1–AS1 link').toBeTruthy();
    if (!link) return;

    // DS1 and AS1 are read every half hour, so their readings — minutes old —
    // are current for an hour and a quarter. Two hours of skew is past that:
    // reckoned against this browser's clock, every reading on the map is old.
    await skewBrowserClock(page, 2 * 3_600_000);
    await openTopology(page);

    const drawn = loadOf(page, link.id);
    await expect(drawn.bars).toHaveCount(2);
    await expect(drawn.group.locator('path[data-age="live"]')).toHaveCount(2);
    await expect(drawn.group.locator('path[data-age="stale"]')).toHaveCount(0);

    // And the words agree with the bars: minutes ago, not hours.
    await expect(page.getByTestId('load-as-of')).toContainText(
      /load measured (just now|\d+[sm] ago)/,
    );
    await selectLink(page, link.id);
    const panel = page.getByRole('complementary', { name: 'Selection' });
    await expect(panel.getByText(/Measured (just now|\d+[sm] ago)/)).toBeVisible();
    await expect(panel.getByText('Stale')).toHaveCount(0);

    expect(console_.messages, backend.log()).toEqual([]);
  });

  test('a browser whose clock runs two hours slow does not keep a stale reading current', async ({
    page,
  }) => {
    const console_ = watchConsole(page);
    const graph = await rpc<GraphAnswer>('topology.get', {});
    const ds2 = graph.nodes.find((entry) => entry.name === 'Campus/DS2');
    const edge = graph.nodes.find((entry) => entry.name === 'Campus/EDGE');
    const link = graph.links.find(
      (entry) =>
        (entry.a.node === ds2?.id && entry.b.node === edge?.id) ||
        (entry.a.node === edge?.id && entry.b.node === ds2?.id),
    );
    expect(link, 'the fixture must have an EDGE–DS2 link').toBeTruthy();
    if (!link) return;

    // To a clock two hours behind, DS2's last reading has not happened yet,
    // and a reading from the future never gets old.
    await skewBrowserClock(page, -2 * 3_600_000);
    await openTopology(page);

    await expect
      .poll(async () => loadOf(page, link.id).group.locator('path[data-age="stale"]').count(), {
        message: 'waiting for DS2’s reading to pass its own cadence on the server’s clock',
        timeout: 150_000,
      })
      .toBeGreaterThan(0);

    expect(console_.messages, backend.log()).toEqual([]);
  });

  test('says when the load was measured, and can be switched off', async ({ page }) => {
    const console_ = watchConsole(page);
    await openTopology(page);

    const asOf = page.getByTestId('load-as-of');
    await expect(asOf).toContainText(/load measured/);

    // Off: the bars go, and so does the line about them.
    await page.getByRole('button', { name: 'Load' }).click();
    await expect(page.locator('[data-testid^="load-"]')).toHaveCount(0);
    await expect(asOf).toHaveCount(0);

    // And it is remembered, which is what a toggle on a map has to do.
    await page.reload();
    await pageLoaded(page);
    await expect(node(page, 'Campus/DS1')).toBeVisible({ timeout: 30_000 });
    await expect(page.locator('[data-testid^="load-"]')).toHaveCount(0);
    await page.getByRole('button', { name: 'Load' }).click();
    await expect(page.getByTestId('load-as-of')).toContainText(/load measured/);

    expect(console_.messages, backend.log()).toEqual([]);
  });

  test('the legend explains idle, no speed, no rate and stale apart from each other', async ({
    page,
  }) => {
    const console_ = watchConsole(page);
    await openTopology(page);

    const legend = page.getByRole('region', { name: 'Legend' });
    const load = legend.getByRole('list', { name: 'Link load' });
    await expect(load.getByText('the bar is how much of the port speed is in use')).toBeVisible();
    await expect(load.getByText('nothing has been measured — not the same as idle')).toBeVisible();

    expect(console_.messages, backend.log()).toEqual([]);
  });
});

test.describe('a session from the map', () => {
  test.afterEach(async () => {
    const open = await rpc<{ id: string }[]>('terminal.list');
    for (const session of open) await rpc('terminal.close', { session_id: session.id });
  });

  test('a right-click gives a terminal on the device, in the backend’s own session', async ({
    page,
  }) => {
    const console_ = watchConsole(page);
    await openTopology(page);

    await node(page, 'Campus/AS1').click({ button: 'right' });
    const menu = page.getByRole('menu', { name: 'Actions for Campus/AS1' });
    await expect(menu).toBeVisible();
    await menu.getByRole('menuitem', { name: 'Terminal' }).click();

    // The dock, under the drawing, with the device's own prompt in it.
    const dock = page.getByRole('region', { name: 'Terminal on Campus/AS1' });
    await expect(dock).toBeVisible({ timeout: 60_000 });
    await expect
      .poll(
        async () =>
          page.evaluate(() => {
            const rows = [...document.querySelectorAll('.xterm-rows')].find(
              (element) => (element as HTMLElement).offsetParent !== null,
            );
            return rows ? (rows.textContent ?? '') : '';
          }),
        { message: 'waiting for AS1’s prompt', timeout: 60_000 },
      )
      .toContain('AS1');

    // It is one session, in the backend, on that device — not a second way in.
    const sessions = await rpc<{ id: string; device_id?: string | null; state: string }[]>(
      'terminal.list',
    );
    expect(sessions).toHaveLength(1);
    const devices = await rpc<{ id: string; name: string }[]>('devices.list');
    const as1 = devices.find((device) => device.name === 'Campus/AS1');
    expect(sessions[0]?.device_id).toBe(as1?.id);

    // Asking again lands in the session that is open rather than dialling the
    // device twice: two prompts on one switch is how a person types into the
    // wrong one.
    await node(page, 'Campus/AS1').click();
    const panel = page.getByRole('complementary', { name: 'Selection' });
    await expect(panel.getByRole('button', { name: 'Show the session' })).toBeVisible();
    await panel.getByRole('button', { name: 'Show the session' }).click();
    expect(await rpc<unknown[]>('terminal.list')).toHaveLength(1);

    expect(console_.messages, backend.log()).toEqual([]);
  });

  test('asking twice while the first login is still connecting opens one session, not two', async ({
    page,
  }) => {
    const console_ = watchConsole(page);
    // A device that takes its time to log in, as a real switch over SSH does:
    // `terminal.open` answers only once the device has been dialled. It is
    // held back here so that the second press lands while the first is still
    // on its way.
    let dialled = 0;
    await page.route('**/api/rpc', async (route) => {
      const call = route.request().postDataJSON() as { method?: string } | null;
      if (call?.method === 'terminal.open') {
        dialled += 1;
        await new Promise((done) => setTimeout(done, 2_000));
      }
      await route.continue();
    });
    await openTopology(page);

    await node(page, 'Campus/AS2').click();
    const panel = page.getByRole('complementary', { name: 'Selection' });
    await panel.getByRole('button', { name: 'Terminal' }).click();

    // Nothing has come back yet, so the impatient second press — from the
    // other place the action lives, which no disabled button protects.
    await node(page, 'Campus/AS2').click({ button: 'right' });
    await page
      .getByRole('menu', { name: 'Actions for Campus/AS2' })
      .getByRole('menuitem', { name: /^Terminal/ })
      .click({ force: true });
    await page.keyboard.press('Escape');

    await expect(page.getByRole('region', { name: 'Terminal on Campus/AS2' })).toBeVisible({
      timeout: 60_000,
    });
    // One login on the switch, holding one VTY line.
    await expect
      .poll(async () => (await rpc<unknown[]>('terminal.list')).length, { timeout: 10_000 })
      .toBe(1);
    expect(dialled).toBe(1);
    await expect(panel.getByRole('button', { name: 'Show the session' })).toBeVisible();

    expect(console_.messages, backend.log()).toEqual([]);
  });

  test('closing the session from the map lets go of its terminal as well', async ({ page }) => {
    const console_ = watchConsole(page);
    await openTopology(page);

    await node(page, 'Campus/AS2').click();
    const panel = page.getByRole('complementary', { name: 'Selection' });
    await panel.getByRole('button', { name: 'Terminal' }).click();
    const dock = page.getByRole('region', { name: 'Terminal on Campus/AS2' });
    await expect(dock).toBeVisible({ timeout: 60_000 });
    await expect(page.locator('.xterm')).toHaveCount(1);

    await dock.getByRole('button', { name: 'Close the session on Campus/AS2' }).click();
    await page
      .getByRole('dialog', { name: 'Close the session on Campus/AS2?' })
      .getByRole('button', { name: 'Close session' })
      .click();
    await expect(dock).toHaveCount(0);

    // The session is over, so nothing will ever be written to its terminal
    // again: the xterm, its scrollback and the element it was parked in go
    // with it rather than waiting off screen for a reload.
    await expect(page.locator('.xterm')).toHaveCount(0);
    await expect
      .poll(async () =>
        (await rpc<{ state: string }[]>('terminal.list')).filter(
          (session) => session.state !== 'closed',
        ).length,
      )
      .toBe(0);

    // Hiding is not closing: a session that is only put away keeps its
    // terminal, and comes back with what was on it.
    await panel.getByRole('button', { name: 'Terminal' }).click();
    await expect(dock).toBeVisible({ timeout: 60_000 });
    await dock.getByRole('button', { name: 'Hide the terminal, leaving the session open' }).click();
    await expect(dock).toHaveCount(0);
    await expect(page.locator('.xterm')).toHaveCount(1);

    expect(console_.messages, backend.log()).toEqual([]);
  });

  test('a node that cannot be given a session says why instead of offering a button', async ({
    page,
  }) => {
    const console_ = watchConsole(page);
    await openTopology(page);

    // The far end of the drawn link is a name a person typed.
    await node(page, 'ISP uplink').click();
    const panel = page.getByRole('complementary', { name: 'Selection' });
    await expect(panel.getByTestId('no-terminal')).toContainText(/somebody typed/);
    await expect(panel.getByRole('button', { name: 'Terminal' })).toBeDisabled();

    // And the right-click menu says the same in the words a menu has room for.
    await node(page, 'ISP uplink').click({ button: 'right' });
    const menu = page.getByRole('menu', { name: 'Actions for ISP uplink' });
    await expect(menu.getByRole('menuitem', { name: /Terminal — not a device/ })).toHaveAttribute(
      'aria-disabled',
      'true',
    );
    await page.keyboard.press('Escape');

    expect(console_.messages, backend.log()).toEqual([]);
  });

  test('a lab device that is powered off says so rather than failing to connect', async ({
    page,
  }) => {
    const console_ = watchConsole(page);
    const labs = await rpc<{ id: string; name: string }[]>('labs.list');
    const lab = labs.find((entry) => entry.name === 'Campus');
    expect(lab).toBeTruthy();
    if (!lab) return;

    await rpc('labs.node.update', { lab_id: lab.id, node: 'AS3', powered: false });
    try {
      await openTopology(page);
      await node(page, 'Campus/AS3').click();
      const panel = page.getByRole('complementary', { name: 'Selection' });
      await expect(panel.getByTestId('no-terminal')).toContainText(/powered off/);
      await expect(panel.getByRole('button', { name: 'Terminal' })).toBeDisabled();
      expect(console_.messages, backend.log()).toEqual([]);
    } finally {
      await rpc('labs.node.update', { lab_id: lab.id, node: 'AS3', powered: true });
    }
  });

  test('a collection that one device did not answer is a warning that says how many', async ({
    page,
  }) => {
    const console_ = watchConsole(page);
    const lab = (await rpc<{ id: string; name: string }[]>('labs.list')).find(
      (entry) => entry.name === 'Campus',
    );
    if (!lab) throw new Error('the campus lab is gone');

    await rpc('labs.node.update', { lab_id: lab.id, node: 'AS3', powered: false });
    try {
      await openTopology(page);
      await page.getByRole('button', { name: 'Refresh data' }).click();
      const said = page
        .getByRole('region', { name: 'Notifications' })
        .getByRole('alert')
        .filter({ hasText: 'Neighbour data collected' });
      await expect(said).toContainText(/1 of \d+ failed/, { timeout: 60_000 });
      expect(console_.messages, backend.log()).toEqual([]);
    } finally {
      await rpc('labs.node.update', { lab_id: lab.id, node: 'AS3', powered: true });
    }
  });
});

/**
 * A real network and a lab that has its names, its addresses and its MAC
 * addresses, on an engine of their own: the tests above count what one campus
 * shows, and here there are two.
 *
 * The real switches are the lab's own consoles, served on this machine by
 * `labs.expose` and added by hand as devices reached over Telnet. To the
 * inventory they are as real as any, and what they report is what the lab
 * reports, to the letter: a network and its twin, made the other way round.
 */
test.describe('a lab beside the real network', () => {
  const REAL = ['EDGE', 'DS1', 'DS2', 'AS1', 'AS2', 'AS3'];
  /** A host on AS3, which the real switches and the lab's have all heard. */
  const HOST = '10.10.30.100';

  interface Drawn {
    nodes: { id: string; name: string; network?: { lab_id: string; name: string } }[];
    links: { a: { node: string }; b: { node: string } }[];
    warnings: string[];
  }

  let beside: Backend;

  test.beforeAll(async () => {
    test.setTimeout(300_000);
    beside = await startBackend({ uiDir });
    const lab = await rpc<{ id: string }>(
      'labs.create',
      { name: 'Campus', example: 'demo' },
      beside,
    );
    await rpc('labs.start', { id: lab.id }, beside);
    for (const name of REAL) {
      const served = await rpc<{ address: string }>(
        'labs.expose',
        { lab_id: lab.id, node: name, protocol: 'telnet' },
        beside,
      );
      const [address, port] = served.address.split(':');
      await rpc(
        'devices.create',
        {
          name,
          address,
          port: Number(port),
          transport: 'telnet',
          profile: 'cisco_ios',
          site: 'Head office',
        },
        beside,
      );
    }
    const devices = await rpc<{ id: string }[]>('devices.list', undefined, beside);
    await collectFrom(devices.map((device) => device.id), beside);
  });

  test.afterAll(async () => {
    await beside?.stop();
  });

  /** The links of the drawing, each as the names of its two ends. */
  async function ends(): Promise<[string, string][]> {
    const graph = await rpc<Drawn>('topology.get', {}, beside);
    const names = new Map(graph.nodes.map((entry) => [entry.id, entry.name]));
    return graph.links.map((link) => [
      names.get(link.a.node) ?? link.a.node,
      names.get(link.b.node) ?? link.b.node,
    ]);
  }

  const inTheLab = (name: string) => name.startsWith('Campus/');

  test('both are drawn whole, and no cable joins a real switch to a simulated one', async ({
    page,
  }) => {
    const console_ = watchConsole(page);
    await openTopology(page, beside);

    for (const name of REAL) {
      await expect(node(page, name)).toBeVisible();
      await expect(node(page, name)).not.toHaveAttribute('data-lab');
      await expect(node(page, `Campus/${name}`)).toHaveAttribute('data-lab', 'true');
    }

    const drawn = await ends();
    expect(drawn.filter(([a, b]) => inTheLab(a) !== inTheLab(b))).toEqual([]);
    // The same switches are joined in both. Once for each pair: two cables
    // between two real switches are drawn as the port-channel they are, and
    // the lab says what its own wiring is.
    const between = (lab: boolean) => {
      const pairs = drawn
        .filter((pair) => pair.every((name) => inTheLab(name) === lab))
        .map((pair) => pair.map((name) => name.replace('Campus/', '')).sort())
        .filter((pair) => pair.every((name) => REAL.includes(name)))
        .map((pair) => pair.join(' - '));
      return [...new Set(pairs)].sort();
    };
    expect(between(false)).toEqual([
      'AS1 - DS1',
      'AS1 - DS2',
      'AS2 - DS1',
      'AS2 - DS2',
      'AS3 - DS1',
      'AS3 - DS2',
      'DS1 - DS2',
      'DS1 - EDGE',
      'DS2 - EDGE',
    ]);
    expect(between(true)).toEqual(between(false));

    // Nobody has to count which of them a person could walk to.
    await expect(
      page.getByText(/^\d+ devices, \d+ of them in the lab Campus · \d+ links/),
    ).toBeVisible();

    expect(console_.messages).toEqual([]);
  });

  test('a path is followed between the real devices, and in the lab when asked there', async ({
    page,
  }) => {
    const console_ = watchConsole(page);
    await openTopology(page, beside);

    await page.getByRole('tab', { name: 'Path' }).click();
    await page.getByLabel('From', { exact: true }).fill('DS1');
    await page.getByLabel('To', { exact: true }).fill('8.8.8.8');
    await page.getByRole('button', { name: 'Trace', exact: true }).click();

    // It gets as far as the real router, and that has the lab's address for
    // the way out as little as anybody else.
    const panel = page.getByRole('region', { name: 'Trace a path' });
    await expect(panel.getByText('DS1', { exact: true })).toBeVisible({ timeout: 20_000 });
    await expect(panel.getByText('EDGE', { exact: true })).toBeVisible();
    await expect(panel.getByText(/Campus\//)).toHaveCount(0);

    // DS2 has the host in its ARP table, and so has the DS2 of the lab.
    await page.getByLabel('From', { exact: true }).fill('DS2');
    await page.getByLabel('To', { exact: true }).fill(HOST);
    await page.getByRole('button', { name: 'Trace', exact: true }).click();
    await expect(panel.getByText('This is about the real network.')).toBeVisible();
    await expect(panel.getByText('The lab Campus has both ends too.')).toBeVisible();
    await expect(panel.getByText('DS2', { exact: true })).toBeVisible();
    await expect(panel.getByText(/Campus\//)).toHaveCount(0);

    await panel.getByRole('button', { name: 'Look there, in the lab Campus' }).click();
    await expect(panel.getByText('This is about the lab Campus.')).toBeVisible();
    await expect(panel.getByText('Campus/DS2', { exact: true })).toBeVisible();

    await panel.getByRole('button', { name: 'Look there, in the real network' }).click();
    await expect(panel.getByText('This is about the real network.')).toBeVisible();
    await expect(panel.getByText('Campus/DS2', { exact: true })).toHaveCount(0);

    expect(console_.messages).toEqual([]);
  });

  test('a host is found on a real port, and on the lab’s when asked there', async ({ page }) => {
    const console_ = watchConsole(page);
    await openTopology(page, beside);

    await page
      .getByRole('searchbox', { name: 'Search for a device, an IP or a MAC address' })
      .fill(HOST);
    await page.keyboard.press('Enter');

    const panel = page.getByRole('region', { name: 'Find a host' });
    const port = (name: string) => panel.getByRole('button', { name, exact: true });
    await expect(panel.getByText('The port it decided on')).toBeVisible({ timeout: 20_000 });
    await expect(panel.getByText('This is about the real network.')).toBeVisible();
    await expect(panel.getByText('The lab Campus has this address too.')).toBeVisible();
    await expect(port('AS3 FastEthernet0/2')).toBeVisible();
    // Not among the other sightings either: nobody can walk to a lab.
    await expect(panel.getByRole('button', { name: /^Campus\// })).toHaveCount(0);

    // With the keyboard: the button goes with the answer it stood under, and
    // the focus goes on to the sentence that says whose the new one is.
    await panel.getByRole('button', { name: 'Look there, in the lab Campus' }).press('Enter');
    await expect(panel.getByText('This is about the lab Campus.')).toBeFocused();
    await expect(port('Campus/AS3 FastEthernet0/2')).toBeVisible();
    await expect(port('AS3 FastEthernet0/2')).toHaveCount(0);

    await panel.getByRole('button', { name: 'Look there, in the real network' }).click();
    await expect(port('AS3 FastEthernet0/2')).toBeVisible();

    expect(console_.messages).toEqual([]);
  });

  test('a lab moved and arranged by itself leaves the real network where it was', async ({
    page,
  }) => {
    const console_ = watchConsole(page);
    interface Placed {
      nodes: { id: string; x: number; y: number; pinned: boolean; lab: boolean }[];
    }
    const placed = async (lab: boolean) =>
      (await rpc<Placed>('topology.get', {}, beside)).nodes
        .filter((entry) => entry.lab === lab)
        .map(({ id, x, y, pinned }) => ({ id, x, y, pinned }));
    const arrange = async () => {
      await page.getByRole('button', { name: 'Arrange the nodes' }).click();
      const answered = page.waitForResponse((response) =>
        Boolean(response.request().postData()?.includes('"topology.autolayout"')),
      );
      await page.getByRole('menuitem', { name: 'Layered' }).click();
      await answered;
    };
    await openTopology(page, beside);
    await arrange();
    const before = await placed(false);

    // The lab alone. One of its switches is dragged, which pins it, and the
    // rest is arranged around it.
    await page.getByLabel('Site', { exact: true }).selectOption('Lab: Campus');
    await expect(node(page, 'DS1')).toHaveCount(0);
    const target = node(page, 'Campus/AS3');
    const at = await target.boundingBox();
    if (!at) throw new Error('the switch is not on the page');
    const middle = { x: at.x + at.width / 2, y: at.y + at.height / 2 };
    await page.mouse.move(middle.x, middle.y);
    await page.mouse.down();
    await page.mouse.move(middle.x + 30, middle.y + 25, { steps: 8 });
    await page.mouse.up();
    await expect
      .poll(async () => (await placed(true)).filter((entry) => entry.pinned).length)
      .toBe(1);
    await arrange();

    expect(await placed(false)).toEqual(before);
    const lab = await placed(true);
    expect(lab.filter((entry) => entry.pinned)).toHaveLength(1);
    const onTop = lab.filter((one) =>
      before.some((other) => Math.abs(one.x - other.x) < 184 && Math.abs(one.y - other.y) < 52),
    );
    expect(onTop).toEqual([]);

    expect(console_.messages).toEqual([]);
  });

  test('a name two real devices answer to is a warning, not a guessed link', async ({ page }) => {
    const console_ = watchConsole(page);
    const devices = await rpc<{ id: string; name: string }[]>('devices.list', undefined, beside);
    const ds1 = devices.find((device) => device.name === 'DS1');
    if (!ds1) throw new Error('the real DS1 is not in the inventory');
    const lab = (await ends()).filter((pair) => pair.every(inTheLab)).length;

    // The switch still calls itself DS1, and now somebody has given that name
    // to another device: the backend refuses to choose between the two.
    await rpc('devices.update', { id: ds1.id, name: 'Distribution' }, beside);
    const created = await rpc<{ id: string }>(
      'devices.create',
      { name: 'DS1', address: '10.255.0.99', profile: 'cisco_ios' },
      beside,
    );
    try {
      await openTopology(page, beside);
      const band = page.getByRole('region', { name: 'What this drawing cannot tell you' });
      await band.getByRole('button', { name: /cannot tell you/ }).click();
      const unsure = band.getByText(/more than one device answers to that name/);
      await expect(unsure.first()).toBeVisible();
      // The lab has one DS1, as before, and loses nothing.
      await expect(unsure.filter({ hasText: 'Campus' })).toHaveCount(0);
      expect((await ends()).filter((pair) => pair.every(inTheLab))).toHaveLength(lab);
      expect(console_.messages).toEqual([]);
    } finally {
      await rpc('devices.delete', { ids: [created.id] }, beside);
      await rpc('devices.update', { id: ds1.id, name: 'DS1' }, beside);
    }
  });
});
