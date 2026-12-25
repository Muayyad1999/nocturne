/**
 * A refusal, in the engine's own words, beside the button it answers.
 *
 * The engine says why it will not do something, and once that went nowhere:
 * "Draft last month's invoice" did nothing at all when last month was on a
 * bill already. Every dialog and row here shows what it was answered with
 * this, so that it is announced when it appears, reads as a sentence, and
 * keeps its dates in one piece.
 */

import { sentence } from './closing';
import { Dated } from './Figures';
import styles from './isp.module.css';

export interface RefusedProps {
  /** What was answered; nothing is shown while there is no refusal. */
  error: { message: string } | null | undefined;
  /** What could not be done, when the button does not say it. */
  what?: string;
}

export function Refused({ error, what }: RefusedProps) {
  if (!error) return null;
  return (
    <p className={styles.error} role="alert">
      <Dated>{what === undefined ? sentence(error.message) : sentence(`${what}: ${error.message}`)}</Dated>
    </p>
  );
}
