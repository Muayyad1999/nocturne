/** The deadlines of a radio change in the order they fall, each with what it means when it passes. */

import type { Timing } from './timing';
import { inSeconds } from './words';
import styles from './radio.module.css';

export function TimesView({ timing, label }: { timing: Timing; label: string }) {
  return (
    <>
      <p className={styles.text}>{timing.from} Every figure is the longest it may take.</p>
      <ol className={styles.times} aria-label={label}>
        {timing.moments.map((moment) => (
          <li key={moment.id} className={styles.time} data-moment={moment.id} data-testid="radio-moment">
            <span className={styles.timeAt}>{inSeconds(moment.at_s)}</span>
            <span className={styles.timeText}>
              {moment.title}
              {moment.detail && <small>{moment.detail}</small>}
            </span>
          </li>
        ))}
      </ol>
    </>
  );
}
