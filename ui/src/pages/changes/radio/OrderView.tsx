/**
 * The steps of a radio change in the order they run: the device each runs on,
 * exactly what is sent, the read that has to confirm it and how long it may
 * take. The way back is a list of its own under it, because it is not a step
 * of a change that goes well.
 */

import type { ReactNode } from 'react';
import type { Fallback, OrderStep } from './order';
import { inSeconds } from './words';
import styles from './radio.module.css';

/**
 * The lines of one step, exactly as they are sent. They are numbered only
 * where there is an order to show: the steps around them have numbers too.
 */
function Lines({ lines, label }: { lines: readonly string[]; label: string }) {
  return (
    <ol className={styles.lines} data-many={lines.length > 1 || undefined} aria-label={label}>
      {lines.map((line, index) => (
        <li key={`${index}-${line}`} data-testid="radio-line">
          <code>{line}</code>
        </li>
      ))}
    </ol>
  );
}

export interface OrderViewProps {
  steps: readonly OrderStep[];
  label: string;
  /** What is known of the dead-man here, shown with the step that arms it. */
  proof?: ReactNode;
}

export function OrderView({ steps, label, proof }: OrderViewProps) {
  // A step that is left out takes no number: the ones around it count on.
  const run = steps.filter((step) => !step.leftOut);
  return (
    <ol className={styles.order} aria-label={label}>
      {steps.map((step) => (
        <li
          key={step.id}
          className={styles.step}
          data-left-out={step.leftOut || undefined}
          data-step={step.id}
          data-testid="radio-step"
        >
          <span className={styles.stepNumber} aria-hidden>
            <span>{step.leftOut ? '–' : run.indexOf(step) + 1}</span>
          </span>
          <div className={styles.stepBody}>
            <p className={styles.stepHead}>
              <strong>{step.title}</strong>
              {!step.leftOut && (
                <span className={styles.on}>
                  on {step.on}
                  {step.within_s !== undefined && `, up to ${inSeconds(step.within_s)}`}
                </span>
              )}
            </p>
            <p className={styles.text}>{step.text}</p>
            {step.lines && step.lines.length > 0 && (
              <Lines lines={step.lines} label={`${step.title}: lines sent to ${step.on}`} />
            )}
            {step.read && (
              <p className={styles.text}>
                Read back with <code className={styles.inline}>{step.read}</code>
              </p>
            )}
            {step.id === 'arm' && proof}
          </div>
        </li>
      ))}
    </ol>
  );
}

export function FallbackView({ fallback, device }: { fallback: Fallback; device: string }) {
  return (
    <>
      <p className={styles.text}>{fallback.text}</p>
      {fallback.lines.length > 0 && (
        <Lines lines={fallback.lines} label={`${fallback.title}: lines sent to ${device}`} />
      )}
    </>
  );
}
