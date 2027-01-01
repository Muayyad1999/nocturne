/**
 * Handing a shift over, against a real engine, the way it goes at a desk:
 * a line is written while something happens, the notes are written between two
 * looks at an alert, the handover is saved with a name, somebody else reads
 * it, writes their own from its end on, and somebody takes that one over.
 *
 * Nothing is injected here. The night is a real lab with a simulated switch
 * that is powered off and polled, a real alert from a real rule, and the
 * records of this feature, made through the same `/api/rpc` the app uses.
 *
 * The browser sits in Kathmandu, five and three quarter hours east of UTC:
 * no machine this runs on has that clock, so a time the engine printed by
 * its own clock cannot pass for the reader's.
 */

import { execFile } from 'node:child_process';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { expect, test, type Locator, type Page } from '@playwright/test';
import type {
  Handover,
  HandoverListResult,
  LogLine,
  LogListResult,
  Rendered,
  SavedHandover,
  SearchResult,
} from '../src/api/types/ops';
import { goTo, openApp, watchConsole } from './support/app';
import { startBackend, type Backend } from './support/backend';
import { rpcFor, type Rpc } from './support/seed';

const run = promisify(execFile);
const UI_DIR = resolve(fileURLToPath(new URL('..', import.meta.url)));
/** The document of the night in `crates/nocturne-ops/tests/night.rs`, which holds it to be what the engine prints. */
const TESTERS_NIGHT = resolve(UI_DIR, '../crates/nocturne-ops/tests/fixtures/night.html');
const ZONE = 'Asia/Kathmandu';
const ZONE_MINUTES = 345;

test.describe.configure({ mode: 'serial', timeout: 240_000 });
test.use({ timezoneId: ZONE });

let backend: Backend;
let uiDir: string | undefined;

/** The night every test is about, built once. */
const night = { began: 0, switchId: '', alertId: '', incidentId: '' };
/** The handovers the tests write, in the order they are written. */
const written = { hasan: '', sara: '' };

const SWITCH = 'Night/SW1';
const HASANS_WORDS = 'SW1 in the lab is off. CampusFibre is told, they come at six.\nThe guard has the key.';

/** `04:12` on the reader's clock. */
function clock(at: number, timeZone = ZONE): string {
  return new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit', timeZone }).format(at);
}

async function finished(rpc: Rpc, jobId: string): Promise<void> {
  await expect
    .poll(async () => (await rpc<{ state: string }>('jobs.get', { id: jobId })).state, {
      timeout: 120_000,
      intervals: [250, 500, 1_000],
    })
    .not.toBe('running');
}

async function poll(rpc: Rpc): Promise<void> {
  const asked = await rpc<{ job_id: string }>('monitor.poll_now', { device_ids: [night.switchId] });
  await finished(rpc, asked.job_id);
}

