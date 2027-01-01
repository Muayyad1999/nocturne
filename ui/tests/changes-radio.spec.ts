/**
 * Radio changes on the Changes page: what the plan says, what a person signs
 * and what is told while it runs and after it ended.
 *
 * They run on the mock transport (`support/radioWorld.ts`), because the change
 * engine cannot plan a radio change yet. So these specs prove what the page
 * makes of the documents in `docs/dev/spec-radio.md`, and nothing about what
 * the engine or a radio does. Ordinary changes are tested against the real
 * engine in `changes.spec.ts`.
 */

import { expect, test, type Locator, type Page } from '@playwright/test';
import type { ChangeView, GuardEntry, Survey } from '../src/api/types/changes';
import { goTo, openApp, settle, watchConsole, type ConsoleWatch, type OpenOptions } from './support/app';
import * as radio from './support/radioChanges';
import {
  callsTo,
  replaceChange,
  report,
  serve,
  setFailing,
  setGuards,
  setJob,
  setSettings,
  SETTINGS,
  type World,
} from './support/radioWorld';

const MINUTE = 60_000;

test.use({ timezoneId: 'UTC' });

/** Opens the page of the first change of `world`, or the list of them. */
async function open(page: Page, world: World, options: OpenOptions & { list?: boolean } = {}): Promise<ConsoleWatch> {
  const { list = false, ...rest } = options;
  const console = watchConsole(page);
  await page.clock.setFixedTime(radio.NOW);
  await serve(page, world);
  await openApp(page, list ? '/changes' : `/changes/${world.changes[0]?.id}`, { latency: 0, ...rest });
  return console;
}

const step = (page: Page, id: string) => page.locator(`[data-testid="radio-step"][data-step="${id}"]`);
const figure = (page: Page, id: string) => page.locator(`[data-testid="radio-figures"] [data-figure="${id}"]`);
const hold = (page: Page, id: string) => page.locator(`[data-testid="radio-holds"] [data-hold="${id}"]`);
const linesOf = (scope: Locator) => scope.getByTestId('radio-line').allTextContents();
const attributes = (rows: Locator, name: string) =>
  rows.evaluateAll((nodes, attribute) => nodes.map((node) => node.getAttribute(attribute)), name);
/** What is said in passing, in the corner of the window. */
const toasts = (page: Page) => page.getByRole('region', { name: /Notifications/ });
/** A question the page asks before it does something. */
const question = (page: Page) => page.getByRole('dialog');
const typeName = (page: Page, name: string) => page.getByRole('textbox', { name: `Type ${name} to confirm` });

/**
 * What nobody can see the whole of, here and inside it: whatever is wider
 * than the box it stands in, whether it sticks out or is cut off. A box
 * inside that scrolls by itself may hold more than it shows; the page may
 * not, because then all of it has to be pushed sideways.
 */
const cutOff = (within: Locator) =>
  within.evaluate((start) => {
    const wider = (node: Element) => node.scrollWidth - node.clientWidth > 1;
    const found: string[] = [];
    const look = (node: Element) => {
      if (node !== start && /(auto|scroll)/.test(getComputedStyle(node).overflowX)) return;
      // A label for screen readers alone is a box of one pixel, and a word in a line has none.
      if (node.clientWidth > 1 && wider(node)) found.push(`${node.tagName} ${node.textContent?.slice(0, 60)}`);
      if (node.clientWidth !== 1) [...node.children].forEach(look);
    };
    look(start);
    return found;
  });

/** The dead-man of the move itself, on the device it is written for. */
const own = (over: Partial<GuardEntry> = {}) =>
  radio.guardEntry({
    device_id: radio.TOWER_A,
    mac: radio.MAC_A,
    name: radio.guardName(radio.RETUNE),
    change_id: radio.RETUNE,
    restores: [{ property: 'frequency', value: '5745' }],
    armed_at: radio.APPLIED_AT + 23_000,
    due_at: radio.APPLIED_AT + 533_000,
    ...over,
  });

/** A move that was tried and did not come back; the dead-man may still be armed. */
const lost = () =>
  radio.retune({
    state: 'failed',
    result: radio.resultOf({
      state: 'failed',
      error: 'the link did not come back: frequency was set back on TOWER-A at 21:13, and TOWER-B has not registered since.',
      steps: radio.steps(
        'backup',
        ['arm', 'one line'],
        ['armed', 'due in 510 s by its own clock'],
        ['set', 'frequency'],
        ['follow', 'TOWER-B did not register within 180 s', false, 180],
        ['revert', 'frequency'],
        ['home', 'TOWER-B did not register within 360 s', false, 360],
      ),
      sent: radio.SENT_BACK,
      verification: [
        { name: 'peer', ok: false, detail: 'TOWER-B is not registered' },
        { name: 'signal', ok: true, not_run: true, detail: 'there is no peer to read a signal from' },
      ],
    }),
  });

const applied = (plan?: ChangeView['targets'][number]['plan']) =>
  radio.retune({
    state: 'applied',
    ...(plan ? { plan } : {}),
    result: radio.resultOf({
      state: 'applied',
      steps: radio.steps('backup', 'arm', 'armed', 'set', 'reach_test', 'follow', 'verify', 'confirm', 'disarmed'),
      sent: radio.SENT_RETUNE,
      verification: [{ name: 'peer', ok: true, detail: 'TOWER-B is registered' }],
      after_version_id: 43,
    }),
  });

// ----------------------------------------------------------------- the plan

