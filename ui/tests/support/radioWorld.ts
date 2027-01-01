/**
 * The engine's side of the Changes page, answered from documents.
 *
 * The change engine cannot plan a radio change yet, so these specs run on the
 * mock transport with the methods the page asks for, as the contract in
 * `docs/dev/spec-radio.md` has them. The answers are the fixtures of
 * `radioChanges.ts` and what the page itself sent: nothing in here decides
 * what a radio would do.
 */

import type { Page } from '@playwright/test';
import type {
  ChangesProgressEvent,
  ChangesReach,
  ChangesSettings,
  ChangeSummary,
  ChangeView,
  GuardEntry,
  Proof,
} from '../../src/api/types/changes';
import type { DeviceRow, Job, ProfileRow } from '../../src/api/types/core';
import {
  DEVICES,
  guardProof,
  MAC_A,
  MAC_B,
  PENDING,
  REACH_NOT_KNOWN,
  ROUTEROS,
  TOWER_A,
  TOWER_B,
  type Underway,
} from './radioChanges';
import { changeAsWritten, jobAsWritten, proofAsWritten, reachAsWritten } from './radioWire';

export interface Failure {
  code: string;
  message: string;
}

export interface World {
  changes: ChangeView[];
  devices?: DeviceRow[];
  profiles?: ProfileRow[];
  guards?: GuardEntry[];
  proofs?: Proof[];
  reach?: ChangesReach;
  jobs?: Job[];
  settings?: ChangesSettings;
  /** Methods this engine does not have. */
  absent?: string[];
  /** Methods that fail, with what they say. */
  failing?: Record<string, Failure>;
  /** Methods that take their time, in ms. What they answer is what held when they were asked. */
  slow?: Record<string, number>;
  /** What `changes.guards.check` finds: the entry gone, still there, or a device that does not answer. */
  check?: 'gone' | 'still there' | 'no answer';
  /** This engine leaves out what it has nothing for, where others write `null` (see `radioWire.ts`). */
  leavesOut?: boolean;
}

export interface Call {
  method: string;
  params: Record<string, unknown>;
}

/** What the tests reach into while the page runs. */
interface Served {
  calls: Call[];
  replace(change: ChangeView): void;
  setGuards(guards: GuardEntry[]): void;
  setFailing(method: string, failure: Failure | undefined): void;
  setSettings(settings: ChangesSettings): void;
  setJob(job: Job): void;
  report(job: Job, said: ChangesProgressEvent | undefined): void;
}

declare global {
  interface Window {
    __RADIO_WORLD__?: Served;
  }
}

/** The settings a world has unless it brings its own: the engine's defaults, and unverified writes allowed. */
export const SETTINGS = {
  allow_unverified_writes: true,
  radio: {
    stable_s: 60,
    verify_budget_s: 120,
    confirm_margin_s: 30,
    follow_poll_s: 2,
    max_signal_drop_db: 6,
    max_deadline_s: 1800,
    unknown_wait_s: 600,
    drill_delay_s: 60,
    plan_valid_h: 12,
    lab_stall_s: 120,
  },
} as ChangesSettings;

/**
 * Serves `world` to every page opened after this. The handlers are in place
 * before the application asks its first question: they are installed the
 * moment the mock transport puts its controls on the window.
 */
