/**
 * The fixtures of `radioChanges.ts` as the engine would write them.
 *
 * Its structs write every field they have, so what it has nothing for comes
 * as `null` (`crates/nocturne-changes/src/model.rs`,
 * `crates/nocturne-rf/src/survey.rs`). The fixtures leave such a field out,
 * which is how it looks when the engine is older than the field. A page that
 * is only tested with the second can take the first for a value.
 */

import type {
  ChangesReach,
  ChangeView,
  Plan,
  Proof,
  RadioContext,
  RadioPlan,
  RadioPlanReach,
  RadioVerify,
  Survey,
  SurveyNetwork,
  SurveyRow,
  Target,
  TargetResult,
  Verify,
} from '../../src/api/types/changes';
import type { Job } from '../../src/api/types/core';

/** Every field of `T` that may be missing. The compiler asks for the whole list, so a new one cannot be forgotten. */
type Open<T> = { [K in keyof T as undefined extends T[K] ? K : never]-?: null };
/** Of a type every kind of change shares: a field that other work adds to it must not stop these tests. */
type Shared<T> = Partial<Open<T>>;

const CHANGE: Shared<ChangeView> = {
  approval: null,
  ticket: null,
  job_id: null,
  undoes: null,
  undone_by: null,
  radio: null,
};
const TARGET: Shared<Target> = { plan: null, result: null };
const PLAN: Shared<Plan> = { guard: null, radio: null };
const RADIO_PLAN: Open<RadioPlan> = {
  witness: null,
  from: null,
  to: null,
  coverage: null,
  guard: null,
  engine: null,
};
const PLAN_REACH: Open<RadioPlanReach> = { via: null, last_test: null };
const VERIFY: Open<RadioVerify> = { on: null };
const CONTEXT: Open<RadioContext> = { ends: null, input: null, input_hash: null, claimed: null };
const RESULT: Shared<TargetResult> = {
  finished_at: null,
  failed_line: null,
  error: null,
  before_version_id: null,
  after_version_id: null,
  survey: null,
};
const SURVEY: Open<Survey> = {
  link_id: null,
  outage_s: null,
  error: null,
  noise_floor_dbm: null,
  working: null,
};
const ROW: Open<SurveyRow> = {
  width_mhz: null,
  busy_pct: null,
  noise_floor_dbm: null,
  networks: null,
  max_signal_dbm: null,
  avg_dbm: null,
  peak_dbm: null,
};
const NETWORK: Open<SurveyNetwork> = {
  ssid: null,
  name: null,
  width_mhz: null,
  offset_mhz: null,
  signal_dbm: null,
  noise_floor_dbm: null,
};
const PROOF: Open<Proof> = { peer: null, real_line_from: null, invalid_because: null };
const MEASURED: Open<Proof['measured']> = {
  fired_after_s: null,
  blinked: null,
  follow_s: null,
  management_return_s: null,
  outage_s: null,
};
const REACH: Open<ChangesReach> = { via: null, last_test: null };
const JOB: Shared<Job> = { finished_at: null, error: null, result: null };

/** `value` with `null` where it has nothing, whether the field is missing or `undefined`. */
function written<T extends object>(open: Shared<T>, value: T): T {
  const given = Object.entries(value).filter(([, field]) => field !== undefined);
  return { ...open, ...Object.fromEntries(given) } as T;
}

const surveyAsWritten = (survey: Survey): Survey =>
  written(SURVEY, {
    ...survey,
    rows: survey.rows.map((row) => written(ROW, row)),
    networks: survey.networks.map((network) => written(NETWORK, network)),
  });

const radioPlanAsWritten = (radio: RadioPlan): RadioPlan =>
  written(RADIO_PLAN, { ...radio, reach: written(PLAN_REACH, radio.reach) });

const planAsWritten = (plan: Plan): Plan =>
  written(PLAN, { ...plan, radio: plan.radio && radioPlanAsWritten(plan.radio) });

const resultAsWritten = (result: TargetResult): TargetResult =>
  written(RESULT, { ...result, survey: result.survey && surveyAsWritten(result.survey) });

/** The options are a parameter too, so most of their fields may be left out there; of what is stored only this is open. */
const verifyAsWritten = (verify: Verify): Verify => ({
  ...verify,
  radio: (verify.radio ? written(VERIFY, verify.radio) : null) as Verify['radio'],
});

export const changeAsWritten = (change: ChangeView): ChangeView =>
  written(CHANGE, {
    ...change,
    radio: change.radio && written(CONTEXT, change.radio),
    options: { ...change.options, verify: verifyAsWritten(change.options.verify ?? {}) },
    targets: change.targets.map((target) =>
      written(TARGET, {
        ...target,
        plan: target.plan && planAsWritten(target.plan),
        result: target.result && resultAsWritten(target.result),
      }),
    ),
  });

export const proofAsWritten = (proof: Proof): Proof =>
  written(PROOF, { ...proof, measured: written(MEASURED, proof.measured) });

export const reachAsWritten = (reach: ChangesReach): ChangesReach => written(REACH, reach);

export const jobAsWritten = (job: Job): Job => written(JOB, job);