test.describe('the plan of a radio change', () => {
  test('says step by step what is sent where, and how long each wait may take', async ({ page }) => {
    const console = await open(page, { changes: [radio.retune()] });

    await expect(page.getByTestId('device-card')).toHaveAttribute('data-kind', 'radio');
    expect(await attributes(page.getByTestId('radio-step'), 'data-step')).toEqual([
      'before', 'arm', 'set', 'reach_test', 'follow', 'management', 'verify', 'confirm', 'witness', 'after',
    ]);

    // The lines are the plan's own, letter for letter, each under the step that sends it.
    const name = radio.guardName(radio.RETUNE);
    expect(await linesOf(step(page, 'arm'))).toEqual([
      radio.armLine(name, 510, '/interface wireless set wlan1 frequency=5745'),
    ]);
    await expect(step(page, 'arm')).toContainText(`Read back with ${radio.checkLine(name)}`);
    expect(await linesOf(step(page, 'set'))).toEqual(['/interface wireless set wlan1 frequency=5795']);
    expect(await linesOf(step(page, 'confirm'))).toEqual([radio.disarmLine(name)]);
    for (const quiet of ['before', 'reach_test', 'follow', 'management', 'verify', 'witness', 'after']) {
      expect(await linesOf(step(page, quiet)), quiet).toEqual([]);
    }

    // The device each runs on, and the longest it may take.
    await expect(step(page, 'set')).toContainText('on TOWER-A');
    await expect(step(page, 'follow')).toContainText('on TOWER-A, up to 180 s (3m)');
    await expect(step(page, 'management')).toContainText('on TOWER-B, up to 120 s (2m)');

    const back = page.getByRole('list', { name: 'If it is not confirmed: lines sent to TOWER-A' });
    expect(await linesOf(back)).toEqual(['/interface wireless set wlan1 frequency=5745']);
    expect(console.messages).toEqual([]);
  });

  test('gives the deadlines in seconds, with what set the follow deadline and when the dead-man runs', async ({ page }) => {
    const console = await open(page, { changes: [radio.retune()] });

    await expect(figure(page, 'follow')).toContainText('180 s (3m)');
    await expect(figure(page, 'follow')).toContainText('estimated, never measured on this link');
    await expect(figure(page, 'outage')).toContainText('870 s (14m 30s)');
    await expect(figure(page, 'guard')).toContainText('510 s (8m 30s)');
    await expect(figure(page, 'guard')).toContainText('on TOWER-A, unless it is removed first');

    expect(await attributes(page.getByTestId('radio-moment'), 'data-moment')).toEqual([
      'set', 'follow', 'management', 'guard', 'worst',
    ]);
    await expect(page.getByTestId('radio-moment').nth(1)).toContainText(
      'TOWER-B is registered on 5805/40, or 5755/40 is set again',
    );
    expect(console.messages).toEqual([]);
  });

  test('names a follow deadline that was measured by what set it, not by a word of the page', async ({ page }) => {
    await open(page, {
      changes: [
        radio.retune({}, {
          measured: true,
          follow_deadline_s: 90,
          follow_set_by: 'twice the longest of 4 measured moves of this link',
        }),
      ],
    });
    await expect(figure(page, 'follow')).toContainText('90 s');
    await expect(figure(page, 'follow')).toContainText('twice the longest of 4 measured moves of this link');
    await expect(figure(page, 'follow')).not.toContainText('estimated');
  });

  test('says what has to hold before it counts, and what alone changes in the configuration', async ({ page }) => {
    await open(page, { changes: [radio.retune()] });

    await expect(hold(page, 'master')).toHaveText('TOWER-A reports 5795 MHz as its control frequency.');
    await expect(hold(page, 'peer')).toHaveText(
      'TOWER-B reports the same frequency, and TOWER-A as the master it is registered with.',
    );
    await expect(hold(page, 'stable')).toContainText('for 60 s');
    await expect(hold(page, 'configuration')).toContainText('in the radio’s own line only frequency may');

    await expect(page.getByTestId('radio-changes')).toContainText('frequency5745');
    await expect(page.getByTestId('radio-changes')).toContainText('5795');
    await expect(page.getByTestId('device-card')).toContainText(
      'Nothing else on TOWER-A changes, and nothing at all on TOWER-B: it is only read.',
    );
  });

  test('says above everything else which parts have not met a real device, and which setting let them in', async ({
    page,
  }) => {
    await open(page, { changes: [radio.retune()] });

    const banner = page.getByTestId('radio-unverified');
    await expect(banner).toContainText('Parts of this plan have not been checked against a real RouterOS device');
    await expect(banner.getByRole('listitem')).toHaveText([
      'the line that sets the channel',
      'the list of permitted channels, with its radar marks and power limits',
      'the shape of this radio’s line in the configuration',
      'the dead-man on the device',
    ]);
    await expect(banner).toContainText('that setting also opens the unverified writes of every other device type');

    const top = await banner.boundingBox();
    const first = await step(page, 'before').boundingBox();
    expect(top?.y ?? Infinity).toBeLessThan(first?.y ?? 0);
  });

  test('says before anybody signs it that Nocturne would refuse to apply it, while that setting is off', async ({
    page,
  }) => {
    const refuses = 'As things stand Nocturne refuses to apply this plan: the installation-wide setting';
    const settings = { ...SETTINGS, allow_unverified_writes: false };
    await open(page, { changes: [radio.retune({}, { setting_opened: false })], settings });
    await expect(page.getByTestId('radio-unverified')).toContainText(refuses);
    await expect(page.getByRole('region', { name: 'Approval' })).toContainText(refuses);

    // Turned on elsewhere while the page is open: the page takes it back.
    await setSettings(page, SETTINGS);
    await expect(page.getByTestId('device-card')).not.toContainText(refuses);
    await expect(page.getByRole('region', { name: 'Approval' })).not.toContainText(refuses);

    await open(page, { changes: [radio.retune({ state: 'approved' })], settings });
    await expect(page.getByRole('region', { name: 'Apply' })).toContainText(refuses);
  });

  test('of a lab’s radios is marked as a lab’s, with the lab’s own waits and nothing unverified', async ({ page }) => {
    const { change, devices, profile } = radio.labMove();
    await open(page, { changes: [change], devices, profiles: [profile] });

    await expect(page.getByTestId('device-card').getByText('LAB', { exact: true })).toBeVisible();
    await expect(page.getByTestId('radio-unverified')).toHaveCount(0);
    await expect(figure(page, 'follow')).toContainText('30 s');
    await expect(figure(page, 'guard')).toContainText('100 s');
    await expect(figure(page, 'outage')).toContainText('160 s (2m 40s)');
    expect((await linesOf(step(page, 'arm')))[0]).toMatch(/^schedule add nocturne-guard-/);
  });

  test('shows the way to the device hop by hop, on what evidence, and what could not be seen', async ({ page }) => {
    await open(page, { changes: [radio.prepare(), radio.retune()] });

    await expect(page.getByTestId('reach')).toHaveText('Reached through its own link');
    await expect(page.getByTestId('device-card')).toContainText(
      'Nocturne talks to TOWER-B across the link this change touches (TOWER-A wlan1): while that link is down, TOWER-B cannot be reached.',
    );
    await expect(page.getByRole('list', { name: 'The way from TOWER-B to Nocturne, hop by hop' }).getByRole('listitem')).toHaveText([
      'TOWER-B sees Nocturne at 192.0.2.200: taken from Nocturne’s socket, not from the device.',
      'TOWER-B sends to 192.0.2.10 by wlan1: a radio.',
    ]);
    await expect(page.getByTestId('reach-not-seen')).toContainText('Not seen: RIDGE-1 to RIDGE-2');
    await expect(page.getByTestId('reach-not-seen')).toContainText('Nocturne cannot tell');
  });

  test('shows the last reach test where it did not pass, before anybody relies on “directly”', async ({ page }) => {
    await open(page, {
      changes: [
        radio.retune({}, {
          reach: {
            ...radio.retunePlan().reach,
            last_test: {
              change_id: radio.EARLIER,
              at: radio.NOW - 2 * 24 * 60 * MINUTE,
              passed: false,
              seen: 'no two reads in a row showed TOWER-B gone',
            },
          },
        }),
      ],
    });
    const test = page.getByTestId('reach-test');
    await expect(test).toContainText('did not show TOWER-A answering while its link was down');
    await expect(test).toContainText('no two reads in a row showed TOWER-B gone.');
    await expect(test).toContainText('this retune will be put back the same way');
    await expect(test.getByRole('link', { name: 'The retune of 2026-11-12 21:30:00' })).toHaveAttribute(
      'href',
      `#/changes/${radio.EARLIER}`,
    );
  });

  test('puts the engine’s own figures beside the proposer’s, and says when they do not agree', async ({ page }) => {
    await open(page, {
      changes: [
        radio.retune({}, {
          engine: {
            input_hash: 'c0ffee',
            claimed: { channel: radio.CH_5795, q: 1, gain: 0.42 },
            recomputed: { channel: radio.CH_5795, q: 0.61, gain: 0.08 },
            agrees: false,
          },
        }),
      ],
    });
    await expect(page.getByTestId('figures-disagree')).toContainText(
      'The engine’s own figures are not the ones this was proposed with',
    );
    await expect(page.getByTestId('figures-disagree')).toContainText('2 figures below differ');
    const table = page.getByRole('table', { name: 'The figures of the proposal beside the engine’s own' });
    await expect(table.locator('tbody tr').filter({ hasText: 'Channel' })).toContainText('the same');
    await expect(table.locator('tbody tr').filter({ hasText: 'Gain' })).toContainText('0.420');
    await expect(table.locator('tbody tr').filter({ hasText: 'Gain' })).toContainText('0.080');
    await expect(table.locator('tbody tr').filter({ hasText: 'Gain' })).toContainText('differs');
  });

  test('shows a line it has no place for, rather than leaving it out of what is approved', async ({ page }) => {
    // A survey arms nothing, so a plan of one that does is not what this page expects.
    const plan = radio.retunePlan({
      step: 'survey',
      operate: ['/interface wireless scan wlan1 rounds=1'],
      coverage: { known: false, control_mhz: [] },
    });
    await open(page, { changes: [radio.survey({ plan: radio.planOf(plan, { commands: [] }) })] });
    await expect(step(page, 'also')).toContainText('Also in this plan');
    expect(await linesOf(step(page, 'also'))).toContain(radio.disarmLine(radio.guardName(radio.RETUNE)));
  });

  test('says whether the dead-man was ever seen to work here', async ({ page }) => {
    await open(page, { changes: [radio.retune()] });
    await expect(page.getByTestId('guard-proof')).toContainText('it ran 61 s after it was armed');
    await expect(page.getByTestId('guard-proof')).toContainText('the revert’s own run can interrupt the link');

    await open(page, {
      changes: [radio.retune()],
      proofs: [radio.guardProof({ valid: false, invalid_because: 'the software on TOWER-A changed' })],
    });
    await expect(page.getByTestId('guard-proof')).toContainText('no longer counts: the software on TOWER-A changed.');

    // A later test that does not count, on another link perhaps, takes nothing from the one the plan rests on.
    await open(page, {
      changes: [radio.retune()],
      proofs: [
        radio.guardProof({
          id: 'proof3proof3proo',
          at: radio.NOW - 60_000,
          valid: false,
          invalid_because: 'it was made under another login',
          measured: { fired_after_s: 75, blinked: false },
        }),
        radio.guardProof(),
      ],
    });
    await expect(page.getByTestId('guard-proof')).toContainText('it ran 61 s after it was armed');
    await expect(page.getByTestId('guard-proof')).not.toContainText('no longer counts');

    await open(page, { changes: [radio.retune()], proofs: [] });
    await expect(page.getByTestId('guard-proof')).toHaveText('No test of the dead-man on this radio is on record.');
  });

  test('does not say that the revert’s own run spares the link where the test could not tell', async ({ page }) => {
    // One made while the link was down.
    await open(page, { changes: [radio.retune()], proofs: [radio.guardProof({ measured: { fired_after_s: 61 } })] });
    await expect(page.getByTestId('guard-proof')).toContainText('restarts it is not known');
    await expect(page.getByTestId('guard-proof')).not.toContainText('did not restart it');
  });
});

// ---------------------------------------------------- the other radio changes

