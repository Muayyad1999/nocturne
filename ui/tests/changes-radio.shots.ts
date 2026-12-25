/**
 * `pnpm shots` — radio changes in Changes, in both themes and at the widths
 * that tend to break: a wide window, a laptop, and a narrow one with the
 * assistant beside it.
 *
 * Unlike the pictures of ordinary changes these show hand-written plans: the
 * engine cannot plan a radio change yet (`support/radioChanges.ts`). They are
 * for looking at the page, and say nothing about what a radio does.
 */

import { mkdir } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { test, type Page } from '@playwright/test';
import { openApp, settle, type OpenOptions, type Theme } from './support/app';
import * as radio from './support/radioChanges';
import { serve, type World } from './support/radioWorld';

const SHOTS = resolve(fileURLToPath(new URL('./shots/changes-radio', import.meta.url)));
const THEME_FOLDER: Record<Theme, string> = { dark: 'night', light: 'day' };

test.use({ timezoneId: 'UTC' });

/** The page scrolls inside the shell; lifted onto the document, one picture holds all of it. */
const UNCLIP = `
  html, body, #root { height: auto !important; }
  #root > div { height: auto !important; }
  main, main > div { overflow: visible !important; }
`;

interface Shot {
  world: World;
  route: string;
  width?: number;
  options?: OpenOptions;
  before?: (page: Page) => Promise<void>;
}

const MINUTE = 60_000;
const change = (id: string) => `/changes/${id}`;
const armed = radio.guardEntry();
const own = radio.guardEntry({
  device_id: radio.TOWER_A,
  mac: radio.MAC_A,
  name: radio.guardName(radio.RETUNE),
  change_id: radio.RETUNE,
  restores: [{ property: 'frequency', value: '5745' }],
  armed_at: radio.NOW - 4 * MINUTE,
  due_at: radio.NOW + 4 * MINUTE,
});

const applying = radio.retune({
  state: 'applying',
  result: radio.resultOf({
    state: 'applying',
    steps: radio.steps(
      ['lock', 'the radio lock of the network'],
      ['hold', 'TOWER-A and TOWER-B'],
      ['connect', 'ssh'],
      ['ledger', 'nothing is armed on either end'],
      ['reach', 'as planned'],
      ['drift check', 'unchanged since the plan'],
      ['backup', 'version 42'],
      ['arm', 'one line'],
      ['armed', 'due in 510 s by its own clock'],
      ['set', 'frequency'],
      ['reach_test', 'two reads in a row showed TOWER-B gone'],
    ),
    sent: radio.SENT_RETUNE.slice(0, 2),
  }),
});

const applied = radio.retune({
  state: 'applied',
  result: radio.resultOf({
    state: 'applied',
    steps: radio.steps(
      ['lock', 'the radio lock of the network'],
      ['hold', 'TOWER-A and TOWER-B'],
      ['connect', 'ssh'],
      ['ledger', 'nothing is armed on either end'],
      ['reach', 'as planned'],
      ['drift check', 'unchanged since the plan'],
      ['backup', 'version 42'],
      ['arm', 'one line'],
      ['armed', 'due in 510 s by its own clock'],
      ['set', 'frequency'],
      ['reach_test', 'two reads in a row showed TOWER-B gone'],
      ['follow', 'TOWER-B registered after 41 s'],
      ['management', 'TOWER-B answered 27 s after that'],
      ['verify', 'held for 60 s'],
      ['confirm', '358 s were left on the dead-man'],
      ['disarmed', 'read back as gone'],
      ['witness', 'TOWER-B has been up for 41 days'],
      ['final backup', 'version 43'],
    ),
    sent: radio.SENT_RETUNE,
    verification: [
      { name: 'peer', ok: true, detail: 'TOWER-B is registered, and its uptime grew for 60 s' },
      { name: 'channel', ok: true, detail: 'TOWER-A reports 5795 MHz' },
      { name: 'witness width', ok: true, not_run: true, detail: 'this stack has no width in the slave’s report' },
      { name: 'signal', ok: true, detail: '−58 dBm at TOWER-A, −57 dBm at TOWER-B' },
      { name: 'configuration', ok: true, detail: 'only frequency differs' },
    ],
    after_version_id: 43,
  }),
});

