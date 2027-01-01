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
import { replaceChange, serve, setFailing, SETTINGS, type World } from './support/radioWorld';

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
  armed_at: radio.APPLIED_AT + 23_000,
  due_at: radio.APPLIED_AT + 533_000,
});

/** What every radio change goes through before anything is sent. */
const BEFORE: radio.StepEntry[] = [
  ['lock', 'the radio lock of the network'],
  ['hold', 'TOWER-A and TOWER-B'],
  ['connect', 'ssh', true, 3],
  ['ledger', 'nothing is armed on either end'],
  ['reach', 'as planned', true, 6],
  ['drift check', 'unchanged since the plan'],
  ['backup', 'version 42', true, 4],
  ['arm', 'one line', true, 1],
  ['armed', 'due in 510 s by its own clock', true, 1],
  ['set', 'frequency', true, 1],
  ['reach_test', 'two reads in a row showed TOWER-B gone', true, 5],
];

const applying = radio.underway(radio.retune(), ...BEFORE);
/** The same, had Nocturne been closed there: the job is over, and its log is gone. */
const interrupted = {
  ...applying,
  jobs: applying.jobs.map((job) => ({
    ...job,
    state: 'failed' as const,
    error: 'Nocturne was closed while this was running',
    log: [],
  })),
};