test.describe('each kind of radio change', () => {
  test('a slave Nocturne cannot read is what the person states by approving', async ({ page }) => {
    await open(page, { changes: [radio.masterOnly()] });

    await expect(step(page, 'management')).toHaveCount(0);
    await expect(step(page, 'witness')).toHaveCount(0);
    await expect(page.getByTestId('radio-assumed')).toContainText('the slave’s permitted power on 5805/40');
    await expect(page.getByRole('region', { name: 'Approval' })).toContainText(
      `The radio ${radio.MAC_B} cannot be read: by approving you state that it looks on 5805/40.`,
    );
  });

  test('a list that is added to is set through its own link, and never taken back by Nocturne', async ({ page }) => {
    await open(page, { changes: [radio.prepare()] });

    expect(await attributes(page.getByTestId('radio-step'), 'data-step')).toEqual([
      'before', 'arm', 'set', 'follow', 'confirm', 'after',
    ]);
    expect(await linesOf(step(page, 'set'))).toEqual([
      '/interface wireless set wlan1 scan-list=default,5745,5795',
    ]);
    await expect(page.getByRole('region', { name: 'Approval' })).toContainText(
      'Every entry makes each later reconnection of this link a little slower, for good: Nocturne never takes one out again.',
    );
  });

  test('a list that holds the frequency already is a plan that sends nothing, and says so', async ({ page }) => {
    const console = await open(page, { changes: [radio.prepareNothing()] });
    const why = 'The list on TOWER-B holds 5795 MHz already, so this plan sends nothing.';

    await expect(page.getByTestId('state-sentence')).toHaveText(`${why} The change can be cancelled.`);
    await expect(page.getByRole('region', { name: 'Approval' })).toContainText(why);
    // No step, wait, condition or dead-man of a change that would send something.
    for (const id of ['radio-step', 'radio-line', 'radio-moment', 'radio-figures', 'radio-holds', 'confirm-statement']) {
      await expect(page.getByTestId(id), id).toHaveCount(0);
    }
    await expect(page.getByTestId('device-card')).toContainText('Nothing in the configuration of the radio changes.');
    expect(console.messages).toEqual([]);
  });

  test('a survey says that nothing protects it, and which frequencies it covers', async ({ page }) => {
    await open(page, { changes: [radio.survey()] });

    await expect(page.getByTestId('survey-coverage')).toHaveText(
      'It covers 4 frequencies: 5745, 5765, 5785, 5805 MHz.',
    );
    expect(await linesOf(step(page, 'survey'))).toEqual(['/interface wireless scan wlan1 rounds=1']);
    await expect(step(page, 'arm')).toHaveCount(0);
    await expect(page.getByTestId('device-card')).toContainText(
      'No revert protects a survey: it changes no configuration.',
    );
  });

  test('what a survey heard is a list, with what it cannot claim and what was left out', async ({ page }) => {
    const console = await open(page, {
      changes: [
        radio.survey({
          state: 'applied',
          result: radio.resultOf({
            state: 'applied',
            steps: radio.steps('backup', ['survey', '6 s']),
            sent: [{ command: '/interface wireless scan wlan1 rounds=1', output: '', elapsed_ms: 6200 }],
            survey: radio.surveyResult({
              networks: [
                { address: '02:00:5E:20:00:01', ssid: 'valley-link', control_mhz: 5765, width_mhz: 20, signal_dbm: -74, own: false },
                // A name that turns the text after it around, as anybody may give their network.
                { address: '02:00:5E:20:00:02', ssid: 'free\u202ewifi', control_mhz: 5805, width_mhz: 40, signal_dbm: -61, own: false },
                { address: '02:00:5E:20:00:03', ssid: 'ridge', name: 'RIDGE-1', control_mhz: 5785, width_mhz: 20, signal_dbm: -69, own: true },
              ],
            }),
          }),
        }),
      ],
    });
    const heard = page.getByTestId('survey-result');
    await expect(heard).toContainText('3 networks decoded. Whatever cannot be decoded is not in this list.');
    await expect(heard).toContainText('The link was down for 47 s.');
    await expect(heard).toContainText(`Left out: ${radio.MAC_B}, the other end of this link itself.`);
    await expect(page.getByTestId('survey-unverified')).toContainText(
      'This read has not been checked against a real RouterOS device',
    );
    const rows = page.getByRole('table', { name: 'Networks this survey decoded' }).locator('tbody tr');
    // The strongest first, and none of them able to disturb the line it stands in.
    await expect(rows).toHaveCount(3);
    await expect(rows.nth(0)).toContainText('free\ufffdwifi');
    await expect(rows.nth(1)).toContainText('your own');
    await expect(page.getByTestId('device-card')).toContainText('There is nothing to undo');
    await expect(page.getByRole('button', { name: 'Roll back…' })).toHaveCount(0);
    expect(console.messages).toEqual([]);
  });

  test('a survey that decoded nothing does not call the air quiet', async ({ page }) => {
    await open(page, {
      changes: [
        radio.survey({
          state: 'applied',
          result: radio.resultOf({
            state: 'applied',
            steps: radio.steps(['survey', '6 s']),
            survey: radio.surveyResult({ networks: [], covered: { known: false, control_mhz: [] }, outage_s: undefined }),
          }),
        }),
      ],
    });
    const heard = page.getByTestId('survey-result');
    await expect(heard).toContainText('No network was decoded. That is not the same as quiet');
    await expect(heard).toContainText('what it did not hear rules none of them out');
    await expect(heard).toContainText('How long the link was down could not be measured.');
  });

  test('a test of the revert counts only the steps that run', async ({ page }) => {
    await open(page, { changes: [radio.drill(2)] });
    expect(await attributes(page.getByTestId('radio-step'), 'data-step')).toEqual([
      'before', 'arm-1', 'drill-1', 'arm-2', 'drill-2', 'after',
    ]);
    await expect(step(page, 'after')).toContainText('6');

    await open(page, { changes: [radio.drill(1)] });
    const left = step(page, 'arm-2');
    await expect(left).toHaveAttribute('data-left-out', 'true');
    await expect(left).toContainText('The second stage is not run here');
    await expect(left).toContainText('on a radar channel or on one whose status is not known');
    expect(await linesOf(left)).toEqual([]);
    await expect(step(page, 'after')).toContainText('4');
    await expect(step(page, 'after')).not.toContainText('5');
  });

  test('the removal of a revert is one line, sent at once, with no way back', async ({ page }) => {
    await open(page, {
      changes: [radio.guardRemove(), radio.prepare({ state: 'failed' })],
      guards: [radio.guardEntry()],
    });
    expect(await linesOf(step(page, 'guard_remove'))).toEqual([radio.disarmLine(radio.guardName(radio.PREPARE))]);
    await expect(page.getByTestId('device-card')).toContainText('Cannot be undone');
    // The entry it is about to close is this change's business, not one more to remove.
    await expect(page.getByTestId('armed-revert')).toHaveAttribute('data-standing', 'being removed');
    await expect(page.getByRole('button', { name: 'Remove the leftover revert…' })).toHaveCount(0);
  });
});

// ------------------------------------------------------------- what is signed

