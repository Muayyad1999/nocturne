/**
 * The radio links of Monitoring, in a browser, in front of the contract alone
 * (`support/radio.ts`): the feature behind them is built at the same time.
 *
 * What is said in every state is tested beside the screens, without a browser
 * (`src/pages/monitoring/radio/*.test.tsx`). Here is what only a browser
 * shows: the address and the way back, the keyboard and the focus, events
 * over a socket, a narrow window, and a thousand rows. That a real engine
 * answers in these shapes is for the end-to-end test that follows it.
 */

import { expect as playwrightExpect, test, type Page } from '@playwright/test';
import { goTo, openApp, watchConsole } from './support/app';
import { evaluation, link, manyLinks, RADIO_METHODS, RadioWorld } from './support/radio';

// Every worker loads the app from the dev server, which compiles it on the way.
test.describe.configure({ timeout: 120_000 });
// Hours are read off the screen here, and they are the hours of the browser's place.
test.use({ timezoneId: 'UTC' });
const expect = playwrightExpect.configure({ timeout: 20_000 });

let world: RadioWorld;
let complaints: ReturnType<typeof watchConsole>;

test.beforeEach(({ page }) => {
  world = new RadioWorld();
  complaints = watchConsole(page);
});
test.afterEach(() => {
  expect(complaints.messages).toEqual([]);
});

async function open(page: Page, route: string): Promise<void> {
  await openApp(page, route, { backend: await world.serve(page) });
}

/** The address inside the app. */
const route = (page: Page) => new URL(page.url()).hash.slice(1);

/**
 * How far the content of the page goes beyond it, and how wide the whole
 * window is, in pixels. The page scrolls in an element of its own inside
 * `main`, which therefore never grows itself.
 */
const widths = (page: Page) =>
  page.evaluate(() => {
    const scroller = document.querySelector('main > *');
    if (!scroller) throw new Error('there is no page');
    return { beyond: scroller.scrollWidth - scroller.clientWidth, window: document.documentElement.scrollWidth };
  });

const link0 = (page: Page) => page.getByRole('link', { name: 'TOWER-A – TOWER-B' });

test('a build without radio links offers no tab, and says so at the address of one', async ({ page }) => {
  for (const method of RADIO_METHODS) world.methods.delete(method);
  await open(page, '/monitoring');
  await expect(page.getByRole('tab', { name: 'Alerts' })).toBeVisible();
  await expect(page.getByRole('tab', { name: 'Radio links' })).toHaveCount(0);

  await goTo(page, '/monitoring/radio?link=rl-tower');
  await expect(page.getByText('Radio links are not in this build')).toBeVisible();
  expect(world.calls.filter((call) => call.method.startsWith('radio.'))).toEqual([]);
});

test('a link opens from the list, and Back returns to the list it was opened from', async ({ page }) => {
  await open(page, '/monitoring');
  await page.getByRole('tab', { name: 'Radio links' }).click();
  await expect(link0(page)).toBeVisible();

  await page.getByLabel('State').selectOption('held');
  await expect(link0(page)).toHaveCount(0);
  await page.getByRole('link', { name: 'MAST-2 – SCHOOL-ROOF' }).click();
  await expect(page.getByText('Held: nothing is done with this link')).toBeVisible();
  // The header names the link, and leads back to the list.
  await expect(page.getByRole('banner')).toContainText('MAST-2 – SCHOOL-ROOF');

  await page.goBack();
  await expect(page.getByLabel('State')).toHaveValue('held');
  await expect(page.getByRole('link', { name: 'MAST-2 – SCHOOL-ROOF' })).toBeVisible();
  expect(route(page)).toBe('/monitoring/radio?state=held');
});

test('the list is worked with the keyboard: a row is reached, read and opened', async ({ page }) => {
  await open(page, '/monitoring/radio');
  await expect(link0(page)).toBeVisible();
  const rows = page.getByRole('table', { name: 'Radio links' }).locator('tbody tr');
  await rows.first().focus();
  await page.keyboard.press('ArrowDown');
  await expect(rows.nth(1)).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('heading', { name: 'GATE-N wlan1 – barn-cpe' }).first()).toBeVisible();
  expect(route(page)).toBe('/monitoring/radio?link=rl-barn');
});

