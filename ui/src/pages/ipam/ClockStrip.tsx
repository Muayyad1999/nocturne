/**
 * The clock of the computer Nocturne runs on contradicts what is on record.
 *
 * It stands above everything on this screen, because every "two minutes ago"
 * below it is measured with that clock, and because nothing is added to the
 * history meanwhile. Whether the clock is behind now or was ahead before
 * leaves the same rows behind: only a person can say which, and may have been
 * mistaken, so it can be taken back.
 */

import { CircleAlert, History } from 'lucide-react';
import type { ClockDoubt, ClockMoved } from '@/api/types/ipam';
import { Button } from '@/design/Button';
import { confirm } from '@/design/Dialog';
import { Icon } from '@/design/Icon';
import styles from './RereadStrip.module.css';

export interface ClockStripProps {
  doubt: ClockDoubt | undefined;
  moved: ClockMoved | undefined;
  busy: boolean;
  onConfirm: () => void;
  onUndo: () => void;
}

function titleOf(doubt: ClockDoubt | undefined): string {
  if (doubt === undefined) return 'Times were moved';
  return doubt.can_confirm ? 'The clock may be wrong' : 'The clock is wrong';
}

export function ClockStrip({ doubt, moved, busy, onConfirm, onUndo }: ClockStripProps) {
  if (doubt === undefined && moved === undefined) return null;

  const ask = async () => {
    const sure = await confirm({
      title: 'Is the clock right now?',
      description:
        'Then it was ahead for a while, and the later times on record were wrong. They move to before now, as far apart as they were. Look at the date first: if the clock is behind, they are true. This can be taken back for a week.',
      confirmLabel: 'The clock is right now',
    });
    if (sure) onConfirm();
  };

  return (
    <section
      className={styles.strip}
      data-tone={doubt ? 'crit' : undefined}
      aria-label="The clock of this computer"
    >
      <div className={styles.head}>
        <Icon icon={doubt ? CircleAlert : History} size={14} />
        <p className={styles.title} role="status">
          {titleOf(doubt)}
        </p>
        <p className={styles.message}>
          {doubt ? doubt.detail : moved?.detail}
          {doubt?.can_confirm === false && ' Set its date and time.'}
        </p>
        {doubt?.can_confirm && (
          <Button size="sm" variant="secondary" disabled={busy} onClick={() => void ask()}>
            The clock is right now: the later times were wrong
          </Button>
        )}
        {moved && (
          <Button size="sm" variant="secondary" disabled={busy} onClick={onUndo}>
            Take it back
          </Button>
        )}
      </div>
    </section>
  );
}