test.beforeAll(async ({ request }) => {
  test.setTimeout(600_000);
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

  // Nothing moves on its own while a test is looking at it, and one failed
  // poll is enough to call a device down.
  await rpc('settings.set', { section: 'monitoring', value: { enabled: false, down_after: 1 } });
  await rpc('settings.set', { section: 'insights', value: { auto_scan: false } });

  night.began = Date.now();
  const lab = await rpc<{ id: string }>('labs.create', { name: 'Night' });
  await rpc('labs.node.add', { lab_id: lab.id, model: 'switch', name: 'SW1' });
  await rpc('labs.start', { id: lab.id });
  const devices = await rpc<{ id: string; name: string }[]>('devices.list');
  night.switchId = devices.find((device) => device.name === SWITCH)?.id ?? '';
  expect(night.switchId, 'the lab node is in the inventory').not.toBe('');

  const backup = await rpc<{ job_id: string }>('config.backup', {
    device_ids: [night.switchId],
    kinds: ['running'],
  });
  await finished(rpc, backup.job_id);

  const rule = await rpc<{ id: string }>('alerts.rules.save', {
    name: 'Lab switch down',
    severity: 'critical',
    for_s: 0,
    scope: { sites: [], roles: [], tags: [], device_ids: [], include_lab: true },
    condition: { type: 'device_down' },
  });
  await poll(rpc);
  await rpc('labs.node.update', { lab_id: lab.id, node: 'SW1', powered: false });
  await poll(rpc);
  await expect
    .poll(async () => (await rpc<{ rule_id: string }[]>('alerts.list', { state: 'open' })).length, {
      timeout: 30_000,
    })
    .toBeGreaterThan(0);
  const alerts = await rpc<{ id: string; rule_id: string }[]>('alerts.list', { state: 'open' });
  night.alertId = alerts.find((alert) => alert.rule_id === rule.id)?.id ?? '';
  expect(night.alertId, 'the rule raised the alert').not.toBe('');
  await rpc('alerts.ack', { id: night.alertId, note: 'Ali looks at it' });

  // Opened and resolved within the shift: once it was on the page and not on
  // the paper.
  const incident = await rpc<{ id: string }>('incidents.create', {
    title: 'Building B dark',
    severity: 'sev2',
    device_ids: [night.switchId],
    author: 'Hasan',
  });
  night.incidentId = incident.id;
  await rpc('incidents.update', { id: incident.id, state: 'resolved', root_cause: 'fibre cut at the gate' });
});

test.afterAll(async () => {
  await backend?.stop();
  if (uiDir) await rm(uiDir, { recursive: true, force: true });
});

// ------------------------------------------------------------------ helpers

const notesBox = (page: Page): Locator =>
  page.getByRole('textbox', { name: 'Notes for the next shift' });

/** The name under the notes. The shift log beside it asks for one too. */
const nameUnderNotes = (page: Page): Locator =>
  page.getByRole('textbox', { name: 'Your name' }).last();

const link = (id: string) => `/ops/handover?saved=${id}`;

async function handovers(rpc: Rpc): Promise<HandoverListResult['handovers']> {
  return (await rpc<HandoverListResult>('handover.list')).handovers;
}

/** The way back that the notice with these words offers. */
const undo = (page: Page, words: string): Locator =>
  page.getByRole('status').filter({ hasText: words }).getByRole('button', { name: 'Undo' });

/** Who sits at this browser, as if they had typed it here before. */
async function sitsDown(page: Page, name: string): Promise<void> {
  await page.addInitScript((who) => {
    try {
      if (window.localStorage.getItem('nocturne.ops.author') === null) {
        window.localStorage.setItem('nocturne.ops.author', JSON.stringify(who));
      }
    } catch {
      // No storage on this document (about:blank between two loads).
    }
  }, name);
}

// -------------------------------------------------------------------- tests