test('a survey states its outage, and only a plan comes of it', async ({ page }) => {
  await open(page, '/monitoring/radio?link=rl-tower');
  const [master, slave] = [page.getByRole('region', { name: 'Master: TOWER-A' }), page.getByRole('region', { name: 'Slave: TOWER-B' })];

  // The far end is reached over the link itself, and the reason is in sight.
  await expect(slave.getByRole('button', { name: 'Survey this end…' })).toBeDisabled();
  await expect(slave.getByText('TOWER-B is reached through its own link. A survey takes the link down')).toBeVisible();

  const button = master.getByRole('button', { name: 'Survey this end…' });
  await button.click();
  const question = page.getByRole('dialog', { name: 'Survey the channels around TOWER-A?' });
  await expect(question).toContainText('The link goes down while TOWER-A listens');

  // Thought better of it: nothing was asked for, and the focus is where it was.
  await page.keyboard.press('Escape');
  await expect(question).toHaveCount(0);
  await expect(button).toBeFocused();
  expect(world.asked('radio.survey.request')).toEqual([]);

  await button.click();
  await question.getByRole('button', { name: 'Make the plan' }).click();
  await expect.poll(() => route(page)).toBe('/changes/ch-new');
  expect(world.asked('radio.survey.request')).toEqual([{ link_id: 'rl-tower', end: 'master' }]);
});

test('what the backend says of a link is on its page without asking for it again', async ({ page }) => {
  await open(page, '/monitoring/radio?link=rl-tower');
  const recommendation = page.getByRole('region', { name: 'Recommendation' });
  await expect(recommendation).toContainText('Try 5795/40: a trial, because the evidence for it has gaps.');

  world.find('rl-tower').detail.evaluation = evaluation('rl-tower', { ok: false, error: 'no traffic was read since Tuesday' });
  world.emit('radio.evaluated', { link_id: 'rl-tower' });
  await expect(recommendation).toContainText('The last evaluation failed, so there is no recommendation.');
  await expect(recommendation).not.toContainText('Try 5795/40');

  world.links = world.links.filter((entry) => entry.detail.link.id !== 'rl-tower');
  world.emit('radio.link.changed', { id: 'rl-tower' });
  await expect(page.getByText('This link is no longer there')).toBeVisible();
});

test('a reading says how far it is until it has ended, and its button keeps its name', async ({ page }) => {
  await open(page, '/monitoring/radio');
  const button = page.getByRole('button', { name: 'Read the radios…' });
  await button.click();
  await page.getByRole('button', { name: 'Read now' }).click();
  // What a button is called is worked out from what can be seen of it, and a busy one shows a spinner.
  await expect(button).toHaveAttribute('aria-busy', 'true');

  Object.assign(world.reading!, { done: 7 });
  world.emit('jobs.changed', world.reading);
  await expect(page.getByRole('link', { name: 'Reading… 7 of 11 devices done' })).toBeVisible();
  // Nothing beside it is pushed off the page by the words.
  expect((await widths(page)).beyond).toBe(0);

  const failed = [{ device_id: 'd-school', name: 'SCHOOL-ROOF', error: 'the session timed out after 10 s' }];
  Object.assign(world.reading!, { state: 'succeeded', done: 11, result: { asked: 11, failed, made: [] } });
  world.emit('jobs.changed', world.reading);
  await expect(page.getByText('1 device could not be read')).toBeVisible();
  await expect(page.getByText('SCHOOL-ROOF: the session timed out after 10 s')).toBeVisible();
  await expect(button).not.toHaveAttribute('aria-busy', 'true');
});

test('a link is deleted after a question, and the list is without it', async ({ page }) => {
  await open(page, '/monitoring/radio?link=rl-barn');
  await page.getByRole('button', { name: 'More', exact: true }).click();
  await page.getByRole('menuitem', { name: 'Delete the link…' }).click();
  const question = page.getByRole('dialog').or(page.getByRole('alertdialog'));
  await expect(question).toContainText('The radios are not touched.');
  await question.getByRole('button', { name: 'Delete the link' }).click();
  await expect(link0(page)).toBeVisible();
  await expect(page.getByRole('link', { name: 'GATE-N wlan1 – barn-cpe' })).toHaveCount(0);
});

test('the week is read hour by hour with the arrow keys', async ({ page }) => {
  await open(page, '/monitoring/radio?link=rl-tower');
  const readout = page.getByTestId('week-readout');
  await expect(readout).toContainText('of 168 hours read on this channel');
  const strip = page.getByRole('group', { name: 'The hours of the last seven days that were read.' });
  await strip.focus();

  await page.keyboard.press('ArrowLeft');
  await expect(readout).toContainText('Friday');
  await expect(readout).toContainText('20:00 to 21:00.');
  await page.keyboard.press('PageUp');
  await expect(readout).toContainText('Thursday');
  await expect(readout).toContainText('20:00 to 21:00.');
  // 22 hours ago the master was surveyed; the slave never was.
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('ArrowRight');
  // The link moved at 07:17 today: what was read before that is of another channel.
  await expect(readout).toContainText('TOWER-A: read, on another channel, surveyed at 22:17. TOWER-B: read, on another channel.');
  await page.keyboard.press('Tab');
  await expect(readout).toContainText('of 168 hours read on this channel');
});

