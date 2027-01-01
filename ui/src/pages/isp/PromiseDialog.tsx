/**
 * The day a customer said they would pay.
 *
 * It is what came of ringing them, and it does two things: their row goes to
 * the end of the list until that day, and to its top when the day has come
 * and the bills are still unpaid. It changes nothing in the books and holds
 * nobody to anything.
 */

import { useState } from 'react';
import type { PaymentPromise } from '@/api/types/isp';
import { Button } from '@/design/Button';
import { Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { toast } from '@/design/Toast';
import { named } from './bidi';
import { dayAfter, dayStart, dayText, weekday } from './calendar';
import { useCalendar, usePromise } from './data';
import { Refused } from './Refused';
import styles from './isp.module.css';

export interface PromiseTarget {
  customer_id: string;
  customer_name: string;
  promise: PaymentPromise | null;
}

export function PromiseDialog({
  target,
  onClose,
}: {
  target: PromiseTarget | null;
  onClose: () => void;
}) {
  return target === null ? null : (
    <Promised key={target.customer_id} target={target} onClose={onClose} />
  );
}

function Promised({ target, onClose }: { target: PromiseTarget; onClose: () => void }) {
  const calendar = useCalendar();
  const save = usePromise();
  const today = calendar === null ? '' : dayText(Date.now(), calendar);
  const before = target.promise;
  const [day, setDay] = useState(before && before.day >= today ? before.day : '');
  const [note, setNote] = useState(before?.note ?? '');

  const valid = dayStart(day, 0) !== null;
  const over = valid && today !== '' && day < today;
  /** The week to come, a press each: nobody says "the 24th" on the phone. */
  const week: string[] = [];
  for (let next = today; today !== '' && week.length < 7; next = dayAfter(next)) week.push(next);

  const put = (chosen: string | null) =>
    save.mutate(
      {
        id: target.customer_id,
        day: chosen,
        ...(chosen === null || note.trim() === '' ? {} : { note: note.trim() }),
      },
      {
        onSuccess: () => {
          toast.success(
            chosen === null
              ? `${named(target.customer_name)}: the promise is off`
              : `${named(target.customer_name)} said ${weekday(chosen)}, ${chosen}`,
            chosen === null
              ? undefined
              : { description: 'They come back to the top of the list on that day.' },
          );
          onClose();
        },
      },
    );

  return (
    <Dialog
      open
      onClose={onClose}
      size="sm"
      title={`When will ${named(target.customer_name)} pay?`}
      description="The day they named. Until then they stand at the end of the list, and on that day at its top, if the bills are still unpaid."
      footer={
        <>
          {before && (
            <Button loading={save.isPending} onClick={() => put(null)}>
              Take it off
            </Button>
          )}
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            loading={save.isPending}
            disabled={!valid || over}
            onClick={() => put(day)}
          >
            Write it down
          </Button>
        </>
      }
    >
      <div className={styles.form}>
        <Refused error={save.error} />
        {week.length > 0 && (
          <div className={styles.inlineGroup} role="group" aria-label="This week">
            {week.map((one, index) => (
              <Button
                key={one}
                size="sm"
                aria-pressed={day === one}
                variant={day === one ? 'primary' : undefined}
                onClick={() => setDay(one)}
              >
                {index === 0 ? 'Today' : index === 1 ? 'Tomorrow' : weekday(one)}
              </Button>
            ))}
          </div>
        )}
        <Field
          label="Day"
          required
          error={
            day !== '' && !valid
              ? 'That is not a date.'
              : over
                ? 'That day is over.'
                : undefined
          }
          hint={valid ? weekday(day) : undefined}
        >
          <Input
            data-autofocus
            type="date"
            value={day}
            min={today}
            onChange={(event) => setDay(event.target.value)}
          />
        </Field>
        <Field label="What they said">
          <Input
            value={note}
            placeholder="After the salary comes"
            onChange={(event) => setNote(event.target.value)}
          />
        </Field>
      </div>
    </Dialog>
  );
}