const lost = radio.retune({
  state: 'failed',
  result: radio.resultOf({
    state: 'failed',
    error:
      'the link did not come back: frequency was set back on TOWER-A at 21:24, and TOWER-B has not registered since. TOWER-A last answered at 21:29, TOWER-B at 21:14.',
    steps: radio.steps(
      ['lock', 'the radio lock of the network'],
      ['hold', 'TOWER-A and TOWER-B'],
      ['connect', 'ssh'],
      ['ledger', 'nothing is armed on either end'],
      ['reach', 'as planned'],
      ['drift check', 'unchanged since the plan'],
      ['backup', 'version 42'],
      ['arm', 'one line'],
      ['armed', 'due in 510 s by its own clock'],
      ['set', 'frequency'],
      ['reach_test', 'two reads in a row showed TOWER-B gone'],
      ['follow', 'TOWER-B did not register within 180 s', false],
      ['revert', 'frequency'],
      ['home', 'TOWER-B did not register within 360 s', false],
    ),
    sent: radio.SENT_RETUNE.slice(0, 2),
    verification: [
      { name: 'peer', ok: false, detail: 'TOWER-B is not registered' },
      { name: 'signal', ok: true, not_run: true, detail: 'there is no peer to read a signal from' },
    ],
  }),
});

const heard = radio.survey({
  state: 'applied',
  result: radio.resultOf({
    state: 'applied',
    steps: radio.steps(['connect', 'ssh'], ['backup', 'version 42'], ['survey', '6 s'], ['verify', 'TOWER-B is registered again']),
    sent: [{ command: '/interface wireless scan wlan1 rounds=1', output: '', elapsed_ms: 6200 }],
    survey: radio.surveyResult(),
  }),
});

const refused = radio.retune({ plan: undefined, over: { job_id: 'job2job2job2job2' } });

const SHOTS_OF: Record<string, Shot> = {
  retune: { world: { changes: [radio.retune()] }, route: change(radio.RETUNE) },
  'retune-1024': { world: { changes: [radio.retune()] }, route: change(radio.RETUNE), width: 1024, options: { dock: true } },
  'master-only': { world: { changes: [radio.masterOnly()] }, route: change(radio.RETUNE), width: 1280 },
  'move-home': {
    world: { changes: [radio.moveHome(), radio.prepare({ state: 'failed' })], guards: [armed] },
    route: change(radio.RETUNE),
    width: 1280,
  },
  prepare: { world: { changes: [radio.prepare()], proofs: [] }, route: change(radio.PREPARE), width: 1280 },
  survey: { world: { changes: [radio.survey()] }, route: change('survey2survey2su'), width: 1280 },
  'survey-heard': { world: { changes: [heard] }, route: change('survey2survey2su'), width: 1280 },
  drill: { world: { changes: [radio.drill(2)] }, route: change('drill2drill2dril'), width: 1280 },
  'guard-remove': {
    world: { changes: [radio.guardRemove(), radio.prepare({ state: 'failed' })], guards: [armed] },
    route: change('remove2remove2re'),
    width: 1280,
  },
  refused: {
    world: {
      changes: [refused, radio.prepare({ state: 'failed' })],
      jobs: [
        radio.refusedJob(
          'an armed revert was left behind on TOWER-B: nocturne-guard-prepare2prepare2. Remove it first, with a change of its own.',
        ),
      ],
      guards: [armed],
      reach: {
        reach: 'direct',
        evidence: radio.retunePlan().reach.evidence,
        not_seen: ['RIDGE-1 to RIDGE-2'],
        as_of: radio.NOW - 40 * MINUTE,
      },
    },
    route: change(radio.RETUNE),
    width: 1280,
  },
  applying: { world: { changes: [applying], guards: [own] }, route: change(radio.RETUNE), width: 1280 },
  applied: { world: { changes: [applied], guards: [{ ...own, open: false }] }, route: change(radio.RETUNE), width: 1280 },
  lost: { world: { changes: [lost], guards: [own] }, route: change(radio.RETUNE), width: 1280 },
  list: {
    world: { changes: [lost, applied, radio.prepare()].map((entry, index) => ({ ...entry, id: `${entry.id.slice(0, 15)}${index + 2}` })), guards: [armed] },
    route: '/changes',
    width: 1280,
  },
};

for (const theme of ['dark', 'light'] as const) {
  test.describe(`${THEME_FOLDER[theme]} theme`, () => {
    for (const [name, shot] of Object.entries(SHOTS_OF)) {
      test(name, async ({ page }) => {
        await page.clock.setFixedTime(radio.NOW);
        await page.setViewportSize({ width: shot.width ?? 1440, height: 900 });
        await serve(page, shot.world);
        await openApp(page, shot.route, { theme, latency: 0, ...shot.options });
        await shot.before?.(page);
        const directory = join(SHOTS, THEME_FOLDER[theme]);
        await mkdir(directory, { recursive: true });
        await page.addStyleTag({ content: UNCLIP });
        await settle(page);
        await page.screenshot({ path: join(directory, `${name}.png`), fullPage: true, animations: 'disabled' });
      });
    }
  });
}