test.describe('approving a radio change', () => {
  test('takes the plan’s own hash and the device’s name, typed out', async ({ page }) => {
    const console = await open(page, { changes: [radio.retune()] });
    const bar = page.getByRole('region', { name: 'Approval' });
    await expect(bar).toContainText('Approving lets Nocturne move TOWER-A to 5805/40 at critical risk.');
    await expect(bar).toContainText('The link can be down for up to 870 s (14m 30s).');
    await expect(bar).toContainText('The plan lapses at 2026-11-15 09:00:00, 12 hours after it was worked out.');
    await expect(page.getByTestId('confirm-statement').getByRole('listitem')).toHaveText([
      'Never checked on a real device',
      'Devices behind this link',
    ]);

    const approve = page.getByRole('button', { name: 'Approve without applying' });
    await expect(approve).toBeDisabled();
    await typeName(page, 'TOWER-A').fill('TOWER-B');
    await expect(bar).toContainText('That is not TOWER-A.');
    await expect(approve).toBeDisabled();
    await typeName(page, 'TOWER-A').fill('TOWER-A');
    await approve.click();

    const plan = radio.retune().targets[0]?.plan;
    await expect.poll(() => callsTo(page, 'changes.approve')).toEqual([
      { id: radio.RETUNE, plan_hashes: [plan?.plan_hash], confirm: { 'TOWER-A': 'TOWER-A' } },
    ]);
    const apply = page.getByRole('region', { name: 'Apply', exact: true });
    await expect(apply).toContainText('Bound to this plan.');
    await expect(apply).toContainText('gives TOWER-B 180 s (3m) to follow');
    expect(await callsTo(page, 'changes.apply')).toEqual([]);

    await apply.getByRole('button', { name: 'Apply to 1 device' }).click();
    await expect(page.getByRole('region', { name: 'Applying' })).toBeVisible();
    expect(await callsTo(page, 'changes.apply')).toEqual([{ id: radio.RETUNE }]);
    expect(console.messages).toEqual([]);
  });

  test('of a move home names the armed revert it goes ahead of, among what the name confirms', async ({ page }) => {
    await open(page, {
      changes: [radio.moveHome(), radio.prepare({ state: 'failed' })],
      guards: [radio.guardEntry()],
    });
    await expect(page.getByRole('region', { name: 'Approval' })).toContainText(
      'Typing the name of TOWER-A confirms that you accept all of this:',
    );
    await expect(page.getByTestId('confirm-statement').getByRole('listitem')).toHaveText([
      'The link is down now, or may be by the time this is sent.',
      'Nocturne could not test the path, the signal or the list of TOWER-B before sending. The list the plan shows is the one last read, with its date.',
      'The revert on TOWER-B, armed at 2026-11-14 20:10:00 and due at 2026-11-14 20:18:30, may still run and put scan-list back to default,5745, which looks on 5755/40.',
      'If TOWER-B does not register on 5755/40, TOWER-A is left exactly as it was found.',
      'What else was found in this plan: “Never checked on a real device”.',
    ]);
    // It stands with the box it belongs to, above it.
    const statement = await page.getByTestId('confirm-statement').boundingBox();
    const box = await typeName(page, 'TOWER-A').boundingBox();
    expect(statement?.y ?? Infinity).toBeLessThan(box?.y ?? 0);
  });

  test('of a move home says that a revert which only removes itself changes nothing', async ({ page }) => {
    await open(page, {
      changes: [radio.moveHome()],
      guards: [radio.guardEntry({ restores: [], change_id: 'drill2drill2dril', name: radio.guardName('drill2drill2dril', 1) })],
    });
    await expect(page.getByTestId('confirm-statement')).toContainText('It changes nothing on the radio.');
  });

  test('of a move home does not claim that nothing is armed when the list cannot be read', async ({ page }) => {
    await open(page, {
      changes: [radio.moveHome()],
      failing: { 'changes.guards': { code: 'internal', message: 'the database is locked' } },
    });
    await expect(page.getByTestId('confirm-statement')).toContainText(
      'Whether a revert is still armed on TOWER-B could not be read here.',
    );
    await expect(page.getByTestId('ledger')).toContainText('the database is locked');
    await expect(page.getByTestId('ledger')).toContainText(
      'Whether a revert is armed on TOWER-A or on TOWER-B is not known until it is.',
    );
  });

  test('starts again when the plan is replaced while it is being read', async ({ page }) => {
    await open(page, { changes: [radio.retune()] });
    await typeName(page, 'TOWER-A').fill('TOWER-A');
    const approve = page.getByRole('button', { name: 'Approve without applying' });
    await expect(approve).toBeEnabled();

    const next = 'f'.repeat(64);
    await replaceChange(page, radio.retune({ plan: radio.planOf(radio.retunePlan(), { plan_hash: next }) }));

    await expect(page.getByTestId('plans-replaced')).toContainText('worked out again while this page was open');
    await expect(page.getByTestId('approve-blockers')).toHaveText(
      'Read the plan above again, then tick “I have reviewed the plans”.',
    );
    // The name was typed for what the old plan found.
    await expect(typeName(page, 'TOWER-A')).toHaveValue('');
    await expect(approve).toBeDisabled();

    await page.getByRole('checkbox', { name: 'I have reviewed the plans' }).check();
    await expect(approve).toBeDisabled();
    await typeName(page, 'TOWER-A').fill('TOWER-A');
    await approve.click();
    await expect.poll(async () => (await callsTo(page, 'changes.approve'))[0]?.plan_hashes).toEqual([next]);
  });

  test('is told when the plan is too old to be used, before anything is signed', async ({ page }) => {
    await open(page, {
      changes: [
        radio.retune({ plan: radio.planOf(radio.retunePlan(), { planned_at: radio.NOW - 13 * 60 * MINUTE }) }),
      ],
    });
    await expect(page.getByTestId('state-sentence')).toHaveText(
      'Nothing has been sent, and the plan has lapsed: plan it again before it is approved.',
    );
    const banner = page.getByTestId('lapsed');
    await expect(banner).toContainText('It was worked out at 2026-11-14 08:30:00 and counts for 12 hours');
    await expect(page.getByRole('region', { name: 'Approval' })).toContainText('Nocturne refuses a lapsed plan');
    await banner.getByRole('button', { name: 'Plan again' }).click();
    await expect(page.getByRole('region', { name: 'Planning' })).toBeVisible();
    expect(await callsTo(page, 'changes.plan')).toEqual([{ id: radio.RETUNE }]);
  });

  test('works from the keyboard alone', async ({ page }) => {
    await open(page, { changes: [radio.retune()] });
    // The card folds and opens, and says which it is.
    const heading = page.getByTestId('device-card').getByRole('button', { name: /TOWER-A/ }).first();
    await heading.focus();
    await page.keyboard.press('Enter');
    await expect(heading).toHaveAttribute('aria-expanded', 'false');
    await expect(page.getByTestId('radio-step')).toHaveCount(0);
    await page.keyboard.press('Enter');
    await expect(heading).toHaveAttribute('aria-expanded', 'true');

    await typeName(page, 'TOWER-A').focus();
    await page.keyboard.type('TOWER-A');
    await page.keyboard.press('Tab');
    await expect(page.getByRole('checkbox', { name: 'I have reviewed the plans' })).toBeFocused();
    await page.keyboard.press('Tab');
    await page.keyboard.type('window agreed');
    await page.keyboard.press('Tab');
    await expect(page.getByRole('button', { name: 'Approve without applying' })).toBeFocused();
    await page.keyboard.press('Enter');
    await expect.poll(async () => (await callsTo(page, 'changes.approve'))[0]?.note).toBe('window agreed');
  });
});

// ------------------------------------------------------- planning, and refusal

test.describe('planning a radio change', () => {
  test('that somebody else started is followed on the page, and can be stopped there', async ({ page }) => {
    const console = await open(page, {
      changes: [radio.retune({ plan: undefined, over: { job_id: 'job2job2job2job2' } })],
      jobs: [radio.planningJob()],
    });
    const banner = page.getByRole('region', { name: 'Planning' });
    await expect(banner).toContainText('Working out the plan');
    await expect(banner).toContainText('Nothing is changed.');
    await expect(page.getByRole('region', { name: 'Planning failed' })).toHaveCount(0);

    await banner.getByRole('button', { name: 'Cancel' }).click();
    await expect.poll(() => callsTo(page, 'jobs.cancel')).toEqual([{ id: 'job2job2job2job2' }]);
    await expect(banner).toHaveCount(0);
    expect(console.messages).toEqual([]);
  });

  test('that ends with a plan shows it without being opened again', async ({ page }) => {
    await open(page, {
      changes: [radio.retune({ plan: undefined, over: { job_id: 'job2job2job2job2' } })],
      jobs: [radio.planningJob()],
    });
    await expect(page.getByTestId('radio-step')).toHaveCount(0);
    await expect(page.getByTestId('device-card')).toContainText('not planned yet');

    await setJob(page, radio.planningJob({ state: 'succeeded', done: 1, finished_at: radio.NOW }));
    await replaceChange(page, radio.retune({ over: { job_id: 'job2job2job2job2' } }));
    await expect(page.getByRole('region', { name: 'Planning' })).toHaveCount(0);
    await expect(page.getByTestId('radio-step').first()).toBeVisible();
    // It is the first plan of this change, so nothing was replaced.
    await expect(page.getByTestId('plans-replaced')).toHaveCount(0);
  });

  test('that was refused leaves the planner’s reason on the page', async ({ page }) => {
    await open(page, {
      changes: [radio.retune({ plan: undefined, over: { job_id: 'job2job2job2job2' } })],
      jobs: [radio.refusedJob('an armed revert was left behind on TOWER-B: remove it first, with a change of its own.')],
    });
    await expect(page.getByTestId('plan-error')).toHaveText(
      'an armed revert was left behind on TOWER-B: remove it first, with a change of its own.',
    );
    // What it would do and how the device is reached are known without a plan.
    await expect(page.getByTestId('device-card')).toContainText('Moves wlan1 of TOWER-A to 5805/40 (control 5795).');
    await expect(page.getByTestId('reach')).toHaveText('The way is not known');
    await expect(page.getByRole('region', { name: 'Approval' })).toHaveCount(0);
    await expect(page.getByRole('button', { name: 'Plan', exact: true })).toBeEnabled();
  });

  test('says how old the way to the device is while it comes from stored reads', async ({ page }) => {
    await open(page, {
      changes: [radio.retune({ plan: undefined })],
      reach: { reach: 'direct', evidence: ['TOWER-A sends to 192.0.2.1 by ether1: a cable, by its kind.'], not_seen: [], as_of: radio.NOW - 40 * MINUTE },
    });
    await expect(page.getByTestId('reach')).toHaveText('Reached directly');
    await expect(page.getByTestId('device-card')).toContainText(
      'as of 2026-11-14 20:50:00 (40m ago), from stored reads; a plan reads again',
    );
    expect(await callsTo(page, 'changes.reach')).toEqual([{ device_id: radio.TOWER_A, interface: 'wlan1' }]);
  });

  test('gives no age to a way that rests on no read at all', async ({ page }) => {
    // The contract has a time there always; an engine that has read nothing yet has none to give.
    const reach = { ...radio.REACH_NOT_KNOWN, as_of: null as unknown as number };
    await open(page, { changes: [radio.retune({ plan: undefined })], reach });
    await expect(page.getByTestId('reach')).toHaveText('The way is not known');
    await expect(page.getByTestId('device-card')).not.toContainText('as of');
  });
});

