/**
 * Marking an account active, suspended or cancelled.
 *
 * What it says before it is done depends on which it is, because each leaves
 * something else to go and look at: a port that was shut is still shut after
 * "active", and one that is open is still open after "cancelled"
 * (`records.ts: STATE_WORDS`). The way to the port stands under it.
 *
 * Cancelling closes the books on somebody, and the days since their last bill
 * were what it used to forget. So it asks for the last day they had the
 * service, says which plans end on it, and what they leave to settle is
 * offered right after ({@link Settle}).
 *
 * The reason is asked here, in the one dialog both the list and the
 * customer's own page open, and it is kept in the audit log's detail — not
 * in its line, which anybody reading the log can see.
 */

import { useState } from 'react';
import { useNavigate } from 'react-router';
import type {
  Customer,
  CustomerState,
  PlanStanding,
  StateChange,
  SubscriptionRow,
} from '@/api/types/isp';
import { useDayInDoubt } from '@/app/ClockBand';
import { Button } from '@/design/Button';
import { Dialog } from '@/design/Dialog';
import { ErrorState } from '@/design/ErrorState';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Skeleton } from '@/design/Skeleton';
import { Textarea } from '@/design/Textarea';
import { toast } from '@/design/Toast';
import { named } from './bidi';
import { dayStart, dayText } from './calendar';
import { endingNote, leftToSettle, nameOn, sentence } from './closing';
import { useCalendar, useCustomer, useSetCustomerState } from './data';
import { PortNote } from './PortNote';
import { STATE_WORDS } from './records';
import { Refused } from './Refused';
import { Settle } from './Settle';
import styles from './isp.module.css';

export interface StateDialogProps {
  /** Whose account, and what it becomes. Null while closed. */
  change: { customer: Customer; to: CustomerState } | null;
  onClose: () => void;
  onOpenInvoice: (id: string) => void;
}

/** A dialog of its own each time it opens, like the one that ends a plan. */
export function StateDialog({ change, ...rest }: StateDialogProps) {
  return change === null ? null : (
    <ChangeState key={`${change.customer.id} ${change.to}`} change={change} {...rest} />
  );
}

function ChangeState({
  change: { customer, to },
  onClose,
  onOpenInvoice,
}: StateDialogProps & { change: { customer: Customer; to: CustomerState } }) {
  const navigate = useNavigate();
  const calendar = useCalendar();
  const setState = useSetCustomerState();
  const cancelling = to === 'cancelled';
  // The plans that would end. Asked for as the customer page asks, so that
  // opened from there it is on screen at once.
  const detail = useCustomer(cancelling ? customer.id : null, 50);

  const [reason, setReason] = useState('');
  const [lastDay, setLastDay] = useState('');
  const [done, setDone] = useState<StateChange | null>(null);

  const now = calendar === null ? '' : dayText(Date.now(), calendar);
  const words = STATE_WORDS[to];
  const label = words.label.toLowerCase();
  const inDoubt = useDayInDoubt();
  const today = inDoubt ? '' : (detail.data?.billing.today ?? now);
  /** What is in the field: today until somebody chooses another day. */
  const chosen = lastDay === '' ? today : lastDay;
  const problem = !cancelling
    ? null
    : chosen !== '' && dayStart(chosen, 0) === null
      ? 'That is not a date.'
      : today !== '' && chosen > today
        ? 'That day has not come. End the plan with it instead, and cancel the account once they have gone.'
        : null;

  const submit = () => {
    setState.mutate(
      {
        id: customer.id,
        state: to,
        ...(reason.trim() === '' ? {} : { reason: reason.trim() }),
        ...(cancelling && chosen !== '' ? { last_day: chosen } : {}),
      },
      {
        onSuccess: (answer) => {
          if (leftToSettle(answer.ended)) {
            setDone(answer);
            return;
          }
          const device = customer.service.device_id;
          toast.success(`${customer.name} is ${label}`, {
            description: sentence(answer.note),
            ...(device === null
              ? {}
              : {
                  action: {
                    label: 'Open their device',
                    onSelect: () => void navigate(`/devices/${device}`),
                  },
                }),
          });
          onClose();
        },
      },
    );
  };

  if (done) {
    return (
      <Dialog
        open
        onClose={onClose}
        size="md"
        title={`${customer.name} is ${label}`}
        description={sentence(done.note)}
        footer={
          <Button autoFocus={done.ended.every((plan) => !plan.unbilled)} onClick={onClose}>
            Done
          </Button>
        }
      >
        <div className={styles.form}>
          <Settle
            customer={customer}
            closings={done.ended}
            othersGoOn={false}
            onOpenInvoice={(id) => {
              onClose();
              onOpenInvoice(id);
            }}
          />
          <PortNote service={customer.service} />
        </div>
      </Dialog>
    );
  }

  return (
    <Dialog
      open
      onClose={onClose}
      size="md"
      title={`Mark ${customer.name} ${label}?`}
      description={words.consequence}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            loading={setState.isPending}
            disabled={problem !== null}
            onClick={submit}
          >
            Mark {label}
          </Button>
        </>
      }
    >
      <div className={styles.form}>
        <Refused error={setState.error} />

        {customer.state === 'cancelled' && to === 'active' && (
          <p className={styles.note}>
            The plans that ended with the account stay ended. Take back the end of the one that
            goes on, or sell a new one.
          </p>
        )}

        {cancelling && (
          <>
            <Field
              label="The last day they had the service"
              error={problem ?? undefined}
              hint={`Charged whole. Their plans end on it.${
                inDoubt ? ' The computer’s date is in doubt (see the top of the page), so type the day.' : ''
              }`}
            >
              <Input
                type="date"
                data-autofocus
                value={chosen}
                max={today === '' ? undefined : today}
                onChange={(event) => setLastDay(event.target.value)}
              />
            </Field>
            {detail.isError ? (
              <ErrorState
                size="compact"
                title="Their plans could not be read"
                error={detail.error}
                onRetry={() => void detail.refetch()}
              />
            ) : detail.data ? (
              <PlansThatEnd
                plans={detail.data.billing.plans}
                rows={detail.data.subscriptions}
                lastDay={problem === null ? chosen : today}
              />
            ) : (
              <Skeleton shape="block" height={40} />
            )}
          </>
        )}

        <Field
          label="Reason"
          hint="Kept in the audit log with the change. A month from now it is the first thing somebody asks."
        >
          <Textarea
            rows={2}
            value={reason}
            data-autofocus={cancelling ? undefined : true}
            onChange={(event) => setReason(event.target.value)}
          />
        </Field>

        <PortNote service={customer.service} />
      </div>
    </Dialog>
  );
}

/** Which plans end with the account, and which days of each are on no bill. */
function PlansThatEnd({
  plans,
  rows,
  lastDay,
}: {
  plans: readonly PlanStanding[];
  rows: readonly SubscriptionRow[];
  lastDay: string;
}) {
  const ending = plans.filter((plan) => plan.last_day === null || plan.last_day > lastDay);
  if (ending.length === 0) {
    return <p className={styles.note}>No plan of theirs is running, so none ends with it.</p>;
  }
  return (
    <ul className={styles.list}>
      {ending.map((plan) => (
        <li key={plan.subscription_id} className={styles.note}>
          <strong>{named(nameOn(plan, rows, lastDay))}</strong>{' '}
          {plan.first_day > lastDay
            ? `was to begin ${plan.first_day} and is taken back`
            : `ends on ${lastDay}. ${endingNote(plan, lastDay)}`}
        </li>
      ))}
    </ul>
  );
}
