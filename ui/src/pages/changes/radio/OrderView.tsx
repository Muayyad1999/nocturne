/**
 * The steps of a radio change in the order they run: the device each runs on,
 * exactly what is sent, the read that has to confirm it and how long it may
 * take. The way back is a list of its own under it, because it is not a step
 * of a change that goes well.
 */

import type { ReactNode } from 'react';
import { CodeBlock } from '@/design/CodeBlock';
import type { Fallback, OrderStep } from './order';
import { inSeconds } from './words';
import styles from './radio.module.css';

function Lines({ title, lines }: { title: string; lines: readonly string[] }) {
  return <CodeBlock title={title} code={lines.join('\n')} copyable={false} wrap maxHeight={240} />;
}

export interface OrderViewProps {
  steps: readonly OrderStep[];
  label: string;
  /** What is known of the dead-man here, shown with the step that arms it. */
  proof?: ReactNode;
}

export function OrderView({ steps, label, proof }: OrderViewProps) {
  return (
    <ol className={styles.order} aria-label={label}>
      {steps.map((step, index) => (
        <li
          key={step.id}
          className={styles.step}
          data-left-out={step.leftOut || undefined}
          data-step={step.id}
          data-testid="radio-step"
        >
          <span className={styles.stepNumber} aria-hidden>
            <span>{step.leftOut ? '–' : index + 1}</span>
          </span>
          <div className={styles.stepBody}>
            <p className={styles.stepHead}>
              <strong>{step.title}</strong>
              {!step.leftOut && <span className={styles.on}>on {step.on}</span>}
              {step.within_s !== undefined && (
                <span className={styles.within}>· up to {inSeconds(step.within_s)}</span>
              )}
            </p>
            <p className={styles.text}>{step.text}</p>
            {step.lines && step.lines.length > 0 && <Lines title={`Sent to ${step.on}`} lines={step.lines} />}
            {step.read && <Lines title="Read back with" lines={[step.read]} />}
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
      {fallback.lines.length > 0 && <Lines title={`Sent to ${device}`} lines={fallback.lines} />}
    </>
  );
}