export async function serve(page: Page, world: World): Promise<void> {
  const whole = {
    devices: DEVICES,
    profiles: [ROUTEROS],
    guards: [],
    proofs: [guardProof()],
    jobs: [],
    settings: SETTINGS,
    reach: REACH_NOT_KNOWN,
    absent: [],
    failing: {},
    slow: {},
    check: 'gone',
    macs: { [TOWER_A]: MAC_A, [TOWER_B]: MAC_B },
    pending: PENDING,
    ...world,
  };
  const served = whole.leavesOut
    ? whole
    : {
        ...whole,
        changes: whole.changes.map(changeAsWritten),
        proofs: whole.proofs.map(proofAsWritten),
        reach: reachAsWritten(whole.reach),
        jobs: whole.jobs.map(jobAsWritten),
      };

  await page.addInitScript((given) => {
    type Params = Record<string, unknown>;
    type Answer = (params: Params) => unknown;
    interface Controls {
      emit(topic: string, payload: unknown): void;
      handle(method: string, handler: (params: unknown) => unknown): void;
    }
    const state = structuredClone(given);
    const calls: Call[] = [];
    let controls: Controls | undefined;
    let made = 0;

    const fail = (code: string, message: string): never => {
      throw Object.assign(new Error(message), { code });
    };
    const changeOf = (id: unknown): ChangeView =>
      state.changes.find((change) => change.id === id) ?? fail('not_found', `there is no change \`${String(id)}\``);
    const summary = (change: ChangeView): ChangeSummary => ({
      id: change.id,
      title: change.title,
      description: change.description,
      state: change.state,
      origin: change.origin,
      created_at: change.created_at,
      updated_at: change.updated_at,
      created_by: change.created_by,
      ticket: change.ticket,
      job_id: change.job_id,
      risk: change.targets[0]?.plan?.risk.level,
      devices: change.targets.map((target) => ({
        device_id: target.device_id,
        name: state.devices.find((device) => device.id === target.device_id)?.name ?? target.device_id,
        planned: target.plan != null,
        risk: target.plan?.risk.level,
        protected_hits: target.plan?.protected_hits.length ?? 0,
        commands: target.plan?.commands.length ?? 0,
        state: target.result?.state,
      })),
      protected_hits: change.targets.reduce((total, target) => total + (target.plan?.protected_hits.length ?? 0), 0),
    });
    const changed = (change: ChangeView) => controls?.emit('changes.changed', summary(change));
    const startJob = (kind: string, over: Partial<Job> = {}): string => {
      made += 1;
      const id = `job${made}`;
      state.jobs.push({
        id,
        kind,
        title: kind,
        state: 'running',
        origin: 'user',
        device_ids: [],
        done: 0,
        total: 1,
        message: '',
        started_at: Date.now(),
        log: [],
        log_dropped: 0,
        ...over,
      } as Job);
      return id;
    };

    const answers: Record<string, Answer> = {
      'changes.get': ({ id }) => changeOf(id),
      'changes.list': ({ state: wanted }) =>
        state.changes
          .filter((change) =>
            wanted === 'open'
              ? ['draft', 'planned', 'approved', 'applying'].includes(change.state)
              : wanted === undefined || change.state === wanted,
          )
          .map(summary),
      'changes.create': (params) => {
        const id = 'created2created2';
        const change = {
          ...params,
          id,
          description: '',
          origin: params.origin ?? 'user',
          state: 'draft',
          options: {},
          created_at: Date.now(),
          updated_at: Date.now(),
          created_by: 'user',
          redacted: true,
          hidden: 0,
        } as unknown as ChangeView;
        state.changes.push(change);
        const job_id = startJob('changes.plan');
        change.job_id = job_id;
        changed(change);
        return { change, job_id };
      },
      'changes.plan': ({ id }) => {
        const change = changeOf(id);
        change.job_id = startJob('changes.plan');
        changed(change);
        return { job_id: change.job_id };
      },
      'changes.approve': ({ id, plan_hashes, confirm, note }) => {
        const change = changeOf(id);
        change.state = 'approved';
        change.approval = {
          by: 'user',
          at: Date.now(),
          plan_hashes: plan_hashes as string[],
          confirmed_devices: Object.keys((confirm ?? {}) as Params),
          note: (note as string | undefined) ?? '',
        };
        changed(change);
        return change;
      },
      'changes.unapprove': ({ id }) => {
        const change = changeOf(id);
        change.state = 'planned';
        change.approval = undefined;
        changed(change);
        return change;
      },
      'changes.apply': ({ id }) => {
        const change = changeOf(id);
        change.state = 'applying';
        change.job_id = startJob('changes.apply');
        for (const target of change.targets) target.result = structuredClone(state.pending);
        changed(change);
        return { job_id: change.job_id };
      },
      'changes.cancel': ({ id }) => {
        const change = changeOf(id);
        if (change.state !== 'applying') change.state = 'cancelled';
        changed(change);
        return { cancelled: true, state: change.state };
      },
      'changes.rollback': ({ id }) => {
        const change = changeOf(id);
        const undo = structuredClone(change);
        undo.id = 'undo2undo2undo2u';
        undo.title = `Undo of ${change.title}`;
        undo.state = 'draft';
        undo.undoes = change.id;
        undo.approval = undefined;
        for (const target of undo.targets) {
          target.plan = undefined;
          target.result = undefined;
        }
        change.undone_by = undo.id;
        state.changes.push(undo);
        undo.job_id = startJob('changes.plan');
        changed(undo);
        return { change: undo, job_id: undo.job_id };
      },
      'changes.reach': () => state.reach,
      'changes.guards': ({ device_id }) =>
        state.guards.filter(
          (entry) =>
            device_id === undefined ||
            entry.device_id === device_id ||
            entry.mac === (state.macs as Record<string, string>)[device_id as string],
        ),
      'changes.guards.check': ({ device_id }) => {
        if (state.check === 'gone') {
          for (const entry of state.guards) if (entry.device_id === device_id) entry.open = false;
        }
        const job_id =
          state.check === 'no answer'
            ? startJob('changes.guards.check', { state: 'failed', error: 'no answer within 10 s' })
            : startJob('changes.guards.check', { state: 'succeeded' });
        return { job_id };
      },
      'changes.proofs': ({ device_id, interface: name }) =>
        state.proofs.filter(
          (proof) =>
            (device_id === undefined || proof.device_id === device_id) &&
            (name === undefined || proof.interface === name),
        ),
      'devices.list': () => state.devices,
      'profiles.list': () => ({ profiles: state.profiles, problems: [] }),
      'settings.get': ({ section }) =>
        section === 'changes' ? state.settings : fail('not_found', `settings section \`${String(section)}\``),
      'audit.list': () => ({ entries: [], next_before_id: null }),
      'jobs.get': ({ id }) =>
        state.jobs.find((job) => job.id === id) ?? fail('not_found', `there is no job \`${String(id)}\``),
      'jobs.list': () => state.jobs,
      'jobs.cancel': ({ id }) => {
        const job = state.jobs.find((entry) => entry.id === id) ?? fail('not_found', `there is no job \`${String(id)}\``);
        // As the engine does (`rpc.rs`): a device it had not finished with is left without a plan.
        const planned = job.kind === 'changes.plan' && state.changes.find((change) => change.job_id === job.id);
        if (planned) {
          planned.state = 'draft';
          planned.approval = undefined;
          for (const target of planned.targets) target.plan = undefined;
          changed(planned);
        }
        job.state = 'cancelled';
        job.finished_at = Date.now();
        controls?.emit('jobs.changed', job);
        return { cancelled: true };
      },
    };
    for (const name of state.absent) delete answers[name];
    answers['app.methods'] = () => Object.keys(answers);

    const install = (mock: Controls) => {
      controls = mock;
      for (const [method, answer] of Object.entries(answers)) {
        mock.handle(method, (params) => {
          const asked = (params ?? {}) as Params;
          calls.push({ method, params: asked });
          const failure = state.failing[method];
          const told = failure ? fail(failure.code, failure.message) : answer(asked);
          const ms = state.slow[method];
          if (ms === undefined) return told;
          const then = structuredClone(told);
          return new Promise((resolve) => setTimeout(() => resolve(then), ms));
        });
      }
    };
    window.__RADIO_WORLD__ = {
      calls,
      replace(change) {
        const index = state.changes.findIndex((entry) => entry.id === change.id);
        if (index >= 0) state.changes[index] = change;
        else state.changes.push(change);
        changed(change);
      },
      setGuards(guards) {
        state.guards = guards;
      },
      setFailing(method, failure) {
        if (failure) state.failing[method] = failure;
        else delete state.failing[method];
      },
      setSettings(settings) {
        state.settings = settings;
        controls?.emit('settings.changed', { section: 'changes', value: settings });
      },
      setJob(job) {
        const index = state.jobs.findIndex((entry) => entry.id === job.id);
        if (index >= 0) state.jobs[index] = job;
        else state.jobs.push(job);
        controls?.emit('jobs.changed', job);
      },
      report(job, said) {
        state.jobs[state.jobs.findIndex((entry) => entry.id === job.id)] = job;
        controls?.emit('changes.progress', said);
      },
    };
    let mock: Controls | undefined;
    Object.defineProperty(window, '__NOCTURNE_MOCK__', {
      configurable: true,
      get: () => mock,
      set(value: Controls) {
        mock = value;
        install(value);
      },
    });
  }, served);
}

