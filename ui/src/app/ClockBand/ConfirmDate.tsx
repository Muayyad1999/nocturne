/**
 * "It is 14 February 2036": the second question before the computer's date is
 * taken for the true one. Everything that is too old by it is deleted from
 * then on, and nothing else in Nocturne can lead to so large a deletion by
 * mistake, so the day stands there in large letters and on the button.
 */

import { useState } from 'react';
import { useRpcMutation } from '@/api/hooks';
import type { ClockConfirmParams, ClockStatus } from '@/api/types/core';
import { ConfirmDialog } from '@/design/Dialog';
import { longDay, useClock } from './clock';
import styles from './ClockBand.module.css';

/** What the person was shown, and when: the day asked about stays the day on the button. */
interface Asked {
  computer: number;
  since: number;
}

export function useConfirmDate() {
  const [asked, setAsked] = useState<Asked | null>(null);
  const { refetch } = useClock();
  const confirm = useRpcMutation<ClockStatus, ClockConfirmParams>('clock.confirm', {
    // Everything that was asked with the other time.
    invalidates: [''],
    errorToast: 'The date was not taken over',
  });
  const day = asked ? longDay(asked.computer) : '';

  return {
    ask: (status: ClockStatus) => setAsked({ computer: status.computer, since: performance.now() }),
    dialog: (
      <ConfirmDialog
        open={asked !== null}
        onClose={() => setAsked(null)}
        onConfirm={() => {
          if (!asked) return;
          confirm.mutate(
            // The clock went on while the question was open. The engine
            // refuses if it says something else by now.
            { computer: Math.round(asked.computer + (performance.now() - asked.since)) },
            {
              // Refused, the computer says something else by now: show that.
              onError: () => void refetch(),
              onSettled: () => setAsked(null),
            },
          );
        }}
        title="Is this the right date?"
        description="From then on Nocturne goes by this date and deletes what is too old by it: measurements, log lines, alerts that are over, addresses seen long ago. What is deleted does not come back."
        confirmLabel={`It is ${day}`}
        tone="danger"
        pending={confirm.isPending}
      >
        <p className={styles.day}>{day}</p>
      </ConfirmDialog>
    ),
  };
}
