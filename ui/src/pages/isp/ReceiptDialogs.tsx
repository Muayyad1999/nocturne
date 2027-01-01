/**
 * What can be done with money that is in the books already: set it against a
 * bill, take it off one again, and void a receipt that was wrong.
 *
 * Setting money on account against a bill moves nothing in any day's cash:
 * the money came in on the day it came, and only what it pays is new. The
 * same table as on a new payment says what goes where before it is done
 * ({@link BillSplit}).
 *
 * Taking it off a bill and voiding the payment are two different things and
 * say so. After the first the money is still ours and stands on account; the
 * second says it was never received, and everything it paid is owed again.
 */

import { useState } from 'react';
import type { Payment, Settlement, SettleParams } from '@/api/types/isp';
import { Button } from '@/design/Button';
import { Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { RadioGroup } from '@/design/RadioGroup';
import { Select } from '@/design/Select';
import { Skeleton } from '@/design/Skeleton';
import { Textarea } from '@/design/Textarea';
import { toast } from '@/design/Toast';
import { AmountField } from './AmountField';
import { named } from './bidi';
import { BillSplit } from './BillSplit';
import { dayText } from './calendar';
import { sentences } from './closing';
import {
  useCalendar,
  useCurrencies,
  useCustomer,
  usePaymentPreview,
  useSettlePayment,
  useSettlePreview,
  useTakeBackPayment,
  useVoidPayment,
} from './data';
import { amountText, digitsOf, formatMoney, isZero, parseAmount } from './money';
import { RateField } from './RateField';
import {
  amountIn,
  chosenBills,
  conversionOf,
  paysText,
  rateDraft,
  receiptName,
  settlesOf,
  standing,
  toggled,
  type Chosen,
} from './receipts';
import { Refused } from './Refused';
import { rateOfToday, remember } from './remembered';
import { useSettled } from './settled';
import styles from './isp.module.css';

const TYPING_MS = 250;

export interface SettleTarget {
  customer_id: string;
  customer_name: string;
  /** One receipt. Left out: all they have on account. */
  payment?: Payment;
}

/** Money on account against their bills, in whole or in part. */
export function SettleDialog({
  target,
  onClose,
}: {
  target: SettleTarget | null;
  onClose: () => void;
}) {
  return target === null ? null : (
    <SettleMoney
      key={`${target.customer_id} ${target.payment?.id ?? ''}`}
      target={target}
      onClose={onClose}
    />
  );
}

function SettleMoney({ target, onClose }: { target: SettleTarget; onClose: () => void }) {
  const { payment } = target;
  const currencies = useCurrencies().data ?? [];
  const calendar = useCalendar();
  const settle = useSettlePayment();
  const reading = !settle.isPending && !settle.isSuccess;

  const [chosen, setChosen] = useState<Chosen>('all');
  const [picked, setPicked] = useState<string | null>(null);
  const [amount, setAmount] = useState<string | null>(null);
  const [rateText, setRateText] = useState<string | null>(null);
  const [turned, setTurned] = useState(false);

  // What they have on account, and in which currencies.
  const detail = useCustomer(payment ? null : target.customer_id, 1);
  const held = payment ? [payment.on_account] : (detail.data?.balance.on_account ?? []);
  const open = usePaymentPreview(
    { customer_id: target.customer_id, settles: 'oldest_first' },
    reading,
  );
  const bills = open.data?.split ?? [];
  const billed = bills[0]?.outstanding.currency ?? null;
  // Their own currency before another: that money needs no rate.
  const money =
    (picked === null ? null : amountIn(held, picked)) ??
    (billed === null ? null : amountIn(held, billed)) ??
    held.find((one) => !isZero(one)) ??
    null;
  const currency = money?.currency ?? '';

  const today = calendar === null ? '' : dayText(Date.now(), calendar);
  const needsRate = billed !== null && money !== null && currency !== billed;
  const rate = needsRate
    ? rateDraft(
        billed,
        currency,
        { text: rateText, turned },
        rateOfToday(billed, currency, today),
        currencies,
      )
    : null;
  const conversion = conversionOf(rate);

  const digits = digitsOf(currencies, currency);
  const typed =
    amount === null || digits === undefined ? null : parseAmount(amount, currency, digits);
  const settles = settlesOf(chosen, bills);
  const params: SettleParams | null =
    money === null ||
    !settles ||
    (amount !== null && !(typed?.ok && typed.amount.minor > 0)) ||
    (needsRate && !conversion)
      ? null
      : {
          ...(payment ? { id: payment.id } : { customer_id: target.customer_id }),
          currency,
          settles,
          ...(typed?.ok ? { amount: typed.amount.input } : {}),
          ...(conversion ? { conversion } : {}),
        };
  const asked = useSettled(params, amount === null && rateText === null ? 0 : TYPING_MS);
  const preview = useSettlePreview(asked, reading);
  const worked = asked !== null && preview.data && !preview.isError ? preview.data : null;
  const used = worked === null ? null : worked.on_account.minor - worked.left.minor;

  const submit = () => {
    if (params === null) return;
    settle.mutate(
      { ...params, dry_run: false },
      {
        onSuccess: (answer) => {
          if (rate && conversion) {
            remember('', { from: rate.from, to: rate.to, text: rate.text, day: today }, today);
          }
          toast.success(`The money now pays ${paysText(answer.split)}`, {
            description: [
              isZero(answer.left)
                ? 'Nothing is left on account.'
                : `${formatMoney(answer.left)} is still on account.`,
              sentences(answer.warnings),
            ]
              .filter((part) => part !== '')
              .join(' '),
          });
          onClose();
        },
      },
    );
  };

  const loaded = open.data !== undefined && (payment !== undefined || detail.data !== undefined);
  const refusal =
    settle.error ?? open.error ?? detail.error ?? (asked === null ? null : preview.error);

  return (
    <Dialog
      open
      onClose={onClose}
      size="lg"
      title={
        payment
          ? `Set ${receiptName(payment, dayText(payment.at, calendar))} against their bills`
          : `Set ${named(target.customer_name)}’s money against their bills`
      }
      description="It came in already, so no day’s cash changes: only what it pays does. It can be taken off a bill again, with a reason."
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            loading={settle.isPending}
            disabled={worked === null || preview.isFetching || used === 0}
            onClick={submit}
          >
            Set it against {chosenBills(chosen, bills).length === 1 ? 'the bill' : 'the bills'}
          </Button>
        </>
      }
    >
      <div className={styles.form}>
        <Refused error={refusal} />
        {!loaded ? (
          refusal ? null : <Skeleton shape="block" height={160} />
        ) : money === null ? (
          <p className={styles.note}>They have no money on account.</p>
        ) : bills.length === 0 ? (
          <p className={styles.note}>
            They owe nothing, so there is no bill to set {formatMoney(money)} against. It waits on
            account for the next one.
          </p>
        ) : (
          <div className={styles.split}>
            <div className={styles.form}>
              {held.filter((one) => !isZero(one)).length > 1 && (
                <Field label="Which money">
                  <Select
                    value={currency}
                    onChange={(event) => {
                      setPicked(event.target.value);
                      setAmount(null);
                      setRateText(null);
                      setTurned(false);
                    }}
                    options={held
                      .filter((one) => !isZero(one))
                      .map((one) => ({ value: one.currency, label: formatMoney(one) }))}
                  />
                </Field>
              )}
              <AmountField
                label="How much of it"
                value={amount ?? amountText(money)}
                onChange={(value) => {
                  setAmount(value);
                  settle.reset();
                }}
                currency={currency}
                currencies={currencies}
                hint={`${formatMoney(money)} is on account. Nothing is used beyond what the bills need.`}
              />
              {rate && billed !== null && (
                <RateField
                  rate={rate}
                  bills={billed}
                  money={currency}
                  onChange={(text) => {
                    setRateText(text);
                    settle.reset();
                  }}
                  onTurn={() => {
                    setTurned(!turned);
                    setRateText('');
                  }}
                />
              )}
            </div>
            <div className={styles.form} role="group" aria-label="What it pays">
              <BillSplit
                bills={bills}
                split={worked?.split ?? null}
                chosen={chosen}
                left={null}
                onToggle={(id) => {
                  setChosen(toggled(chosen, bills, id));
                  settle.reset();
                }}
              />
              {worked && (
                <p className={styles.note}>
                  {isZero(worked.left)
                    ? 'Nothing is left on account.'
                    : `${formatMoney(worked.left)} stays on account.`}
                </p>
              )}
            </div>
          </div>
        )}
      </div>
    </Dialog>
  );
}