test('a note for the shift is one key and one line, and knows what the page is about', async ({
  page,
  request,
}) => {
  const console = watchConsole(page);
  const rpc = rpcFor(request, backend);

  // Not a page of operations: whoever writes the line is looking at a switch.
  await openApp(page, `/devices/${night.switchId}`, { backend });
  await expect(page.getByRole('heading', { name: SWITCH }).first()).toBeVisible({ timeout: 30_000 });
  await page.keyboard.press('ControlOrMeta+Shift+H');
  const dialog = page.getByRole('dialog', { name: 'Note for the shift' });
  await expect(dialog).toContainText(`About ${SWITCH}`);

  // The field has the focus: the other hand holds a telephone.
  await expect(dialog.getByRole('textbox', { name: 'What happened?' })).toBeFocused();
  await page.keyboard.type('the guard opens gate 2 for them');
  await page.keyboard.press('Enter');
  // A line belongs to somebody. The browser asks once and remembers.
  await expect(dialog.getByRole('alert')).toContainText('Say who is writing');
  expect((await rpc<LogListResult>('ops.log.list')).lines).toEqual([]);
  await dialog.getByRole('textbox', { name: 'Your name' }).fill('Hasan');
  await page.keyboard.press('Enter');
  await expect(dialog).toHaveCount(0, { timeout: 30_000 });
  await expect(page.getByText('It is in the shift log')).toBeVisible();

  const [line] = (await rpc<LogListResult>('ops.log.list')).lines;
  expect(line).toMatchObject({ text: 'the guard opens gate 2 for them', author: 'Hasan' });
  expect(line?.device).toMatchObject({ id: night.switchId, name: SWITCH });

  // It is found again, and it is in the handover without anybody copying it.
  const found = await rpc<SearchResult>('search.query', { q: 'gate 2' });
  expect(found.log.map((hit) => hit.id)).toEqual([line?.id]);
  const handover = await rpc<Handover>('handover.generate', { since: night.began });
  expect(handover.log?.map((entry) => entry.id)).toEqual([line?.id]);

  // On the handover's own page a call is written down with whom.
  await goTo(page, '/ops/handover');
  const log = page.getByRole('form', { name: 'Write a line in the shift log' });
  await log.getByRole('button', { name: 'I called…' }).click();
  await log.getByRole('textbox', { name: 'Whom did you call?' }).fill('CampusFibre');
  await log.getByRole('textbox', { name: 'What did they say?' }).fill('they come at six');
  await page.keyboard.press('Enter');
  const lines = page.getByTestId('log-line');
  await expect(lines).toHaveCount(2, { timeout: 30_000 });
  await expect(lines.first()).toContainText('Called CampusFibre: they come at six');
  await expect(lines.last()).toContainText(SWITCH);
  // Empty for the next line, and only now.
  await expect(log.getByRole('textbox', { name: 'What happened?' })).toHaveValue('');

  // Removed by mistake, and back with its own time.
  const before = (await rpc<LogListResult>('ops.log.list')).lines;
  await lines.last().getByRole('button', { name: /^Remove the line of/ }).click();
  await expect(lines).toHaveCount(1, { timeout: 30_000 });
  await undo(page, 'The line is removed').click();
  await expect(lines).toHaveCount(2, { timeout: 30_000 });
  const after = (await rpc<LogListResult>('ops.log.list')).lines;
  expect(after.map((entry) => [entry.at, entry.text, entry.author, entry.device?.id])).toEqual(
    before.map((entry) => [entry.at, entry.text, entry.author, entry.device?.id]),
  );

  expect(console.messages).toEqual([]);
});