// ------------------------------------------------------------- while it runs

test.describe('while a radio change is being applied', () => {
  const applying = (...entries: radio.StepEntry[]) => radio.underway(radio.retune(), ...entries);
  const banner = (page: Page) => page.getByRole('region', { name: 'Applying' });
  const before: radio.StepEntry[] = ['lock', 'hold', 'connect', 'ledger', 'reach', 'drift check', 'backup', 'arm', 'armed', 'set', 'reach_test'];

  test('the page shows the step it is at with its limit, and ticks none that nobody reported', async ({ page }) => {
    const console = await open(page, { ...applying(...before), guards: [own()] });
    const rows = page.getByTestId('apply-step');
    const status = () => attributes(rows, 'data-status');

    // The page is opened in the middle, so what came before is read and not remembered.
    await expect(banner(page)).toContainText('Now at “Peer registers”: in progress, up to 180 s (3m).');
    expect((await status()).filter((state) => state === 'done')).toHaveLength(before.length);
    expect((await status())[before.length]).toBe('running');
    await expect(rows.nth(before.length)).toContainText('Peer registers');
    await expect(rows.last()).toContainText('waiting');

    await report(page, applying(...before, ['follow', 'TOWER-B registered after 41 s']));
    await expect(rows.nth(before.length)).toHaveAttribute('data-status', 'done');
    await expect(rows.nth(before.length)).toContainText('TOWER-B registered after 41 s');
    await expect(rows.nth(before.length + 1)).toHaveAttribute('data-status', 'running');
    await expect(rows.nth(before.length + 1)).toContainText('Far end answers');
    // What was sent is on record when the device has ended, and not before: a page that said "nothing" would be wrong.
    await expect(page.getByTestId('device-card')).toContainText(
      'Each line, and what the device answered, is on record here once the change has ended.',
    );
    expect(console.messages).toEqual([]);
  });

  test('that cannot have been sent anything yet shows no step, and says why', async ({ page }) => {
    const { changes } = applying('lock', 'hold');
    await open(page, { changes, guards: [] });
    await expect(page.getByTestId('apply-step')).toHaveCount(0);
    await expect(page.getByTestId('device-card')).toContainText('Which steps have been done could not be read.');
  });

  test('says that it cannot tell how far it is, instead of naming the first step', async ({ page }) => {
    const { changes } = applying(...before);
    await open(page, { changes, guards: [own()] });
    await expect(banner(page)).toContainText(
      'How far it is could not be read: there is no job `apply2apply2appl`',
    );
    await expect(page.getByTestId('state-sentence')).toHaveText('Being applied now.');
    // What the change holds from before the device was changed is shown, and called no more than that.
    const held = before.slice(0, before.indexOf('arm'));
    expect(await attributes(page.getByTestId('apply-step'), 'data-status')).toEqual(held.map(() => 'done'));
    const card = page.getByTestId('device-card');
    await expect(card).toContainText('What has been done after these steps could not be read.');
    await expect(card.getByText('Not known', { exact: true })).toBeVisible();
    await expect(card.getByText('Waiting', { exact: true })).toHaveCount(0);
    await expect(page.getByTestId('armed-revert')).toHaveAttribute('data-standing', 'at work');
  });

  test('that Nocturne was closed in the middle of is not said to be running, nor to have ended', async ({ page }) => {
    const { changes, jobs: [job] } = applying(...before);
    // What a restart leaves of the job (`crates/nocturne-app/src/jobs.rs`): its beginning, and why it ended.
    const left = { ...job, state: 'failed' as const, error: 'Nocturne was closed while this was running', log: [] };
    await open(page, { changes, jobs: [left], guards: [own()] });
    await expect(page.getByTestId('state-sentence')).toHaveText(
      'It was stopped in the middle, and what became of it is not known yet.',
    );
    await expect(page.getByRole('region', { name: 'Interrupted' })).toContainText(
      'Nocturne was closed while this was running. When Nocturne starts, it reads TOWER-A and TOWER-B again, waits until a dead-man that is still armed has run, and records here how the change ended.',
    );
    await expect(banner(page)).toHaveCount(0);
    const held = before.slice(0, before.indexOf('arm'));
    expect(await attributes(page.getByTestId('apply-step'), 'data-status')).toEqual(held.map(() => 'done'));
    const card = page.getByTestId('device-card');
    await expect(card).toContainText('What was done after these steps, before it stopped, is not on record.');
    for (const word of ['Applying', 'Waiting']) await expect(page.getByText(word, { exact: true })).toHaveCount(0);
    // Nobody is driving it, so there is nobody to stop.
    await expect(page.getByRole('button', { name: 'Stop', exact: true })).toHaveCount(0);
    await expect(page.getByTestId('armed-revert')).toContainText('It would put frequency back to 5745.');

    // One that broke off while Nocturne went on running has its steps still, and no next one.
    await open(page, {
      changes,
      jobs: [{ ...job, state: 'failed', error: 'the operation stopped unexpectedly (internal error)' }],
      guards: [own()],
    });
    await expect(page.getByRole('region', { name: 'Interrupted' })).toContainText('The operation stopped unexpectedly');
    expect(await attributes(page.getByTestId('apply-step'), 'data-status')).toEqual(before.map(() => 'done'));
  });

  test('that an ordinary close of Nocturne left behind is not said to be running either', async ({ page }) => {
    // Closing cancels every job, and a radio change stays `applying` for the next start ("Shutdown").
    const { changes, jobs: [job] } = applying(...before);
    await open(page, { changes, jobs: [{ ...job, state: 'cancelled' }], guards: [own()] });
    await expect(page.getByRole('region', { name: 'Interrupted' })).toContainText(
      'The job that was applying it ended before it was done. When Nocturne starts, it reads TOWER-A and TOWER-B again',
    );
    await expect(banner(page)).toHaveCount(0);
    expect(await attributes(page.getByTestId('apply-step'), 'data-status')).toEqual(before.map(() => 'done'));
    await expect(page.getByRole('button', { name: 'Stop', exact: true })).toHaveCount(0);
  });

  test('that nobody drives any more is called so as soon as the change can be read again', async ({ page }) => {
    const { changes, jobs: [job] } = applying(...before);
    await open(page, { changes, jobs: [job], guards: [own()] });
    await expect(banner(page)).toContainText('Now at “Peer registers”');
    // Its job ends, and the one time that the change is then read the store does not answer.
    await setFailing(page, 'changes.get', { code: 'internal', message: 'the database is locked' });
    await setJob(page, { ...job, state: 'cancelled' });
    await expect(page.getByText('the database is locked')).toBeVisible();
    await setFailing(page, 'changes.get');
    // Nobody presses anything.
    await expect(page.getByRole('region', { name: 'Interrupted' })).toBeVisible();
    await expect(banner(page)).toHaveCount(0);
  });

  test('its own dead-man is at work, and nobody is asked to remove it', async ({ page }) => {
    await open(page, { ...applying('backup', 'arm', 'armed', 'set'), guards: [own()] });
    await expect(page.getByTestId('armed-revert')).toHaveAttribute('data-standing', 'at work');
    await expect(page.getByTestId('armed-revert')).toContainText('It would put frequency back to 5745.');
    await expect(page.getByRole('button', { name: 'Remove the leftover revert…' })).toHaveCount(0);
  });

  test('stopping it says what Nocturne does instead of stopping where it is', async ({ page }) => {
    await open(page, applying('backup', 'arm', 'armed', 'set'));
    // It is offered twice: at the top of the page, and beside the progress.
    const stop = page.getByRole('button', { name: 'Stop', exact: true });
    await expect(stop).toHaveCount(2);
    for (const place of [0, 1]) {
      await stop.nth(place).click();
      await expect(question(page)).toContainText('Stop applying this change?');
      await expect(question(page)).toContainText(
        'it sets 5755/40 again and waits for the link to come home, for up to 360 s (6m)',
      );
      await question(page).getByRole('button', { name: 'Keep going' }).click();
      await expect(question(page)).toHaveCount(0);
    }
    expect(await callsTo(page, 'changes.cancel')).toEqual([]);

    await stop.first().click();
    await question(page).getByRole('button', { name: 'Stop', exact: true }).click();
    await expect.poll(() => callsTo(page, 'changes.cancel')).toEqual([{ id: radio.RETUNE }]);
  });
});

