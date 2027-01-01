/**
 * A refusal, in the engine's own words, beside the button it answers.
 *
 * The engine says why it will not do something, and once that went nowhere:
 * "Draft last month's invoice" did nothing at all when last month was on a
 * bill already. Every dialog and row here shows what it was answered with
 * this, so that it is announced when it appears, reads as a sentence, and
 * keeps its dates in one piece.
 *
 * One refusal is a question. A receipt or a bill carries the date of this
 * computer's clock, which has been wrong by years on machines whose battery
 * had run out, and a paper cannot be taken back. So when the clock is more
 * than a month away from the last entry in the books the engine writes
 * nothing and asks ({@link clockRefusal}); what is asked stands here with its
 * answer, and the answer sends the same thing once more.
 */

import type { ClockRefusal } from '@/api/types/isp';
import { Button } from '@/design/Button';
import { longDay } from './calendar';
import { sentence } from './closing';
import { Dated } from './Figures';
import styles from './isp.module.css';

export interface RefusedProps {
  /** What was answered; nothing is shown while there is no refusal. */
  error: { message: string; details?: unknown } | null | undefined;
  /** What could not be done, when the button does not say it. */
  what?: string;
  /** Sends the same again, with the date confirmed. For what writes a paper. */
  onDateRight?: () => void;
  /** While that is on its way. */
  pending?: boolean;
}

/** The question about this computer's clock, when that is what was answered. */
export function clockRefusal(error: { details?: unknown } | null | undefined): ClockRefusal | null {
  const details = error?.details as Partial<ClockRefusal> | null | undefined;
  return details?.reason === 'clock' &&
    typeof details.now === 'number' &&
    typeof details.last_entry === 'number' &&
    typeof details.utc_offset_minutes === 'number'
    ? (details as ClockRefusal)
    : null;
}

export function Refused({ error, what, onDateRight, pending = false }: RefusedProps) {
  if (!error) return null;
  const clock = onDateRight ? clockRefusal(error) : null;
  if (clock) {
    return (
      <div className={styles.warning} role="alert">
        <p className={styles.note}>
          This computer’s clock says{' '}
          <strong className={styles.day}>{longDay(clock.now, clock.utc_offset_minutes)}</strong>. The
          last entry in the books is of{' '}
          <strong className={styles.day}>
            {longDay(clock.last_entry, clock.utc_offset_minutes)}
          </strong>
          . Is that right? Nothing has been written yet. If it is not, set the clock of this computer
          first: the date goes onto the paper.
        </p>
        <Button size="sm" loading={pending} onClick={onDateRight}>
          Yes, the date is right
        </Button>
      </div>
    );
  }
  return (
    <p className={styles.error} role="alert">
      <Dated>{what === undefined ? sentence(error.message) : sentence(`${what}: ${error.message}`)}</Dated>
    </p>
  );
}
