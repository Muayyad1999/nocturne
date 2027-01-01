/**
 * Deposits: a customer's money in our drawer, and how each one ends.
 *
 * Somebody takes a router home and leaves 50,000 for it. It is not a payment
 * and pays no bill, and the forms here say what it is held **for** before
 * anything else. It ends given back, with who gave it and when, or kept, with
 * a reason: then it is ours from that day, and stands on account until it is
 * set against a bill for the router. Neither is a refund. An end that was
 * written down by mistake is taken back, and the deposit says that too.
 */

import { useState } from 'react';
import type { Customer, Deposit } from '@/api/types/isp';
import { Button } from '@/design/Button';
import { Combobox } from '@/design/Combobox';
import { Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Textarea } from '@/design/Textarea';
import { toast } from '@/design/Toast';
import { AmountField } from './AmountField';
import { named } from './bidi';
import { dayStart, dayText, notYet } from './calendar';
import {
  useCalendar,
  useCurrencies,
  useCustomers,
  useGiveBackDeposit,
  useKeepDeposit,
  useReopenDeposit,
  useTakeDeposit,
  useVoidDeposit,
} from './data';
import { digitsOf, formatMoney, parseAmount } from './money';
import { Refused } from './Refused';
import { lastMethod, remember } from './remembered';
import styles from './isp.module.css';

const PICKER = 500;

/** A day somebody typed: empty is now, and what is no date is said. */
function useDay() {
  const calendar = useCalendar();
  const [text, setText] = useState('');
  const at = dayStart(text, calendar);
  const problem =
    text.trim() !== '' && at === null ? 'That is not a date.' : notYet(at, Date.now());
  const today = calendar === null ? '' : dayText(Date.now(), calendar);
  return {
    at,
    /** What was typed is no day this can have happened on. */
    unread: problem !== undefined,
    today,
    field: (label: string) => (
      <Field
        label={label}
        error={problem}
        hint={today === '' ? 'Empty is now.' : `Empty is now: today is ${today}.`}
      >
        <Input type="date" value={text} onChange={(event) => setText(event.target.value)} />
      </Field>
    ),
  };
}

export function TakeDepositDialog({
  open,
  ...rest
}: {
  open: boolean;
  /** Fixed when it is opened from a customer. */
  customer?: Pick<Customer, 'id' | 'name' | 'currency'>;
  onClose: () => void;
}) {
  return open ? <TakeDeposit {...rest} /> : null;
}