/** Every call the page has made to `method`, oldest first. */
export async function callsTo(page: Page, method: string): Promise<Record<string, unknown>[]> {
  const calls = await page.evaluate(() => window.__RADIO_WORLD__?.calls ?? []);
  return calls.filter((call) => call.method === method).map((call) => call.params);
}

/** The engine stores a new version of a change and says so, as it does while it applies one. */
export async function replaceChange(page: Page, change: ChangeView): Promise<void> {
  await page.evaluate((next) => window.__RADIO_WORLD__?.replace(next), changeAsWritten(change));
}

/** A read elsewhere changes the list of armed reverts. The contract has no event for it. */
export async function setGuards(page: Page, guards: GuardEntry[]): Promise<void> {
  await page.evaluate((next) => window.__RADIO_WORLD__?.setGuards(next), guards);
}

/** From now on `method` fails with `failure`, or answers again without one. */
export async function setFailing(page: Page, method: string, failure?: Failure): Promise<void> {
  await page.evaluate(([name, how]) => window.__RADIO_WORLD__?.setFailing(name, how), [method, failure] as const);
}

/** Somebody changes the engine's settings, here or in another window. */
export async function setSettings(page: Page, settings: ChangesSettings): Promise<void> {
  await page.evaluate((next) => window.__RADIO_WORLD__?.setSettings(next), settings);
}

export async function setJob(page: Page, job: Job): Promise<void> {
  await page.evaluate((next) => window.__RADIO_WORLD__?.setJob(next), jobAsWritten(job));
}

/** The engine has done one more step of a change it applies: a line more in the job's log, and the event that says so. */
export async function report(page: Page, { jobs: [job], said }: Underway): Promise<void> {
  await page.evaluate(([next, event]) => window.__RADIO_WORLD__?.report(next, event), [jobAsWritten(job), said] as const);
}