test('the charts say every move to somebody who does not see them', async ({ page }) => {
  await open(page, '/monitoring/radio?link=rl-tower');
  const signal = page.getByRole('group', { name: /^Signal: line chart/ });
  await expect(signal).toHaveAccessibleName(/Marked at 2026-12-18 07:17:00: to 5755\/40\./);
  await page.getByLabel('Time range').selectOption({ label: 'Last 7 days' });
  await expect(signal).toHaveAccessibleName(/2 series, \d+ points from 2026-12-1[12] /);
});

test('a survey opens from the keyboard and gives the focus back', async ({ page }) => {
  await open(page, '/monitoring/radio?link=rl-tower');
  const survey = page.getByRole('table', { name: 'Surveys of this link' }).getByRole('button').filter({ hasText: '2026-12-17' });
  await survey.focus();
  await page.keyboard.press('Enter');
  const drawer = page.getByRole('dialog', { name: 'Survey at TOWER-A' });
  await expect(drawer).toContainText('That is not the same as quiet');
  await expect(drawer).toContainText('Harbour WISP 3');
  await page.keyboard.press('Escape');
  await expect(drawer).toHaveCount(0);
  await expect(survey).toBeFocused();
});

test.describe('a narrow window', () => {
  // The smallest phone there is, with the navigation folded as anybody would have it there.
  test.use({ viewport: { width: 320, height: 900 } });

  test('has the open tab in sight, and nothing that runs out of the page', async ({ page }) => {
    const long = 'north-ridge-water-tower-second-platform-backhaul-to-the-old-grain-silo-behind-the-mill';
    world.links.push(
      link({
        id: 'rl-long',
        master: { name: `${long}-A`, device_id: 'd-hq', mac: '48:8f:5a:00:00:21' },
        slave: { name: `${long}-B`, device_id: 'd-depot', mac: '48:8f:5a:00:00:22' },
        evaluation: evaluation('rl-long'),
      }),
    );
    await openApp(page, '/monitoring/alerts', { backend: await world.serve(page), navCollapsed: true });
    await expect(page.getByRole('tab', { name: 'Alerts' })).toBeInViewport({ ratio: 0.99 });
    // The header of the app is wider than this window already; nothing here adds to it.
    const elsewhere = { beyond: 0, window: (await widths(page)).window };

    await goTo(page, '/monitoring/radio');
    await expect(link0(page)).toBeVisible();
    await expect(page.getByRole('tab', { name: 'Radio links' })).toBeInViewport({ ratio: 0.99 });
    expect(await widths(page)).toEqual(elsewhere);

    await goTo(page, '/monitoring/radio?link=rl-long');
    await expect(page.getByTestId('week-readout')).toContainText('of 168 hours');
    expect(await widths(page)).toEqual(elsewhere);

    // The actions of a panel go under its title where there is no room beside it.
    const head = page.locator('header', { has: page.getByRole('heading', { name: 'History of the signal' }) });
    const title = await head.getByRole('heading').evaluate((element) => {
      const words = document.createRange();
      words.selectNodeContents(element);
      const { right, bottom } = words.getBoundingClientRect();
      return { right, bottom };
    });
    const range = await head.getByRole('combobox', { name: 'Time range' }).boundingBox();
    expect(title.right <= (range?.x ?? 0) || title.bottom <= (range?.y ?? 0), 'the title and the control do not touch').toBe(true);

    // The widest the head of the page gets: what a reading says stands beside the buttons.
    await page.getByRole('button', { name: 'Read again…' }).click();
    await page.getByRole('button', { name: 'Read now' }).click();
    await expect(page.getByRole('link', { name: 'Reading… 0 of 2 devices done' })).toBeInViewport({ ratio: 0.99 });
    expect(await widths(page)).toEqual(elsewhere);
  });
});

test('a thousand links are one list: found, sorted and scrolled to the end', async ({ page }) => {
  world.links = manyLinks(1_000);
  // A backend whose rows lack the last move is asked for the rows in view, not for all.
  for (const { summary } of world.links) delete summary.last_move;
  await open(page, '/monitoring/radio');
  const table = page.getByRole('table', { name: 'Radio links' });
  await expect(page.getByText(/^1\s000 links$/)).toBeVisible();
  await expect(table).toHaveAttribute('aria-rowcount', '1001');
  await expect(table.getByText('recorded', { exact: true }).first()).toBeVisible();
  expect(world.asked('radio.history').length).toBeLessThan(100);

  await table.locator('tbody tr[data-row]').first().focus();
  await page.keyboard.press('End');
  await expect(page.getByRole('link', { name: 'BTS-0999 – CPE-0999' })).toBeInViewport();

  await page.getByLabel('Search radio links').fill('cpe-0423');
  await expect(page.getByText(/^1 of 1\s000 links$/)).toBeVisible();
  await expect(page.getByRole('link', { name: 'BTS-0423 – CPE-0423' })).toBeVisible();
});