function TakeDeposit({
  customer,
  onClose,
}: {
  customer?: Pick<Customer, 'id' | 'name' | 'currency'>;
  onClose: () => void;
}) {
  const currencies = useCurrencies().data ?? [];
  const take = useTakeDeposit();
  const picker = useCustomers(customer ? { limit: 1 } : { limit: PICKER });
  const day = useDay();

  const [who, setWho] = useState<string | null>(customer?.id ?? null);
  const [amount, setAmount] = useState('');
  const [picked, setPicked] = useState<string | null>(null);
  const [heldFor, setHeldFor] = useState('');
  const [method, setMethod] = useState(lastMethod);
  const [takenBy, setTakenBy] = useState('');
  const [note, setNote] = useState('');

  const currency =
    picked ??
    customer?.currency ??
    picker.data?.customers.find((row) => row.id === who)?.currency ??
    currencies[0]?.code ??
    '';
  const digits = digitsOf(currencies, currency);
  const parsed = digits === undefined ? null : parseAmount(amount, currency, digits);
  const given = parsed?.ok && parsed.amount.minor > 0 ? parsed.amount.input : null;

  const submit = (dateConfirmed = false) => {
    if (who === null || given === null) return;
    take.mutate(
      {
        customer_id: who,
        amount: given,
        held_for: heldFor.trim(),
        method: method.trim(),
        ...(takenBy.trim() === '' ? {} : { taken_by: takenBy.trim() }),
        ...(note.trim() === '' ? {} : { note: note.trim() }),
        ...(day.at === null ? {} : { at: day.at }),
        ...(dateConfirmed ? { date_confirmed: true } : {}),
      },
      {
        onSuccess: (deposit) => {
          remember(method.trim(), null, day.today);
          toast.success(`${deposit.number}: ${formatMoney(deposit.amount)} is held for them`, {
            description: 'It pays no bill and is in no revenue until it is given back or kept.',
          });
          onClose();
        },
      },
    );
  };

  return (
    <Dialog
      open
      onClose={onClose}
      size="md"
      title={customer ? `Take a deposit from ${named(customer.name)}` : 'Take a deposit'}
      description="Their money, which we hold for something they have of ours. It is no payment: it pays no bill, and is in no balance and no revenue."
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            loading={take.isPending}
            disabled={who === null || given === null || method.trim() === '' || day.unread}
            onClick={() => submit()}
          >
            Take it
          </Button>
        </>
      }
    >
      <div className={styles.form}>
        <Refused error={take.error} onDateRight={() => submit(true)} pending={take.isPending} />
        {customer === undefined && (
          <Field label="Customer" required>
            <Combobox
              value={who}
              onChange={setWho}
              placeholder="Search by name or code"
              options={(picker.data?.customers ?? []).map((row) => ({
                value: row.id,
                label: row.name,
                description: [row.code, row.currency].filter(Boolean).join(' · '),
              }))}
            />
          </Field>
        )}
        <AmountField
          label="Amount left"
          required
          autoFocus={customer !== undefined}
          value={amount}
          onChange={setAmount}
          currency={currency}
          onCurrencyChange={setPicked}
          currencies={currencies}
          error={
            parsed?.ok && parsed.amount.minor <= 0 ? 'A deposit is more than nothing.' : undefined
          }
        />
        <Field label="Held for" hint="What they have of ours: a router, a dish.">
          <Input
            value={heldFor}
            placeholder="Router"
            onChange={(event) => setHeldFor(event.target.value)}
          />
        </Field>
        <div className={styles.pair}>
          <Field label="How it came in" required hint="It goes back out of the same drawer.">
            <Input
              value={method}
              placeholder="cash"
              onChange={(event) => setMethod(event.target.value)}
            />
          </Field>
          <Field label="Taken by">
            <Input value={takenBy} onChange={(event) => setTakenBy(event.target.value)} />
          </Field>
        </div>
        {day.field('Day it was left')}
        <Field label="Note">
          <Textarea rows={2} value={note} onChange={(event) => setNote(event.target.value)} />
        </Field>
      </div>
    </Dialog>
  );
}

/** What is being done to one deposit. */
export type DepositStep = 'give_back' | 'keep' | 'reopen' | 'void';

export function DepositDialog({
  step,
  deposit,
  onClose,
}: {
  step: DepositStep | null;
  deposit: Deposit | null;
  onClose: () => void;
}) {
  if (step === null || deposit === null) return null;
  const key = `${deposit.id} ${step}`;
  switch (step) {
    case 'give_back':
      return <GiveBack key={key} deposit={deposit} onClose={onClose} />;
    case 'keep':
      return <Keep key={key} deposit={deposit} onClose={onClose} />;
    default:
      return <Undo key={key} deposit={deposit} reopening={step === 'reopen'} onClose={onClose} />;
  }
}

interface StepProps {
  deposit: Deposit;
  onClose: () => void;
}

function GiveBack({ deposit, onClose }: StepProps) {
  const giveBack = useGiveBackDeposit();
  const day = useDay();
  const [by, setBy] = useState('');
  const [note, setNote] = useState('');
  const amount = formatMoney(deposit.amount);

  const submit = (dateConfirmed = false) =>
    giveBack.mutate(
      {
        id: deposit.id,
        ...(day.at === null ? {} : { at: day.at }),
        ...(by.trim() === '' ? {} : { by: by.trim() }),
        ...(note.trim() === '' ? {} : { note: note.trim() }),
        ...(dateConfirmed ? { date_confirmed: true } : {}),
      },
      {
        onSuccess: () => {
          toast.success(`${deposit.number}: ${amount} was given back`);
          onClose();
        },
      },
    );

  return (
    <Dialog
      open
      onClose={onClose}
      size="sm"
      title={`Give back ${deposit.number}`}
      description={`${amount} goes back to them${deposit.held_for === '' ? '' : `, left for: ${named(deposit.held_for)}`}. It was never ours, so nothing is taken off what was received.`}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            loading={giveBack.isPending}
            disabled={day.unread}
            onClick={() => submit()}
          >
            It was given back
          </Button>
        </>
      }
    >
      <div className={styles.form}>
        <Refused
          error={giveBack.error}
          onDateRight={() => submit(true)}
          pending={giveBack.isPending}
        />
        <Field label="Given back by">
          <Input data-autofocus value={by} onChange={(event) => setBy(event.target.value)} />
        </Field>
        {day.field('Day it was given back')}
        <Field label="Note">
          <Input
            value={note}
            placeholder="The router came back in one piece"
            onChange={(event) => setNote(event.target.value)}
          />
        </Field>
      </div>
    </Dialog>
  );
}