/** Takes money off a bill again. It stays received. */
export function TakeBackDialog({
  payment,
  settlement = null,
  onClose,
}: {
  payment: Payment | null;
  /** The one it is opened on. Without it, every bill it stands against is offered. */
  settlement?: Settlement | null;
  onClose: () => void;
}) {
  return payment === null ? null : (
    <TakeBack
      key={`${payment.id} ${settlement?.id ?? ''}`}
      payment={payment}
      settlement={settlement}
      onClose={onClose}
    />
  );
}

const ALL = '';

function TakeBack({
  payment,
  settlement,
  onClose,
}: {
  payment: Payment;
  settlement: Settlement | null;
  onClose: () => void;
}) {
  const calendar = useCalendar();
  const takeBack = useTakeBackPayment();
  // As it stood when this opened: the list behind is read again while it is saved.
  const [stands] = useState(() => standing(payment));
  const [which, setWhich] = useState(settlement?.id ?? (stands.length === 1 ? (stands[0]?.id ?? ALL) : ALL));
  const [reason, setReason] = useState('');
  const name = receiptName(payment, dayText(payment.at, calendar));
  const one = stands.find((each) => each.id === which);

  return (
    <Dialog
      open
      onClose={onClose}
      size="sm"
      title={
        one ? `Take ${name} off ${one.invoice_number ?? 'the bill'}` : `Take ${name} off its bills`
      }
      description="The money stays received and stands on account again, where it can be set against another bill. What it paid here is owed again."
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            loading={takeBack.isPending}
            disabled={reason.trim() === ''}
            onClick={() =>
              takeBack.mutate(
                {
                  id: payment.id,
                  ...(which === ALL ? {} : { settlement_id: which }),
                  reason: reason.trim(),
                },
                {
                  onSuccess: (answer) => {
                    toast.success(
                      `${formatMoney(answer.payment.on_account)} of ${name} is on account now`,
                      {
                        description: answer.invoices
                          .map(
                            (invoice) =>
                              `${formatMoney(invoice.outstanding)} is owed on ${invoice.number ?? 'that bill'} again.`,
                          )
                          .join(' '),
                      },
                    );
                    onClose();
                  },
                },
              )
            }
          >
            Take it off
          </Button>
        </>
      }
    >
      <div className={styles.form}>
        <Refused error={takeBack.error} />
        {settlement === null && stands.length > 1 && (
          <Field label="Off which bill">
            <RadioGroup
              value={which}
              onChange={setWhich}
              options={[
                { value: ALL, label: 'All of them' },
                ...stands.map((each) => ({
                  value: each.id,
                  label: `${each.invoice_number ?? 'a bill'}: ${formatMoney(each.settled)}`,
                })),
              ]}
            />
          </Field>
        )}
        <Field label="Reason" required hint="Kept with the payment and with the bill.">
          <Textarea
            data-autofocus
            rows={2}
            value={reason}
            placeholder="Meant for another month"
            onChange={(event) => setReason(event.target.value)}
          />
        </Field>
      </div>
    </Dialog>
  );
}

