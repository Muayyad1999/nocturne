/**
 * The band at the top of every page while Nocturne does not believe the clock
 * of the computer it runs on: what that clock says, what Nocturne goes by
 * instead, and the one press that settles it if the clock is right after all.
 * If it is not, it is set right where it is wrong, and the band goes by itself.
 */

import { CalendarClock } from 'lucide-react';
import { Button } from '@/design/Button';
import { Icon } from '@/design/Icon';
import type { ClockStatus } from '@/api/types/core';
import { cx } from '@/lib/cx';
// The look of the band for a locked vault: two states of the whole
// application, said in the same place and the same way.
import bands from '../VaultGate/VaultGate.module.css';
import styles from './ClockBand.module.css';
import { longDay, useClock, useFollowEngineTime } from './clock';
import { useConfirmDate } from './ConfirmDate';

export function ClockBand() {
  const query = useClock();
  const status = query.data;
  useFollowEngineTime(status, query.dataUpdatedAt);
  return status?.doubt ? <Band status={status} /> : null;
}

function Band({ status }: { status: ClockStatus }) {
  const { ask, dialog } = useConfirmDate();
  const day = longDay(status.computer);
  const counted = status.counted === null ? null : longDay(status.counted);
  return (
    <>
      <div className={cx(bands.band, styles.band)} role="status">
        <Icon icon={CalendarClock} size={14} className={bands.bandIcon} />
        {status.can_confirm ? (
          <p className={bands.bandText}>
            <strong>Is it really {day}?</strong>
            <span className={bands.bandWhat}>
              {' '}
              The computer Nocturne runs on says so.
              {counted &&
                ` Nocturne counts the time itself while it runs, and by that it is ${counted}.`}{' '}
              Until this is settled it goes by its count, and deletes nothing because of the
              computer’s date. If that date is wrong, set the clock right there; nothing has to be
              pressed here.
            </span>
          </p>
        ) : (
          <p className={bands.bandText}>
            <strong>The clock of the computer Nocturne runs on is wrong</strong> ({day}).
            <span className={bands.bandWhat}>
              {' '}
              Set it right there; nothing has to be pressed here.{' '}
              {counted
                ? `Until then Nocturne counts the time itself: by that it is ${counted}.`
                : 'Until then what Nocturne records carries that date.'}
            </span>
          </p>
        )}
        {status.can_confirm && (
          <Button size="sm" onClick={() => ask(status)}>
            Yes, the date is right
          </Button>
        )}
      </div>
      {dialog}
    </>
  );
}
