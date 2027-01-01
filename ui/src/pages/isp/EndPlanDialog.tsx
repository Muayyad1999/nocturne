/**
 * Giving a plan its last day, and taking it back.
 *
 * The question this replaces said "the subscription stops being billed from
 * the date it ends" and had no date in it: a plan could only end at the
 * moment the button was pressed, and what it owed for the days since the last
 * bill was mentioned nowhere. So:
 *
 * * **the last day is asked for**, today unless somebody says otherwise. It
 *   may be a day still to come, and the plan goes on until then;
 * * **what that leaves to settle is said before it is done**, and offered to
 *   be settled right after it ({@link Settle});
 * * **a plan that never ran is not ended but taken back**: it had no first
 *   day, so it has no last one, and it charges nothing;
 * * **an end that was named by mistake can be taken back**, from the row it
 *   stands in. The engine says when it cannot, and which days that leaves on
 *   no terms when the account had been closed from before these began: the
 *   terms before them are offered those days.
 *
 * Nothing here is sent to a device, and the way to their port stands beside
 * the sentence that says so.
 */

import { useState } from 'react';
import type {
  BetweenTerms,
  Customer,
  Day,
  EndedSubscription,
  Standing,
  SubscriptionRow,
} from '@/api/types/isp';
import { useDayInDoubt } from '@/app/ClockBand';
import { Button } from '@/design/Button';
import { Checkbox } from '@/design/Checkbox';
import { Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { toast } from '@/design/Toast';
import { dayStart } from './calendar';
import { endingNote, leftToSettle, othersGoOn, sentence, sentences } from './closing';
import { useEndSubscription } from './data';
import { PortNote } from './PortNote';
import { Refused } from './Refused';
import { Settle } from './Settle';
import styles from './isp.module.css';

export interface EndPlanDialogProps {
  /** The plan to end, or one that has an end to take back. Null while closed. */
  plan: SubscriptionRow | null;
  /** The last day these terms can get back: others begin after it. */
  until?: Day | null;
  customer: Customer;
  billing: Standing;
  onClose: () => void;
  onOpenInvoice: (id: string) => void;
}

/**
 * A dialog of its own each time it opens. What the last plan left to settle
 * is then gone with it, instead of standing there for the moment it takes to
 * empty a form.
 */
export function EndPlanDialog({ plan, ...rest }: EndPlanDialogProps) {
  return plan === null ? null : <EndPlan key={plan.id} plan={plan} {...rest} />;
}

function EndPlan({
  plan,
  until = null,
  customer,
  billing,
  onClose,
  onOpenInvoice,
}: EndPlanDialogProps & { plan: SubscriptionRow }) {
  const end = useEndSubscription();
  const inDoubt = useDayInDoubt();
  const [lastDay, setLastDay] = useState(plan.last_day ?? (inDoubt ? '' : billing.today));
  // One that has not begun cannot have had a last day yet.
  const [neverRan, setNeverRan] = useState(plan.first_day > billing.today);
  const [reason, setReason] = useState('');
  const [ended, setEnded] = useState<EndedSubscription | null>(null);
  const [between, setBetween] = useState<BetweenTerms | null>(null);

  const standing = billing.plans.find((row) => row.subscription_id === plan.id);
  /** Nothing of it is on a bill, so nobody would be left with a bill for a plan that never was. */
  const canBeTakenBack =
    plan.first_day > billing.today || (standing !== undefined && standing.billed_to === null);
  const typed = lastDay.trim();
  const problem =
    typed === '' || neverRan
      ? null
      : dayStart(typed, 0) === null
        ? 'That is not a date.'
        : typed < plan.first_day
          ? `Its first day is ${plan.first_day}, so its last cannot be before it.`
          : null;

  const goOn = (id: string, name: string) => {
    end.mutate(
      { id, undo: true },
      {
        onSuccess: (answer) => {
          const gone = answer.taken_back.map((terms) => terms.tariff_name);
          const notes = [
            ...(gone.length > 0 ? [`${gone.join(', ')} was to follow it, and is taken back.`] : []),
            ...answer.warnings,
          ];
          (answer.warnings.length > 0 ? toast.warning : toast.success)(
            answer.state === 'ended'
              ? `The ${name} terms have their days back`
              : `The ${name} plan goes on`,
            notes.length > 0 ? { description: sentences(notes) } : undefined,
          );
          if (answer.between) setBetween(answer.between);
          else onClose();
        },
      },
    );
  };

  const submit = () => {
    end.mutate(
      {
        id: plan.id,
        ...(neverRan ? { ended_at: plan.started_at } : { last_day: typed }),
        ...(reason.trim() === '' ? {} : { reason: reason.trim() }),
      },
      {
        onSuccess: (answer) => {
          if (
            leftToSettle([answer.closing]) ||
            answer.taken_back.length > 0 ||
            answer.warnings.length > 0
          ) {
            setEnded(answer);
            return;
          }
          toast.success(endedTitle(plan.tariff_name, answer, billing.today));
          onClose();
        },
      },
    );
  };

  const openInvoice = (id: string) => {
    onClose();
    onOpenInvoice(id);
  };

  if (ended) {
    return (
      <Dialog
        open
        onClose={onClose}
        size="md"
        title={endedTitle(plan.tariff_name, ended, billing.today)}
        description="The plan has its last day. This is what it leaves to settle."
        footer={
          // The button that was pressed is gone with the form: the focus goes
          // to the next step, and here when there is none.
          <Button autoFocus={ended.closing.unbilled === null} onClick={onClose}>
            Done
          </Button>
        }
      >
        <div className={styles.form}>
          {ended.warnings.map((warning) => (
            <p key={warning} className={styles.warning}>
              {sentence(warning)}
            </p>
          ))}
          {ended.taken_back.map((terms) => (
            <p key={terms.id} className={styles.note}>
              {terms.tariff_name} was to follow it and is taken back: the plan ended before those
              terms began.
            </p>
          ))}
          <Settle
            customer={customer}
            closings={[ended.closing]}
            othersGoOn={othersGoOn(billing, [plan.id])}
            onOpenInvoice={openInvoice}
          />
          <PortNote service={customer.service} />
        </div>
      </Dialog>
    );
  }

  if (between) {
    return (
      <Dialog
        open
        onClose={onClose}
        size="md"
        title={betweenTitle(between)}
        description="The plan goes on, but its earlier terms still end on the day that was named before."
        footer={
          <>
            <Button onClick={onClose}>Leave them out</Button>
            <Button
              variant="primary"
              autoFocus
              loading={end.isPending}
              onClick={() => goOn(between.subscription_id, between.tariff_name)}
            >
              Give them back
            </Button>
          </>
        }
      >
        <div className={styles.form}>
          <Refused error={end.error} />
          <p className={styles.note}>
            {between.first_day === between.last_day
              ? `Nothing is charged for ${between.first_day}.`
              : `Nothing is charged for ${between.first_day} to ${between.last_day}.`}{' '}
            If they had the service then, give the {between.tariff_name} terms those days back: they
            count until {between.last_day}, and the later terms go on as they are.
          </p>
        </div>
      </Dialog>
    );
  }

  if (plan.state === 'ended') {
    return (
      <Dialog
        open
        onClose={onClose}
        size="md"
        title={
          until === null
            ? `Let the ${plan.tariff_name} plan go on?`
            : `Give the ${plan.tariff_name} terms their days back?`
        }
        description={
          until === null
            ? 'Its end is taken back, as if no last day had been named: the plan goes on at the terms agreed, and the days since are billed like any others.'
            : `They count until ${until} again, and the days since are billed like any others. The terms that begin after it go on as they are.`
        }
        footer={
          <>
            <Button onClick={onClose}>Cancel</Button>
            <Button
              variant="primary"
              data-autofocus
              loading={end.isPending}
              onClick={() => goOn(plan.id, plan.tariff_name)}
            >
              {until === null ? 'Let it go on' : 'Give them back'}
            </Button>
          </>
        }
      >
        <div className={styles.form}>
          <Refused error={end.error} />
          <p className={styles.note}>
            {plan.last_day === null
              ? `It was to begin on ${plan.first_day} and was taken back`
              : `It ended on ${plan.last_day}`}
            {plan.end_reason === '' ? '.' : `: ${plan.end_reason}.`} A final bill that was made for
            it stays as it is.
          </p>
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
      title={`End the ${plan.tariff_name} plan`}
      description="It is charged up to and including its last day, and for nothing after it. Bills already issued are untouched, and nothing is sent to a device."
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            loading={end.isPending}
            disabled={!neverRan && (typed === '' || problem !== null)}
            onClick={submit}
          >
            {neverRan ? 'Take it back' : 'End it'}
          </Button>
        </>
      }
    >
      <div className={styles.form}>
        <Refused error={end.error} />

        {plan.last_day !== null && (
          <div className={styles.inlineGroup}>
            <p className={styles.note}>
              It ends on {plan.last_day} as things stand
              {plan.end_reason === '' ? '.' : `: ${plan.end_reason}.`}
            </p>
            <Button
              size="sm"
              loading={end.isPending && end.variables?.undo === true}
              onClick={() => goOn(plan.id, plan.tariff_name)}
            >
              Take that back
            </Button>
          </div>
        )}

        <Field
          label="Last day"
          required
          error={problem ?? undefined}
          hint={`${
            inDoubt
              ? 'The computer’s date is in doubt (see the top of the page), so type the day.'
              : `Today is ${billing.today}.`
          } It may be a day still to come: the plan goes on until then.`}
        >
          <Input
            type="date"
            data-autofocus
            value={neverRan ? '' : lastDay}
            disabled={neverRan}
            min={plan.first_day}
            onChange={(event) => setLastDay(event.target.value)}
          />
        </Field>

        {canBeTakenBack && (
          <Checkbox checked={neverRan} onChange={(event) => setNeverRan(event.target.checked)}>
            It never ran: take it back and charge nothing for it
          </Checkbox>
        )}

        {!neverRan && standing && typed !== '' && problem === null && (
          <p className={styles.note} role="status">
            {endingNote(standing, typed)}
          </p>
        )}

        <Field label="Reason" hint="Kept with the plan, for whoever asks later.">
          <Input value={reason} onChange={(event) => setReason(event.target.value)} />
        </Field>

        <PortNote service={customer.service} />
      </div>
    </Dialog>
  );
}

function betweenTitle({ days }: BetweenTerms): string {
  return days === 1 ? 'One day is on no terms' : `${days} days are on no terms`;
}

function endedTitle(name: string, ended: EndedSubscription, today: string): string {
  const { last_day: last } = ended.closing;
  if (last === null) return `The ${name} plan was taken back`;
  return last > today ? `The ${name} plan ends on ${last}` : `The ${name} plan ended on ${last}`;
}