// ------------------------------------------------------------- how it ended

test.describe('how a radio change ended', () => {
  test('a verified move offers the way back, as a change of its own', async ({ page }) => {
    const console = await open(page, { changes: [applied()], guards: [own({ open: false })] });
    await expect(page.getByTestId('state-sentence')).toHaveText(
      'Done: the link was verified on 5805/40, and the dead-man was removed.',
    );
    await expect(page.getByTestId('ledger')).toContainText(
      'No revert of Nocturne’s is armed on TOWER-A or on TOWER-B, by its own record. 1 earlier one was read as gone.',
    );

    await page.getByRole('button', { name: 'Roll back…' }).click();
    await expect(question(page)).toContainText('Plan the way back for TOWER-A?');
    await expect(question(page)).toContainText('a move of TOWER-A back to 5755/40, the channel this change left');
    await question(page).getByRole('button', { name: 'Plan the undo' }).click();

    // It opens the new change, whose planning the engine has started already.
    await expect(page).toHaveURL(/#\/changes\/undo2undo2undo2u$/);
    await expect(page.getByRole('region', { name: 'Planning' })).toContainText('Working out the plan');
    await expect(page.getByTestId('undoes')).toBeVisible();
    expect(await callsTo(page, 'changes.rollback')).toEqual([{ id: radio.RETUNE }]);
    expect(await callsTo(page, 'changes.apply')).toEqual([]);
    expect(console.messages).toEqual([]);
  });

  test('no way back is offered to a radar channel, or for a list that was added to', async ({ page }) => {
    const radar = radio.hit('radio_return_through_radar', '5755/40', 'The way back may be deaf for a minute or more.');
    await open(page, { changes: [applied(radio.planOf(radio.retunePlan(), { protected_hits: [radar] }))] });
    await expect(page.getByTestId('state-sentence')).toContainText('Done');
    await expect(page.getByRole('button', { name: 'Roll back…' })).toHaveCount(0);
    await expect(page.getByTestId('device-card')).toContainText(
      'Nocturne does not move this link back: the channel it left is a radar channel',
    );

    await open(page, {
      changes: [radio.prepare({ state: 'applied', result: radio.resultOf({ state: 'applied', steps: radio.steps('backup', 'set', 'follow') }) })],
    });
    await expect(page.getByTestId('state-sentence')).toHaveText('Done: the list reads back as planned.');
    await expect(page.getByRole('button', { name: 'Roll back…' })).toHaveCount(0);
    await expect(page.getByTestId('device-card')).toContainText('Nocturne does not take entries out of a slave’s list');
  });

  test('a link that did not come back is said to be one, with every check as it came out', async ({ page }) => {
    await open(page, { changes: [lost()], guards: [own()] });
    await expect(page.getByTestId('state-sentence')).toHaveText(
      'It did not end as planned, and something may be left for a person to do. Read below how it ended.',
    );
    await expect(page.getByTestId('target-error')).toContainText('the link did not come back');

    // The engine marked the signal as one it could not read, with `ok` still true.
    const checks = page.getByTestId('verify-check');
    expect(await attributes(checks, 'data-state')).toEqual(['failed', 'not run']);
    await expect(checks.nth(1)).toContainText('not run');
    await expect(checks.nth(1)).not.toContainText('passed');
    await expect(page.getByTestId('checks-not-run')).toContainText('neither a pass nor a failure');
  });

  test('is said in passing in the words of a radio, where the device put itself back', async ({ page }) => {
    const change = radio.retune({ state: 'approved' });
    await open(page, { changes: [change] });
    await page.getByRole('button', { name: /^Apply/ }).first().click();
    await expect(page.getByRole('region', { name: 'Applying' })).toBeVisible();
    const back = radio.resultOf({ state: 'guard_fired', error: 'TOWER-B did not register in time', steps: radio.steps('arm', 'set') });
    await replaceChange(page, radio.retune({ state: 'rolled_back', result: back }));
    await setJob(page, radio.planningJob({ id: 'job1', kind: 'changes.apply', state: 'succeeded' }));
    await expect(toasts(page)).toContainText('Put back: TOWER-A is on 5755/40 again.');
    await expect(toasts(page)).not.toContainText('0 devices');
  });

  test('a change that stopped before anything was sent says so, and is planned again from there', async ({ page }) => {
    await open(page, {
      changes: [
        radio.retune({
          state: 'failed',
          result: radio.resultOf({
            state: 'failed',
            error: 'the channel of TOWER-A is not the one this was planned on',
            steps: radio.steps('lock', 'hold', 'connect', 'ledger', ['reach', 'TOWER-A is on 5785, planned on 5745', false]),
          }),
        }),
      ],
    });
    const banner = page.getByTestId('stopped');
    await expect(banner).toContainText('It stopped at “Read again”, before anything was sent');
    await expect(banner).toContainText('TOWER-A is on 5785, planned on 5745');
    await expect(page.getByTestId('device-card')).toContainText('Nothing was sent.');
    await banner.getByRole('button', { name: 'Plan again' }).click();
    await expect.poll(() => callsTo(page, 'changes.plan')).toEqual([{ id: radio.RETUNE }]);
  });

  test('one that Nocturne was closed in the middle of is not said to have sent nothing', async ({ page }) => {
    // As the engine closes it at its next start (`db::interrupted`): the steps
    // from before the device was changed, and one that stands for the rest.
    const error = 'Nocturne was closed during the apply, while it was working on `TOWER-A`: check it';
    const unknown: radio.StepEntry = ['apply', 'nothing was written down after this began', false];
    const result = radio.resultOf({ state: 'failed', error, steps: radio.steps('lock', 'connect', 'backup', unknown) });
    await open(page, { changes: [radio.retune({ state: 'failed', result })], guards: [own()] });
    await expect(page.getByTestId('state-sentence')).toContainText('something may be left for a person to do');
    await expect(page.getByTestId('stopped')).toHaveCount(0);
    await expect(page.getByTestId('device-card')).not.toContainText('Nothing was sent');
    await expect(page.getByTestId('device-card')).toContainText(error);

    // Closed before it had come to the device: that one was not touched, and says so.
    const spared = radio.resultOf({ state: 'skipped', error: 'Nocturne was closed during the apply, before anything was sent' });
    await open(page, { changes: [radio.retune({ state: 'failed', result: spared })], guards: [] });
    await expect(page.getByTestId('state-sentence')).toHaveText('It was stopped before anything was sent. Read below why.');
  });

  test('a record without a step is not read as one of nothing having been sent', async ({ page }) => {
    // What a start of Nocturne makes today of a change it was closed in the middle of (`db::recover_interrupted`).
    const error = 'Nocturne was closed during the apply — check these devices: TOWER-A';
    await open(page, {
      changes: [radio.retune({ state: 'failed', result: radio.resultOf({ state: 'failed', error }) })],
      guards: [own()],
    });
    await expect(page.getByTestId('state-sentence')).toHaveText(
      'It failed, and there is no record of what was sent. Read TOWER-A before anything else is done.',
    );
    const card = page.getByTestId('device-card');
    await expect(card).toContainText(error);
    await expect(card).toContainText('whether anything was sent is not known');
    await expect(card).not.toContainText('Nothing was sent');
    await expect(page.getByTestId('stopped')).toHaveCount(0);
    await expect(page.getByTestId('armed-revert')).toHaveAttribute('data-standing', 'left behind');
  });
});

// ------------------------------------------------------- the armed reverts

test.describe('a revert that was left armed', () => {
  const leftBehind = { changes: [lost()], guards: [own()] };

  test('is shown on the plan of its device, and removed by a change of its own', async ({ page }) => {
    const console = await open(page, leftBehind);
    const entry = page.getByTestId('armed-revert');
    await expect(entry).toHaveAttribute('data-standing', 'left behind');
    await expect(entry).toContainText(radio.guardName(radio.RETUNE));
    await expect(entry).toContainText('Armed at 2026-11-14 21:10:23 by this change, due at 2026-11-14 21:18:53.');

    await entry.getByRole('button', { name: 'Remove the leftover revert…' }).click();
    await expect(question(page)).toContainText('Plan the removal of this revert from TOWER-A?');
    await expect(question(page)).toContainText('It would put frequency back to 5745. Removing it is one line');
    await expect(question(page)).toContainText('nothing is sent until it is approved and applied');
    await question(page).getByRole('button', { name: 'Plan the removal' }).click();

    await expect(page).toHaveURL(/#\/changes\/created2created2$/);
    await expect(page.getByRole('region', { name: 'Planning' })).toContainText(
      'to see whether the revert is still armed there',
    );
    expect(await callsTo(page, 'changes.create')).toEqual([
      {
        title: 'Remove the leftover revert on TOWER-A',
        targets: [
          { device_id: radio.TOWER_A, intent: { type: 'radio_guard_remove', name: radio.guardName(radio.RETUNE) } },
        ],
        plan: true,
      },
    ]);
    expect(await callsTo(page, 'changes.apply')).toEqual([]);
    expect(console.messages).toEqual([]);
  });

  test('is gone once a read of its device shows it gone', async ({ page }) => {
    await open(page, { ...leftBehind, check: 'gone' });
    await page.getByRole('button', { name: 'Read again: TOWER-A' }).click();
    await expect(page.getByTestId('armed-revert')).toHaveCount(0);
    await expect(page.getByTestId('ledger')).toContainText('No revert of Nocturne’s is armed on TOWER-A');
    expect(await callsTo(page, 'changes.guards.check')).toEqual([{ device_id: radio.TOWER_A }]);
  });

  test('stays when the read shows it there, or when the device does not answer', async ({ page }) => {
    await open(page, { ...leftBehind, check: 'still there' });
    await page.getByRole('button', { name: 'Read again: TOWER-A' }).click();
    await expect(page.getByRole('region', { name: 'Reverts armed on TOWER-A' })).toContainText(
      'TOWER-A was read: the revert is still there.',
    );
    await expect(page.getByTestId('armed-revert')).toBeVisible();

    await open(page, { ...leftBehind, check: 'no answer' });
    await page.getByRole('button', { name: 'Read again: TOWER-A' }).click();
    await expect(page.getByRole('region', { name: 'Reverts armed on TOWER-A' })).toContainText(
      'TOWER-A could not be read: no answer within 10 s. Whether the revert is still there is not known.',
    );
    await expect(page.getByTestId('armed-revert')).toBeVisible();
  });

  test('is not said to be there, nor to be gone, when the list cannot be read again', async ({ page }) => {
    await open(page, { ...leftBehind, check: 'gone' });
    await expect(page.getByTestId('armed-revert')).toBeVisible();
    await setFailing(page, 'changes.guards', { code: 'internal', message: 'the store is busy' });
    await page.getByRole('button', { name: 'Read again: TOWER-A' }).click();
    await expect(page.getByTestId('ledger-old')).toContainText('The list of armed reverts could not be read again');
    await expect(page.getByTestId('ledger-old')).toContainText('the store is busy');
    const end = page.getByRole('region', { name: 'Reverts armed on TOWER-A' });
    await expect(end).toContainText('TOWER-A was read, but the list could not be');
    await expect(end).not.toContainText('the revert is still there.');

    await setFailing(page, 'changes.guards');
    await page.getByTestId('ledger-old').getByRole('button').click();
    await expect(page.getByTestId('ledger-old')).toHaveCount(0);
    await expect(page.getByTestId('ledger')).toContainText('No revert of Nocturne’s is armed on TOWER-A');
  });

  test('is not denied by an engine that keeps no list of them', async ({ page }) => {
    await open(page, { changes: [radio.retune()], absent: ['changes.guards'] });
    await expect(page.getByTestId('ledger')).toHaveText(
      'This engine keeps no list of the reverts it arms, so whether one was left on TOWER-A or on TOWER-B cannot be told here.',
    );
  });

  test('on a device that has left the inventory names it by its radio, and says what to do', async ({ page }) => {
    await open(page, {
      changes: [radio.moveHome(), radio.prepare({ state: 'failed' })],
      devices: [radio.device(radio.TOWER_A, 'TOWER-A')],
      guards: [radio.guardEntry()],
    });
    const end = page.getByRole('region', { name: `Reverts armed on the radio ${radio.MAC_B}` });
    await expect(end).toContainText('is not in the inventory any more. Add it again to read it');
    await expect(end.getByRole('button')).toHaveCount(0);
  });

  test('stands above the list of changes, but not while its change is at work', async ({ page }) => {
    const console = await open(page, { changes: [lost()], guards: [own()] }, { list: true });
    const notice = page.getByTestId('leftover-notice');
    await expect(notice).toContainText('A revert was left armed on a radio');
    await expect(notice.getByTestId('leftover')).toContainText(
      'TOWER-A, due at 2026-11-14 21:18:53: it would put frequency back to 5745.',
    );
    await notice.getByRole('link', { name: 'Open the change that armed it' }).click();
    await expect(page).toHaveURL(new RegExp(`#/changes/${radio.RETUNE}$`));
    expect(console.messages).toEqual([]);

    const applying = radio.retune({ state: 'applying', result: radio.resultOf({ steps: radio.steps('arm', 'armed') }) });
    await open(page, { changes: [applying], guards: [own()] }, { list: true });
    await expect(page.getByRole('table', { name: 'Changes' }).locator('tbody tr')).toHaveCount(1);
    await expect.poll(async () => (await callsTo(page, 'changes.list')).some((call) => call.state === 'applying')).toBe(true);
    await expect(page.getByTestId('leftover-notice')).toHaveCount(0);

    // Its change ends without it having been read as gone: now it is one.
    await replaceChange(page, lost());
    await expect(page.getByTestId('leftover-notice')).toBeVisible();
    // …and a read closes it again.
    await setGuards(page, [own({ open: false })]);
    await replaceChange(page, lost());
    await expect(page.getByTestId('leftover-notice')).toHaveCount(0);
  });

  test('is neither claimed nor denied above the list when that could not be read', async ({ page }) => {
    const locked = { code: 'internal', message: 'the database is locked' };
    const notice = page.getByTestId('leftover-notice');
    await open(page, { changes: [lost()], guards: [own()], failing: { 'changes.guards': locked } }, { list: true });
    await expect(notice).toContainText('Whether a revert was left armed on a radio is not known');
    await expect(notice).toContainText('The list of armed reverts could not be read: the database is locked.');

    // One is armed, and whether its change is still at work is what could not be read.
    await open(page, { changes: [lost()], guards: [own()], failing: { 'changes.list': locked } }, { list: true });
    await expect(notice).toContainText('Which changes are being applied could not be read: the database is locked.');
    await expect(page.getByTestId('leftover')).toHaveCount(0);
  });

  test('is not shown as today’s above the list once that list cannot be read again', async ({ page }) => {
    const locked = { code: 'internal', message: 'the database is locked' };
    const notice = page.getByTestId('leftover-notice');
    await open(page, { changes: [lost()], guards: [own()] }, { list: true });
    await expect(notice).toContainText('A revert was left armed on a radio');
    await expect(notice).not.toContainText('could not be read again');
    await setFailing(page, 'changes.guards', locked);
    await replaceChange(page, lost());
    await expect(notice).toContainText(
      'The list of armed reverts could not be read again, so this may be over by now: the database is locked.',
    );
    await expect(notice.getByTestId('leftover')).toHaveCount(1);

    // An old answer that held none is no proof that there is none.
    await open(page, { changes: [lost()], guards: [] }, { list: true });
    await expect(page.getByRole('table', { name: 'Changes' }).locator('tbody tr')).toHaveCount(1);
    await expect(notice).toHaveCount(0);
    await setFailing(page, 'changes.guards', locked);
    await replaceChange(page, lost());
    await expect(notice).toContainText('Whether a revert was left armed on a radio is not known');
  });
});

// ------------------------------------------------- everything else on the page

test.describe('the page around it', () => {
  test('keeps its own card and words for a change of configuration lines', async ({ page }) => {
    const plan = radio.planOf(radio.retunePlan(), { commands: ['interface ether3', 'comment uplink'], protected_hits: [] });
    const lines = radio.changeOf({
      id: 'lines2lines2line',
      title: 'Name the uplink',
      intent: { type: 'lines', lines: ['interface ether3', 'comment uplink'] } as never,
      plan: { ...plan, radio: undefined },
      over: { origin: 'user', options: {} },
    });
    const console = await open(page, { changes: [lines] });
    await expect(page.getByTestId('device-card')).not.toHaveAttribute('data-kind', 'radio');
    await expect(page.getByRole('region', { name: 'Approval' })).toContainText('Approving sends 2 commands to 1 device');
    // Nothing of the radio feature is asked for it.
    for (const method of ['changes.guards', 'changes.proofs', 'changes.reach']) {
      expect(await callsTo(page, method), method).toEqual([]);
    }
    expect(console.messages).toEqual([]);
  });

  test('does not say that an ordinary change failed, where the change is read more slowly than its job', async ({ page }) => {
    const plan = { ...radio.planOf(radio.retunePlan(), { commands: ['comment uplink'], protected_hits: [] }), radio: undefined };
    const lines = (state: ChangeView['state'], result?: ChangeView['targets'][number]['result']) =>
      radio.changeOf({
        id: 'lines2lines2line',
        title: 'Name the uplink',
        intent: { type: 'lines', lines: ['comment uplink'] } as never,
        plan,
        state,
        result,
        over: { origin: 'user', options: {} },
      });
    await open(page, { changes: [lines('approved')], slow: { 'changes.get': 400 } });
    await page.getByRole('button', { name: /^Apply/ }).first().click();
    await expect(page.getByRole('region', { name: 'Applying' })).toBeVisible();
    // The engine marks the change and then ends the job. The page asks for both at once, and hears of the job first.
    await replaceChange(page, lines('applied', radio.resultOf({ state: 'applied', steps: radio.steps('apply', 'verify') })));
    await setJob(page, radio.planningJob({ id: 'job1', kind: 'changes.apply', state: 'succeeded' }));
    await expect(toasts(page)).toContainText('Applied and verified on 1 device');
    await expect(toasts(page)).not.toContainText('The change did not finish');
  });

  test('that is stopped while it is planned has no plan afterwards, and nobody is told that it failed', async ({
    page,
  }) => {
    await open(page, { changes: [radio.retune()] });
    await page.getByRole('button', { name: 'Plan again' }).first().click();
    const planning = page.getByRole('region', { name: 'Planning', exact: true });
    await planning.getByRole('button', { name: 'Cancel' }).click();
    await expect(toasts(page)).toContainText('Planning was stopped');
    await expect(toasts(page)).toContainText('1 device has no plan now.');
    await expect(toasts(page)).not.toContainText('could not be planned');
    await expect(page.getByTestId('state-sentence')).toContainText('Nothing has been worked out yet.');
    await expect(page.getByRole('region', { name: 'Planning failed' })).toHaveCount(0);
  });

  test('does not say what an ordinary change is at either, where its job cannot tell', async ({ page }) => {
    const plan = radio.planOf(radio.retunePlan(), { commands: ['interface ether3', 'comment uplink'], protected_hits: [] });
    const lines = radio.changeOf({
      id: 'lines2lines2line',
      title: 'Name the uplink',
      intent: { type: 'lines', lines: ['interface ether3', 'comment uplink'] } as never,
      plan: { ...plan, radio: undefined },
      over: { origin: 'user', options: {} },
    });
    const { changes, jobs } = radio.underway(lines, 'connect', 'drift check', 'snapshot', 'backup', 'apply');
    // The steps the engine wrote down just before it changed the device.
    changes[0].targets[0]!.result = radio.resultOf({ steps: radio.steps('connect', 'drift check', 'snapshot', 'backup') });
    const status = () => attributes(page.getByTestId('apply-step'), 'data-status');

    await open(page, { changes, jobs });
    await expect.poll(status).toEqual([...Array<string>(5).fill('done'), 'running', 'waiting', 'waiting']);
    await expect(page.getByTestId('steps-missing')).toHaveCount(0);

    await open(page, { changes });
    await expect(page.getByTestId('steps-missing')).toHaveText('What has been done after these steps could not be read.');
    expect(await status()).toEqual(Array<string>(4).fill('done'));

    // Another device's lines pushed this one's out of the middle of the log.
    const others = Array.from({ length: 6 }, () => ({ ts: 1, level: 'info', message: 'SW9: connect — ok', device_id: 'sw9' }));
    const [job] = jobs;
    await open(page, { changes, jobs: [{ ...job, log: [...job.log, ...others], log_dropped: 12 }] });
    await expect(page.getByTestId('steps-missing')).toHaveText('What has been done after these steps could not be read.');
    expect(await status()).toEqual(Array<string>(5).fill('done'));
  });

  test('reads the same whether the engine writes null for what it has nothing for or leaves it out', async ({
    context,
  }) => {
    test.setTimeout(150_000);
    const heard = (over: Partial<Survey>) =>
      radio.survey({
        state: 'applied',
        result: radio.resultOf({ state: 'applied', steps: radio.steps(['survey', '6 s']), survey: radio.surveyResult(over) }),
      });
    const tested = radio.drill(2, {
      state: 'applied',
      result: radio.resultOf({ state: 'applied', steps: radio.steps('arm', 'armed', 'drill', 'arm', 'armed', 'drill') }),
    });
    // Before a plan, each kind of plan, one that is running, and what each kind
    // leaves behind. One world holds them all, so each has an id and a title.
    const changes = [
      radio.retune({ plan: undefined }),
      radio.retune(),
      radio.masterOnly(),
      radio.moveHome(),
      radio.prepare(),
      radio.prepareNothing(),
      radio.survey(),
      radio.drill(1),
      radio.guardRemove(),
      radio.prepareNothing({
        state: 'applying',
        result: radio.resultOf({ state: 'applying', steps: radio.steps('connect') }),
      }),
      applied(),
      lost(),
      heard({ outage_s: undefined, networks: [{ address: '02:00:5E:20:00:01', control_mhz: 5765, own: false }] }),
      heard({ measures: 'usage', networks: [], rows: [{ control_mhz: 5745, busy_pct: 12 }, { control_mhz: 5765 }] }),
    ].map((change, index): ChangeView => ({ ...change, id: `kind${index}`, title: `${index}. ${change.title}` }));
    const world: World = {
      changes: [...changes, tested],
      guards: [own(), radio.guardEntry()],
      proofs: [radio.guardProof({ measured: {} })],
    };

    const read = async (page: Page, leavesOut: boolean) => {
      const texts = new Map<string, string>();
      const console = await open(page, { ...world, leavesOut });
      for (const change of world.changes) {
        await goTo(page, `/changes/${change.id}`);
        await expect(page.getByRole('heading', { name: change.title })).toBeVisible();
        await expect(page.getByTestId('reach')).toBeVisible();
        const armed = page.getByTestId('armed-revert');
        await expect(armed.first()).toBeVisible();
        await expect(armed.and(page.locator('[data-standing="loading"]'))).toHaveCount(0);
        await settle(page);
        texts.set(change.title, await page.locator('main').innerText());
      }
      expect(console.messages).toEqual([]);
      return texts;
    };
    const [written, left] = await Promise.all([
      read(await context.newPage(), false),
      read(await context.newPage(), true),
    ]);
    expect([...written.keys()]).toHaveLength(world.changes.length);
    for (const [title, text] of written) {
      expect(text, title).toBe(left.get(title));
      expect(text, title).not.toMatch(/\b(null|undefined|NaN|1970)\b/);
    }
  });

  test('never runs out of its window, whatever the names and however narrow it is', async ({ page }) => {
    test.setTimeout(150_000);
    const long = (end: string) => `TOWER-${end}.north-ridge.backhaul.example.net-rack-04-mast-2-sector-west`;
    const heard = radio.survey({
      state: 'applied',
      result: radio.resultOf({
        state: 'applied',
        steps: radio.steps(['survey', '6 s']),
        survey: radio.surveyResult({
          networks: [
            { address: '02:00:5E:20:00:01', ssid: 'a-name-of-thirty-two-characters!', name: long('C'), control_mhz: 5765, width_mhz: 20, signal_dbm: -74, own: true },
          ],
        }),
      }),
    });
    // One to be signed, with its statement, one that ended with things left to
    // do, one with a table in it, and the one with the most lines to send.
    for (const change of [radio.moveHome(), lost(), heard, radio.drill(2)]) {
      const world: World = {
        changes: [change, radio.prepare({ state: 'failed' })],
        devices: [radio.device(radio.TOWER_A, long('A')), radio.device(radio.TOWER_B, long('B'))],
        guards: [own(), radio.guardEntry()],
      };
      for (const [width, dock] of [[1024, true], [760, false]] as const) {
        const where = `“${change.title}”, ${change.state}, at ${width} px`;
        await page.setViewportSize({ width, height: 800 });
        await open(page, world, { dock });
        await expect(page.getByTestId('radio-step').first()).toBeVisible();
        await expect(page.getByTestId('armed-revert')).toHaveCount(2);
        expect(await cutOff(page.locator('main > div')), where).toEqual([]);
      }
    }

    await open(
      page,
      { changes: [lost()], guards: [own()], devices: [radio.device(radio.TOWER_A, long('A'))] },
      { list: true },
    );
    await expect(page.getByTestId('leftover')).toContainText(long('A'));
    expect(await cutOff(page.getByTestId('leftover-notice')), 'above the list').toEqual([]);
  });

  test('stays usable with a thousand networks in one survey', async ({ page }) => {
    await open(page, {
      changes: [
        radio.survey({
          state: 'applied',
          result: radio.resultOf({
            state: 'applied',
            steps: radio.steps(['survey', '6 s']),
            survey: radio.surveyResult({
              networks: Array.from({ length: 1000 }, (_, index) => ({
                address: `02:00:5E:30:${(index >> 8).toString(16).padStart(2, '0')}:${(index & 255).toString(16).padStart(2, '0')}`,
                ssid: `network ${index}`,
                control_mhz: 5180 + (index % 40) * 20,
                width_mhz: 20,
                signal_dbm: -50 - (index % 45),
                own: false,
              })),
            }),
          }),
        }),
      ],
    });
    await expect(page.getByTestId('survey-result')).toContainText(/1\s000 networks decoded\./);
    // Only what is in view is drawn.
    const drawn = await page.getByRole('table', { name: 'Networks this survey decoded' }).locator('tbody tr').count();
    expect(drawn).toBeGreaterThan(5);
    expect(drawn).toBeLessThan(200);
  });
});