function Keep({ deposit, onClose }: StepProps) {
  const keep = useKeepDeposit();
  const day = useDay();
  const [reason, setReason] = useState('');
  const amount = formatMoney(deposit.amount);

  const submit = (dateConfirmed = false) =>
    keep.mutate(
      {
        id: deposit.id,
        reason: reason.trim(),
        ...(day.at === null ? {} : { at: day.at }),
        ...(dateConfirmed ? { date_confirmed: true } : {}),
      },
      {
        onSuccess: () => {
          toast.success(`${deposit.number}: ${amount} is ours now, and on their account`, {
            description: 'Set it against a bill for what it was held for.',
          });
          onClose();
        },
      },
    );

  return (
    <Dialog
      open
      onClose={onClose}
      size="sm"
      title={`Keep ${deposit.number}`}
      description={`${amount} becomes ours, for what did not come back. It counts as received on that day, and stands on their account until it is set against a bill.`}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="danger"
            loading={keep.isPending}
            disabled={reason.trim() === '' || day.unread}
            onClick={() => submit()}
          >
            Keep it
          </Button>
        </>
      }
    >
      <div className={styles.form}>
        <Refused error={keep.error} onDateRight={() => submit(true)} pending={keep.isPending} />
        <Field label="Reason" required hint="It was their money, and they will ask.">
          <Textarea
            data-autofocus
            rows={2}
            value={reason}
            placeholder="The router was lost"
            onChange={(event) => setReason(event.target.value)}
          />
        </Field>
        {day.field('Day it was kept')}
      </div>
    </Dialog>
  );
}

/** Takes back how it ended, or says it was never left here at all. */
function Undo({ deposit, reopening, onClose }: StepProps & { reopening: boolean }) {
  const reopen = useReopenDeposit();
  const voidIt = useVoidDeposit();
  const [reason, setReason] = useState('');
  const pending = reopen.isPending || voidIt.isPending;
  const params = { id: deposit.id, reason: reason.trim() };
  const kept = deposit.state === 'kept';

  return (
    <Dialog
      open
      onClose={onClose}
      size="sm"
      title={
        reopening
          ? `${deposit.number} was not ${kept ? 'kept' : 'given back'}`
          : `Void ${deposit.number}`
      }
      description={
        reopening
          ? kept
            ? 'The deposit is held again, and the payment it became is void: what it paid is owed again.'
            : 'The deposit is held again: the money is still in the drawer.'
          : 'For a deposit that was written down and never left here. The record is kept, with the reason.'
      }
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant={reopening ? 'primary' : 'danger'}
            loading={pending}
            disabled={reason.trim() === ''}
            onClick={() => {
              if (reopening) {
                reopen.mutate(params, {
                  onSuccess: () => {
                    toast.success(`${deposit.number} is held again`);
                    onClose();
                  },
                });
              } else {
                voidIt.mutate(params, {
                  onSuccess: () => {
                    toast.success(`${deposit.number} is void and the record is kept`);
                    onClose();
                  },
                });
              }
            }}
          >
            {reopening ? 'Hold it again' : 'Void it'}
          </Button>
        </>
      }
    >
      <div className={styles.form}>
        <Refused error={reopening ? reopen.error : voidIt.error} />
        <Field label="Reason" required>
          <Textarea
            data-autofocus
            rows={2}
            value={reason}
            placeholder={reopening ? 'Pressed on the wrong one' : 'Recorded twice'}
            onChange={(event) => setReason(event.target.value)}
          />
        </Field>
      </div>
    </Dialog>
  );
}