const applied = radio.retune({
  state: 'applied',
  result: radio.resultOf({
    state: 'applied',
    steps: radio.steps(
      ...BEFORE,
      ['follow', 'TOWER-B registered after 41 s', true, 36],
      ['management', 'TOWER-B answered 27 s after that', true, 27],
      ['verify', 'held for 60 s', true, 63],
      ['confirm', '358 s were left on the dead-man'],
      ['disarmed', 'read back as gone'],
      ['witness', 'TOWER-B has been up for 41 days'],
      ['final backup', 'version 43', true, 4],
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
      'the link did not come back: frequency was set back on TOWER-A at 21:13, and TOWER-B has not registered since. TOWER-A last answered at 21:19, TOWER-B at 21:10.',
    steps: radio.steps(
      ...BEFORE,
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

/** Put back, and home again: the ending a move is built to have when the slave does not follow. */
const putBack = radio.retune({
  state: 'rolled_back',
  result: radio.resultOf({
    state: 'rolled_back',
    error: 'TOWER-B did not register on 5805/40 within 180 s, so 5755/40 was set again.',
    steps: radio.steps(
      ...BEFORE,
      ['follow', 'TOWER-B did not register within 180 s', false, 180],
      ['revert', 'frequency'],
      ['home', 'TOWER-B registered after 52 s', true, 52],
      ['disarmed', 'read back as gone'],
      ['witness', 'TOWER-B has been up for 41 days', true, 9],
      ['final backup', 'version 43', true, 4],
    ),
    sent: [...radio.SENT_BACK, ...radio.SENT_RETUNE.slice(2)],
    verification: [{ name: 'peer', ok: false, detail: 'TOWER-B is not registered' }],
    after_version_id: 43,
  }),
});

const heard = radio.survey({
  state: 'applied',
  result: radio.resultOf({
    state: 'applied',
    steps: radio.steps(['connect', 'ssh'], ['backup', 'version 42'], ['survey', '6 s', true, 6], ['verify', 'TOWER-B is registered again', true, 41]),
    sent: [{ command: '/interface wireless scan wlan1 rounds=1', output: '', elapsed_ms: 6200 }],
    survey: radio.surveyResult(),
  }),
});

const crowded = radio.survey({
  state: 'applied',
  result: radio.resultOf({
    state: 'applied',
    steps: radio.steps(['connect', 'ssh'], ['backup', 'version 42'], ['survey', '6 s', true, 6], ['verify', 'TOWER-B is registered again', true, 41]),
    sent: [{ command: '/interface wireless scan wlan1 rounds=1', output: '', elapsed_ms: 6200 }],
    survey: radio.surveyResult({
      networks: Array.from({ length: 1000 }, (_, index) => ({
        address: `02:00:5E:3${(index >> 16) & 15}:${((index >> 8) & 255).toString(16).padStart(2, '0')}:${(index & 255).toString(16).padStart(2, '0')}`.toUpperCase(),
        ssid: index % 7 === 0 ? '' : `network ${index}`,
        control_mhz: 5180 + (index % 40) * 20,
        width_mhz: 20,
        signal_dbm: -50 - (index % 45),
        own: false,
      })),
    }),
  }),
});

const lab = radio.labMove();

const LONG_A = 'TOWER-A.north-ridge.backhaul.example.net-rack-04-mast-2-sector-west';
const LONG_B = 'TOWER-B.south-valley.backhaul.example.net-rack-01-mast-1-sector-east';
const longNames = radio.retune({ title: 'Move the backhaul between the north ridge and the south valley to 5805/40 before the maintenance window' });

const refused = radio.retune({ plan: undefined, over: { job_id: 'job2job2job2job2' } });

const LINES = 'lines2lines2line';
/** An ordinary change, half of whose job's log fell out from the middle. */
const gap = (() => {
  const lines = radio.changeOf({
    id: LINES,
    title: 'Name the uplink',
    intent: { type: 'lines', lines: ['interface ether3', 'comment uplink'] } as never,
    plan: {
      ...radio.planOf(radio.retunePlan(), { commands: ['interface ether3', 'comment uplink'], protected_hits: [] }),
      radio: undefined,
    },
    over: { origin: 'user', options: {} },
  });
  const { changes, jobs } = radio.underway(lines, 'connect', 'drift check', 'snapshot', 'backup', 'apply');
  const others = Array.from({ length: 6 }, () => ({ ts: 1, level: 'info', message: 'SW9: connect — ok', device_id: 'sw9' }));
  return { changes, jobs: [{ ...jobs[0], log: [...jobs[0].log, ...others], log_dropped: 12 }] };
})();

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
  'nothing-to-add': { world: { changes: [radio.prepareNothing()], proofs: [] }, route: change(radio.PREPARE), width: 1280 },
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
  planning: {
    world: { changes: [refused], jobs: [radio.planningJob()] },
    route: change(radio.RETUNE),
    width: 1280,
  },
  approved: { world: { changes: [radio.retune({ state: 'approved' })] }, route: change(radio.RETUNE), width: 1280 },
  applying: { world: { ...applying, guards: [own] }, route: change(radio.RETUNE), width: 1280 },
  interrupted: { world: { ...interrupted, guards: [own] }, route: change(radio.RETUNE), width: 1280 },
  applied: { world: { changes: [applied], guards: [{ ...own, open: false }] }, route: change(radio.RETUNE), width: 1280 },
  'put-back': { world: { changes: [putBack], guards: [{ ...own, open: false }] }, route: change(radio.RETUNE), width: 1280 },
  lost: { world: { changes: [lost], guards: [own] }, route: change(radio.RETUNE), width: 1280 },
  lab: {
    world: {
      changes: [lab.change],
      devices: lab.devices,
      profiles: [lab.profile],
      proofs: [
        radio.guardProof({
          interface: 'Dot11Radio0',
          software: '1.4(2)R',
          measured: { fired_after_s: 20, blinked: false },
        }),
      ],
    },
    route: change(radio.RETUNE),
    width: 1280,
  },
  'long-names': {
    world: {
      changes: [longNames],
      devices: [radio.device(radio.TOWER_A, LONG_A), radio.device(radio.TOWER_B, LONG_B)],
    },
    route: change(radio.RETUNE),
    width: 1024,
    options: { dock: true },
  },
  narrow: { world: { changes: [applied] }, route: change(radio.RETUNE), width: 760 },
  doubtful: {
    world: {
      changes: [
        radio.retune({}, {
          reach: {
            ...radio.retunePlan().reach,
            not_seen: ['RIDGE-1 to RIDGE-2', 'CORE-1 to CORE-2'],
            last_test: {
              change_id: radio.EARLIER,
              at: radio.NOW - 2 * 24 * 60 * MINUTE,
              passed: false,
              seen: 'No two reads in a row showed TOWER-B gone between 21:27:02 and 21:30:00.',
            },
          },
          engine: {
            input_hash: 'c0ffee',
            claimed: { channel: radio.CH_5795, q: 1, gain: 0.42 },
            recomputed: { channel: radio.CH_5795, q: 0.61, gain: 0.08 },
            agrees: false,
          },
        }),
      ],
      failing: { 'changes.guards': { code: 'internal', message: 'the database is locked' } },
      proofs: [
        radio.guardProof({ valid: false, invalid_because: 'the software on TOWER-A changed from 7.16.2 to 7.17' }),
      ],
    },
    route: change(radio.RETUNE),
    width: 1280,
  },
  lapsed: {
    world: {
      changes: [
        radio.retune({
          plan: radio.planOf(radio.retunePlan(), { planned_at: radio.NOW - 13 * 60 * MINUTE }),
          over: { created_at: radio.NOW - 14 * 60 * MINUTE },
        }),
      ],
    },
    route: change(radio.RETUNE),
    width: 1280,
  },
  'held-back': {
    world: {
      changes: [radio.retune({}, { setting_opened: false })],
      settings: { ...SETTINGS, allow_unverified_writes: false },
    },
    route: change(radio.RETUNE),
    width: 1280,
  },
  replaced: {
    world: { changes: [radio.retune()] },
    route: change(radio.RETUNE),
    width: 1280,
    before: async (page) => {
      await replaceChange(
        page,
        radio.retune({ plan: radio.planOf(radio.retunePlan(), { plan_hash: 'f'.repeat(64), planned_at: radio.NOW - MINUTE }) }),
      );
      await page.getByTestId('plans-replaced').waitFor();
    },
  },
  /** The list could be read once, and then no more. */
  'ledger-old': {
    world: { changes: [lost], guards: [own], check: 'gone' },
    route: change(radio.RETUNE),
    width: 1280,
    before: async (page) => {
      await setFailing(page, 'changes.guards', { code: 'internal', message: 'the store is busy' });
      await page.getByRole('button', { name: 'Read again: TOWER-A' }).click();
      await page.getByTestId('ledger-old').waitFor();
    },
  },
  'log-with-a-gap': { world: gap, route: change(LINES), width: 1280 },
  'drill-one-stage': { world: { changes: [radio.drill(1)] }, route: change('drill2drill2dril'), width: 1280 },
  'thousand-networks': { world: { changes: [crowded] }, route: change('survey2survey2su'), width: 1280 },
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