test('a handover survives a look at an alert', async ({ page, request, context }) => {
  const console = watchConsole(page);
  const rpc = rpcFor(request, backend);

  await openApp(page, '/ops/handover', { backend });
  await notesBox(page).fill(HASANS_WORDS);
  await expect(page.getByText('Kept in this browser until you save it.')).toBeVisible();

  // The alert somebody took, with what they wrote, and a way to look at it.
  const taken = page.locator('[data-section="taken"]').getByTestId('handover-line');
  await expect(taken.first()).toContainText('Ali looks at it', { timeout: 30_000 });
  await taken.first().getByRole('link').first().click();
  await expect(page).toHaveURL(/#\/(monitoring|devices)/);
  // Meanwhile the night goes on. The sheet was read a moment ago and only an
  // open page hears what happens, so coming back has to read it again: at
  // once, not when its minute is over.
  await rpc('alerts.ack', { id: night.alertId, note: 'Omar is on his way to it' });
  await page.goBack();
  await expect(notesBox(page)).toHaveValue(HASANS_WORDS);
  await expect(taken.filter({ hasText: 'Omar is on his way to it' })).toHaveCount(1, { timeout: 10_000 });

  // A reload, and another window of the same browser, which writes on.
  await page.reload();
  await expect(notesBox(page)).toHaveValue(HASANS_WORDS, { timeout: 30_000 });
  const second = await context.newPage();
  await openApp(second, '/ops/handover', { backend });
  await expect(notesBox(second)).toHaveValue(HASANS_WORDS);
  await notesBox(second).fill(`${HASANS_WORDS}\nAnd the pump is loud.`);
  await expect(notesBox(page)).toHaveValue(/the pump is loud/);
  await second.close();
  expect(await handovers(rpc), 'nothing was saved by writing').toEqual([]);

  // Thrown away by mistake, and back.
  await page.getByRole('button', { name: 'Throw it away' }).click();
  await expect(notesBox(page)).toHaveValue('');
  await undo(page, 'What you wrote is thrown away').click();
  await expect(notesBox(page)).toHaveValue(/the pump is loud/);
  await notesBox(page).fill(HASANS_WORDS);

  expect(console.messages).toEqual([]);
});

test('a handover says who wrote it', async ({ page, request }) => {
  const console = watchConsole(page);
  const rpc = rpcFor(request, backend);

  await openApp(page, '/ops/handover', { backend });
  await notesBox(page).fill(HASANS_WORDS);
  await expect(page.getByTestId('handover-sheet')).toBeVisible({ timeout: 30_000 });
  await page.getByRole('button', { name: 'Save handover' }).click();
  // Not without a name, and the page says where it goes.
  await expect(page.getByText('A handover belongs to somebody. Say who.')).toBeVisible();
  await expect(nameUnderNotes(page)).toBeFocused();
  expect(await handovers(rpc)).toEqual([]);

  await nameUnderNotes(page).fill('Hasan');
  await page.getByRole('button', { name: 'Save handover' }).click();
  await expect(page.getByRole('heading', { name: 'Handover from Hasan' })).toBeVisible({
    timeout: 30_000,
  });
  const [head] = await handovers(rpc);
  written.hasan = head?.id ?? '';
  expect(head).toMatchObject({ author: 'Hasan', waiting: true, has_notes: true });
  await expect(page).toHaveURL(new RegExp(`saved=${written.hasan}$`));
  await expect(page.getByTestId('handover-notes')).toHaveText(HASANS_WORDS);
  await expect(page.getByRole('link', { name: /^Hasan/ })).toBeVisible();

  // The document has it too, and the audit trail, without a number nobody
  // can read as a time.
  const document_ = await rpc<Rendered>('handover.export', {
    id: written.hasan,
    format: 'markdown',
    utc_offset_minutes: ZONE_MINUTES,
  });
  expect(document_.content).toMatch(/Written by.*Hasan/);
  await goTo(page, '/ops/audit');
  const saved = page.locator('[data-action="handover.save"]').first();
  await expect(saved).toContainText('Hasan', { timeout: 30_000 });
  expect(await saved.innerText()).not.toMatch(/\d{12}/);
  // What was kept in this browser has arrived, so the page is empty again.
  await goTo(page, '/ops/handover');
  await expect(notesBox(page)).toHaveValue('');

  expect(console.messages).toEqual([]);
});

test('reading a colleague’s handover changes nothing in it', async ({ page, request }) => {
  const console = watchConsole(page);
  const rpc = rpcFor(request, backend);
  const before = await rpc<SavedHandover>('handover.get', { id: written.hasan });

  await sitsDown(page, 'Sara');
  await openApp(page, link(written.hasan), { backend });
  await expect(page.getByTestId('handover-notes')).toHaveText(HASANS_WORDS, { timeout: 30_000 });
  // It opens to be read: the one field on it is for whoever takes over.
  await expect(notesBox(page)).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Save handover' })).toHaveCount(0);

  await page.getByRole('button', { name: 'Write mine from there on' }).click();
  await expect(notesBox(page)).toHaveValue('');
  await expect(page.getByRole('combobox', { name: 'Period' }).locator('option:checked')).toHaveText(
    `Since the last handover (today ${clock(before.period.until)})`,
  );
  await notesBox(page).fill('Quiet since Hasan left.');
  await page.getByRole('button', { name: 'Save handover' }).click();
  await expect(page.getByRole('heading', { name: 'Handover from Sara' })).toBeVisible({
    timeout: 30_000,
  });

  const [mine, his] = await handovers(rpc);
  written.sara = mine?.id ?? '';
  expect([mine?.author, his?.author]).toEqual(['Sara', 'Hasan']);
  // Nothing between the two is told by nobody.
  expect(mine?.period.since).toBe(before.period.until);
  expect(await rpc<SavedHandover>('handover.get', { id: written.hasan })).toEqual(before);

  // What Hasan's has already is one line here, not the whole night again.
  const known = page.locator('[data-section="known"]');
  await expect(known).toContainText('Hasan');

  expect(console.messages).toEqual([]);
});

test('two people who change one handover see both texts, and it stays its writer’s', async ({
  page,
  request,
}) => {
  const console = watchConsole(page);
  const rpc = rpcFor(request, backend);
  const before = await rpc<SavedHandover>('handover.get', { id: written.hasan });

  await sitsDown(page, 'Sara');
  await openApp(page, link(written.hasan), { backend });
  await page.getByRole('button', { name: 'More for this handover' }).click();
  await page.getByRole('menuitem', { name: 'Change it…' }).click();
  await expect(notesBox(page)).toHaveValue(HASANS_WORDS, { timeout: 30_000 });
  await notesBox(page).fill('The key is with me now.');

  // Left by mistake: *Undo* is back in the form, with the words.
  await page.getByRole('button', { name: 'Leave it as it was' }).click();
  await expect(page.getByTestId('handover-notes')).toHaveText(HASANS_WORDS, { timeout: 30_000 });
  await undo(page, 'It is left as it was').click();
  await expect(notesBox(page)).toHaveValue('The key is with me now.', { timeout: 30_000 });

  // Meanwhile Hasan adds what he forgot.
  await rpc('handover.save', {
    id: written.hasan,
    seen_at: before.updated_at,
    notes: `${HASANS_WORDS}\nThe pump is loud.`,
    author: 'Hasan',
  });
  await page.getByRole('button', { name: 'Save the change' }).click();
  const conflict = page.getByTestId('handover-conflict');
  await expect(conflict).toContainText('The pump is loud.', { timeout: 30_000 });
  await expect(conflict).toContainText('Nothing of yours is saved yet');
  await expect(notesBox(page)).toHaveValue('The key is with me now.');
  expect((await rpc<SavedHandover>('handover.get', { id: written.hasan })).notes).toContain('pump');

  await conflict.getByRole('button', { name: 'Put it before mine' }).click();
  await page.getByRole('button', { name: 'Save the change' }).click();
  await expect(page.getByTestId('handover-facts')).toContainText('by Sara', { timeout: 30_000 });
  const after = await rpc<SavedHandover>('handover.get', { id: written.hasan });
  expect(after.notes).toBe(`${HASANS_WORDS}\nThe pump is loud.\n\nThe key is with me now.`);
  expect([after.author, after.changed_by]).toEqual(['Hasan', 'Sara']);
  // Their words changed. The night did not.
  expect(after.data).toEqual(before.data);
  await expect(page.getByRole('heading', { name: 'Handover from Hasan' })).toBeVisible();

  // The browser may complain that a request was refused: that was the point.
  expect(console.messages.filter((message) => !message.includes('409'))).toEqual([]);
});

test('a handover somebody saves while I write does not take my night from me', async ({
  page,
  request,
}) => {
  const console = watchConsole(page);
  const rpc = rpcFor(request, backend);
  const sara = await rpc<SavedHandover>('handover.get', { id: written.sara });

  await sitsDown(page, 'Omar');
  await openApp(page, '/ops/handover', { backend });
  await notesBox(page).fill('B-SW05 flaps.');
  const sheet = page.getByTestId('handover-sheet');
  await expect(sheet).toBeVisible({ timeout: 30_000 });
  const later = page.getByTestId('handover-later');
  await expect(later).toHaveCount(0);

  const alis = await rpc<SavedHandover>('handover.save', {
    since: sara.period.until,
    author: 'Ali',
  });
  await expect(later).toContainText('Ali saved a handover while you were writing', { timeout: 30_000 });
  const since = `From today ${clock(sara.period.until)}`;
  await later.getByRole('button', { name: /^Begin today .*, as before$/ }).click();
  await expect(later).toHaveCount(0);
  await expect(page.getByText(since)).toBeVisible();
  await expect(notesBox(page)).toHaveValue('B-SW05 flaps.');

  // What goes out begins there, to the millisecond, although the page shows minutes.
  await page.getByRole('button', { name: 'Save handover' }).click();
  await expect(page.getByRole('heading', { name: 'Handover from Omar' })).toBeVisible({
    timeout: 30_000,
  });
  const [omars] = await handovers(rpc);
  expect(omars).toMatchObject({ author: 'Omar', period: { since: sara.period.until } });

  await rpc('handover.delete', { id: omars?.id });
  await rpc('handover.delete', { id: alis.id });
  expect(console.messages).toEqual([]);
});

test('the Overview asks until somebody has taken over, by name', async ({ page, request }) => {
  const console = watchConsole(page);
  const rpc = rpcFor(request, backend);
  const [newest] = await handovers(rpc);
  expect(newest?.id).toBe(written.sara);

  await openApp(page, '/', { backend });
  const asks = `Handover from Sara, today ${clock(newest?.created_at ?? 0)}: nobody has taken over yet`;
  await expect(page.getByText(asks)).toBeVisible({ timeout: 30_000 });
  await page.getByRole('link', { name: `Read it: ${asks}` }).click();
  await expect(page.getByRole('heading', { name: 'Handover from Sara' })).toBeVisible({
    timeout: 30_000,
  });

  const form = page.getByRole('form', { name: 'Take this handover over' });
  await form.getByRole('button', { name: 'I have taken over' }).click();
  await expect(form.getByRole('alert')).toHaveText('Say who takes over.');
  await form.getByRole('textbox', { name: 'Your name' }).fill('Omar');
  await page.keyboard.press('Enter');
  await expect(page.getByTestId('handover-facts')).toContainText('taken over by Omar', {
    timeout: 30_000,
  });
  await expect(form).toHaveCount(0);

  // Pressed too early: the notice has the way back, and it waits again.
  await undo(page, 'Omar has taken over').click();
  await expect(form).toBeVisible({ timeout: 30_000 });
  await form.getByRole('textbox', { name: 'Your name' }).fill('Omar');
  await page.keyboard.press('Enter');
  await expect(form).toHaveCount(0, { timeout: 30_000 });

  // A second one does not take his place.
  await expect(rpc('handover.take_over', { id: written.sara, author: 'Ali' })).rejects.toThrow(
    /conflict.*Omar/,
  );
  expect((await rpc<SavedHandover>('handover.get', { id: written.sara })).taken_over?.by).toBe('Omar');

  // It goes from the Overview by itself, and an Undo brings it back.
  await goTo(page, '/');
  await expect(page.getByText('nobody has taken over yet')).toHaveCount(0);
  await expect(page.getByRole('heading', { name: 'Needs attention' }).first()).toBeVisible();
  await rpc('handover.give_back', { id: written.sara });
  await expect(page.getByText(asks)).toBeVisible({ timeout: 30_000 });
  await rpc('handover.take_over', { id: written.sara, author: 'Omar' });
  await expect(page.getByText(asks)).toHaveCount(0, { timeout: 30_000 });

  expect(console.messages).toEqual([]);
});

test('a document carries the reader’s times, and every line the page has', async ({ page, request }) => {
  const console = watchConsole(page);
  const rpc = rpcFor(request, backend);

  await openApp(page, link(written.hasan), { backend });
  const lines = page.getByTestId('handover-line');
  await expect(lines.first()).toBeVisible({ timeout: 30_000 });
  // What the page says, line by line, without the buttons in it.
  const said = await lines.evaluateAll((rows) =>
    rows.map((row) => {
      const copy = row.cloneNode(true) as HTMLElement;
      for (const button of copy.querySelectorAll('button')) button.remove();
      return (copy.textContent ?? '').replace(/\s+/g, ' ').trim();
    }),
  );
  expect(said.some((line) => line.includes('Building B dark') && line.includes('fibre cut at the gate'))).toBe(true);

  await page.getByRole('button', { name: 'Export' }).click();
  const dialog = page.getByRole('dialog', { name: 'Export this handover' });
  await dialog.getByRole('combobox').first().selectOption('html');
  const paper = page.frameLocator('iframe[title$="(preview)"]').locator('body');
  await expect(paper).toContainText('Building B dark', { timeout: 30_000 });
  const printed = ((await paper.textContent()) ?? '').replace(/\s+/g, '');
  for (const line of said) {
    // The page marks a lab device with a pill, the paper with a word.
    const words = line.replace(/LAB$/, '').replace(/\s+/g, '');
    expect(printed, line).toContain(words);
  }

  // Asked for without a clock, the engine has only its own to print.
  const outage = (await rpc<SavedHandover>('handover.get', { id: written.hasan })).data.happened?.[0];
  expect(outage, 'the switch went down').toBeDefined();
  const at = outage?.from ?? 0;
  const mine = await rpc<Rendered>('handover.export', {
    id: written.hasan,
    format: 'markdown',
    utc_offset_minutes: ZONE_MINUTES,
  });
  const london = await rpc<Rendered>('handover.export', {
    id: written.hasan,
    format: 'markdown',
    utc_offset_minutes: 0,
  });
  expect(mine.content).toContain(clock(at));
  expect(london.content).toContain(clock(at, 'UTC'));
  expect(london.content).not.toContain(clock(at));
  await page.keyboard.press('Escape');

  // The same for the review of an incident, from its page.
  const asked = page.waitForRequest(
    (sent) =>
      sent.url().endsWith('/api/rpc') &&
      (sent.postDataJSON() as { method?: string }).method === 'incidents.export',
  );
  await goTo(page, `/ops/incidents?incident=${night.incidentId}`);
  await page.getByRole('button', { name: /Export/ }).first().click();
  expect(((await asked).postDataJSON() as { params: object }).params).toMatchObject({
    id: night.incidentId,
    utc_offset_minutes: ZONE_MINUTES,
  });

  expect(console.messages).toEqual([]);
});

test('the night that took six sheets of paper is one', async ({ page }) => {
  await page.setContent(await readFile(TESTERS_NIGHT, 'utf8'));
  await expect(page.getByRole('heading', { name: 'What happened' })).toBeVisible();
  for (const format of ['A4', 'Letter']) {
    const paper = (await page.pdf({ format })).toString('latin1');
    // `/Type /Pages` is the tree, `/Type /Page` one sheet.
    expect(paper.match(/\/Type\s*\/Page(?!s)/g) ?? [], format).toHaveLength(1);
  }
});

test('a link from the audit trail opens its note, its handover and its report', async ({
  page,
  request,
}) => {
  const console = watchConsole(page);
  const rpc = rpcFor(request, backend);
  const note = await rpc<{ id: string }>('notes.save', {
    title: 'The key to gate 2',
    body: 'The guard has it from six in the evening.',
    author: 'Hasan',
  });
  // Another one, written later: a page that only opens the newest is no answer.
  await rpc('notes.save', { title: 'Printer', body: 'Second floor.', author: 'Sara' });
  const report = await rpc<{ id: string }>('reports.save', {
    kind: 'inventory',
    format: 'markdown',
    title: 'What we had on Christmas Day',
  });

  await openApp(page, '/ops/audit', { backend });
  const linkIn = (action: string, words: string) =>
    page.locator(`[data-action="${action}"]`).filter({ hasText: words }).first().getByRole('link').last();

  await linkIn('notes.create', 'The key to gate 2').click({ timeout: 30_000 });
  await expect(page).toHaveURL(new RegExp(`/ops/notes\\?note=${note.id}$`));
  await expect(page.getByRole('textbox', { name: 'Title' })).toHaveValue('The key to gate 2', {
    timeout: 30_000,
  });
  await expect(page.getByRole('textbox', { name: 'Body' })).toHaveValue(/from six in the evening/);

  await goTo(page, '/ops/audit');
  await linkIn('handover.save', 'Sara').click({ timeout: 30_000 });
  await expect(page).toHaveURL(/\/ops\/handover\?saved=/);
  await expect(page.getByRole('heading', { name: /^Handover from/ })).toBeVisible({ timeout: 30_000 });

  await goTo(page, '/ops/audit');
  await linkIn('reports.save', 'What we had on Christmas Day').click({ timeout: 30_000 });
  await expect(page).toHaveURL(new RegExp(`/ops/reports\\?report=${report.id}$`));
  await expect(page.getByText('What we had on Christmas Day').first()).toBeVisible({ timeout: 30_000 });
  await expect(page.getByText(SWITCH).first()).toBeVisible();

  // Gone since: the address says so, and what else there is.
  await rpc('notes.delete', { id: note.id });
  await goTo(page, `/ops/notes?note=${note.id}`);
  await expect(page.getByText('That note is not here any more')).toBeVisible({ timeout: 30_000 });
  // Deleting one from its own page leads back to where the next is written.
  const third = await rpc<SavedHandover>('handover.save', { since: night.began, author: 'Ali' });
  await goTo(page, link(third.id));
  await page.getByRole('button', { name: 'More for this handover' }).click();
  await page.getByRole('menuitem', { name: 'Delete it…' }).click();
  await page.getByRole('dialog').getByRole('button', { name: 'Delete it' }).click();
  await expect(notesBox(page)).toBeVisible({ timeout: 30_000 });
  await expect(page).toHaveURL(/\/ops\/handover$/);
  expect((await handovers(rpc)).map((one) => one.id)).not.toContain(third.id);
  await goTo(page, link(third.id));
  await expect(page.getByText('That handover is not here any more')).toBeVisible({ timeout: 30_000 });
  await goTo(page, '/ops/reports?report=nosuchreport0000');
  await expect(page.getByText('That report is not kept any more')).toBeVisible({ timeout: 30_000 });

  // The browser may complain that something was not found: it was not.
  expect(console.messages.filter((message) => !message.includes('404'))).toEqual([]);
});

test('on a phone the handover is one column that never moves sideways', async ({ page, request }) => {
  const console = watchConsole(page);
  const rpc = rpcFor(request, backend);
  await page.setViewportSize({ width: 390, height: 844 });
  // Unfolded, the navigation leaves a page 174 of these pixels.
  await openApp(page, link(written.hasan), { backend, navCollapsed: true });
  await expect(page.getByTestId('handover-line').first()).toBeVisible({ timeout: 30_000 });
  // What is in the page; the bar above it is the shell's.
  const sideways = () =>
    page.getByRole('main').evaluate((main) =>
      [main, ...main.querySelectorAll('*')]
        .filter((element) => {
          const { overflowX } = getComputedStyle(element);
          return (
            (overflowX === 'auto' || overflowX === 'scroll') &&
            element.scrollWidth > element.clientWidth + 1
          );
        })
        .map(
          (element) =>
            `${element.tagName}.${element.className}: ${element.scrollWidth} in ${element.clientWidth}`,
        )
        // The tabs are a strip that is meant to move.
        .filter((name) => !/tab/i.test(name)),
    );
  expect(await sideways()).toEqual([]);

  // Neither a name without a space in it nor a long address makes it wider.
  const line = await rpc<LogLine>('ops.log.add', {
    text: `Sent the picture to https://${'pictures-of-the-old-library.'.repeat(8)}example.net/`,
    author: 'Abdulrahman'.repeat(16),
  });
  await goTo(page, '/ops/handover');
  await expect(page.getByTestId('handover-sheet')).toBeVisible({ timeout: 30_000 });
  await expect(page.getByTestId('log-line').filter({ hasText: 'pictures-of-the' })).toBeVisible();
  expect(await sideways()).toEqual([]);
  await rpc('ops.log.delete', { id: line.id });

  expect(console.messages).toEqual([]);
});
