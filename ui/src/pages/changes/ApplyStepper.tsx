/**
 * What the engine is doing to one device, step by step, while it does it.
 *
 * The rows come from the target's own `steps`, followed by the stages still
 * to come while the device is working. A step nobody has reported is
 * "waiting" — never a tick. The engine writes the steps down when it is done
 * with the device; until then the page puts them there (`live.ts`).
 */

import { Check, CircleDashed, CircleSlash, X } from 'lucide-react';
import type { Check as VerifyCheck, TargetResult } from '@/api/types/changes';
import { Spinner } from '@/design/Spinner';
import { formatTime } from '@/lib/time';
import { stepper, type StepperRow } from './change';
import styles from './ApplyStepper.module.css';

export interface ApplyStepperProps {
  result: TargetResult | undefined;
  /** The plan arms a dead-man switch, so its two steps are expected. */
  guard: boolean;
  /** The change writes itself to the startup configuration once it is verified. */
  save?: boolean;
  /** `false`: there may have been more steps than these, so none is said to come next. */
  known?: boolean;
  /** Nothing is sent to undo it on this device, so no roll back is expected. */
  noWayBack?: boolean;
  label: string;
  /** Instead of the pipeline's own rows: a radio change has steps of its own. */
  rows?: readonly StepperRow[];
}

export function ApplyStepper({
  result,
  guard,
  save,
  known,
  noWayBack,
  label,
  rows = stepper(result, { guard, save, known, noWayBack }),
}: ApplyStepperProps) {
  if (rows.length === 0) return null;
  return (
    <ol className={styles.steps} aria-label={label}>
      {rows.map((row, index) => (
        <li
          key={`${index}-${row.name}`}
          className={styles.step}
          data-status={row.status}
          data-testid="apply-step"
        >
          <span className={styles.icon} aria-hidden>
            {row.status === 'done' ? (
              <Check size={13} />
            ) : row.status === 'failed' ? (
              <X size={13} />
            ) : row.status === 'running' ? (
              <Spinner size={13} label={null} />
            ) : (
              <CircleDashed size={13} />
            )}
          </span>
          <span className={styles.name}>{row.label}</span>
          <span className={styles.detail}>
            {row.detail ?? (row.status === 'running' ? 'in progress…' : 'waiting')}
          </span>
          <span className={styles.at}>{row.at ? formatTime(row.at) : ''}</span>
        </li>
      ))}
    </ol>
  );
}

export interface ChecksProps {
  checks: readonly VerifyCheck[];
  label: string;
}

/**
 * How a check ended. `not_run` is looked at first and whatever `ok` says: the
 * engine marks a check it could not make so that nobody reads it as passed.
 */
type CheckState = 'passed' | 'failed' | 'not run';

function checkState(check: VerifyCheck): CheckState {
  if (check.not_run) return 'not run';
  return check.ok ? 'passed' : 'failed';
}

const CHECK_ICON = { passed: Check, failed: X, 'not run': CircleSlash } as const;

/** The post-change checks: passed, failed or not run, with the engine's own words. */
export function Checks({ checks, label }: ChecksProps) {
  if (checks.length === 0) return null;
  const skipped = checks.filter((check) => checkState(check) === 'not run').length;
  return (
    <>
      <ul className={styles.checks} aria-label={label}>
        {checks.map((check, index) => {
          const state = checkState(check);
          const CheckIcon = CHECK_ICON[state];
          return (
            <li
              key={`${index}-${check.name}`}
              className={styles.check}
              data-ok={check.not_run ? 'not-run' : check.ok}
              data-state={state}
              data-testid="verify-check"
            >
              <span className={styles.icon} aria-hidden>
                <CheckIcon size={13} />
              </span>
              <span className={styles.name}>{check.name}</span>
              <span className={styles.outcome}>{state}</span>
              <span className={styles.detail}>{check.detail}</span>
            </li>
          );
        })}
      </ul>
      {skipped > 0 && (
        <p className={styles.skipped} data-testid="checks-not-run">
          {skipped === 1 ? 'One check was not run' : `${skipped} checks were not run`}: that is neither a pass nor a
          failure, and nothing here counts it as one.
        </p>
      )}
    </>
  );
}