export function VoidPaymentDialog({
  payment,
  onClose,
}: {
  payment: Payment | null;
  onClose: () => void;
}) {
  return payment === null ? null : (
    <VoidPayment key={payment.id} payment={payment} onClose={onClose} />
  );
}

function VoidPayment({ payment: given, onClose }: { payment: Payment; onClose: () => void }) {
  const calendar = useCalendar();
  const voidIt = useVoidPayment();
  const [payment] = useState(given);
  const [reason, setReason] = useState('');
  const stands = standing(payment);
  const name = receiptName(payment, dayText(payment.at, calendar));

  return (
    <Dialog
      open
      onClose={onClose}
      size="sm"
      title={`Void ${name}`}
      description="For money that was never received. The record is kept, with the reason, and everything it paid is owed again."
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="danger"
            loading={voidIt.isPending}
            disabled={reason.trim() === ''}
            onClick={() =>
              voidIt.mutate(
                { id: payment.id, reason: reason.trim() },
                {
                  onSuccess: () => {
                    toast.success('The payment is void and the record is kept', {
                      ...(payment.deposit_id === null
                        ? {}
                        : { description: 'It had been a deposit, and is held as one again.' }),
                    });
                    onClose();
                  },
                },
              )
            }
          >
            Void it
          </Button>
        </>
      }
    >
      <div className={styles.form}>
        <Refused error={voidIt.error} />
        {stands.length > 0 && (
          <p className={styles.note}>
            Owed again:{' '}
            {stands
              .map((each) => `${formatMoney(each.settled)} on ${each.invoice_number ?? 'a bill'}`)
              .join(', ')}
            . If the money did come and only the bill is the wrong one, take it off that bill
            instead: then it stays received.
          </p>
        )}
        {payment.deposit_id !== null && (
          <p className={styles.note}>This money was a deposit, and becomes one again.</p>
        )}
        <Field label="Reason" required hint="This is what the trail will say happened.">
          <Textarea
            data-autofocus
            rows={3}
            value={reason}
            onChange={(event) => setReason(event.target.value)}
            placeholder="Recorded twice"
          />
        </Field>
      </div>
    </Dialog>
  );
}
