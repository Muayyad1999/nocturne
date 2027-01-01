/**
 * Recording a payment: what was actually received.
 *
 * Nothing else in this feature can make an invoice look paid, so this is the
 * only way money ever enters the ledger — and the figures here are what the
 * person taking the money says they took, not a calculation.
 *
 * One act of paying is one payment, whatever it is for. Somebody brings
 * 75,000 dinars for three months: that is one receipt with one number, and
 * beside the form stands which bills it pays and how much of each, before
 * anything is written ({@link BillSplit}). Where a bill is open the money goes
 * to bills, the longest due first; that it stands on account instead is a
 * choice somebody makes here, by ticking none. Opened from one bill, it is for
 * that one.
 *
 * What does not have to be typed is there: what the ticked bills come to, in
 * the currency that is being handed over and at the rate that was typed, so
 * that nobody needs a calculator to say how many dinars a 25 dollar bill is;
 * the way the last payment came in; the rate typed earlier today
 * (`remembered.ts`). Each is only what stands in the field, and what is typed
 * over it is what is recorded.
 *
 * A rate belongs to money that pays a bill in another currency
 * ({@link RateField}). Money on account is kept in the currency it arrived in;
 * there is nothing to convert it towards yet.
 */

import { useId, useState } from 'react';
import type { InvoiceView, PaymentInput } from '@/api/types/isp';
import { Button } from '@/design/Button';
import { Combobox } from '@/design/Combobox';
import { Dialog } from '@/design/Dialog';
import { ErrorState } from '@/design/ErrorState';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Skeleton } from '@/design/Skeleton';
import { Textarea } from '@/design/Textarea';
import { toast } from '@/design/Toast';
import { formatCount } from '@/lib/format';
import { AmountField } from './AmountField';
import { named } from './bidi';
import { BillSplit } from './BillSplit';
import { dayStart, dayText, notYet, offsetName } from './calendar';
import { sentences } from './closing';
import {
  useCalendar,
  useCurrencies,
  useCustomers,
  usePaymentPreview,
  usePaymentTotals,
  useRecordPayment,
} from './data';
import { amountText, digitsOf, formatMoney, parseAmount } from './money';
import { RateField } from './RateField';
import {
  chosenBills,
  conversionOf,
  paysText,
  rateDraft,
  settlesOf,
  toggled,
  type Chosen,
} from './receipts';
import { Refused } from './Refused';
import { lastMethod, rateOfToday, remember } from './remembered';
import { useSettled } from './settled';
import styles from './isp.module.css';

/** How many customers the picker holds. Beyond this, use the customer's own page. */
const PICKER = 500;
/** How long the typing has to stand still before the split is worked out again. */
const TYPING_MS = 250;

export interface PaymentDialogProps {
  open: boolean;
  onClose: () => void;
  /** Fixed when the dialog is opened from a customer or an invoice. */
  customerId?: string;
  /** Fixed when it is opened from an invoice. */
  invoice?: InvoiceView;
  /** The customer's own currency, when it is known without asking. */
  defaultCurrency?: string;
}

/**
 * A form of its own each time it opens. The invoice it was opened on is read
 * again while the payment is being recorded, and comes back changed before the
 * answer does (`opening.ts`), so what it was given counts once.
 */
export function PaymentDialog({ open, ...rest }: PaymentDialogProps) {
  return open ? <Payment {...rest} /> : null;
}

function Payment({
  onClose,
  customerId,
  invoice,
  defaultCurrency,
}: Omit<PaymentDialogProps, 'open'>) {
  const currencies = useCurrencies().data ?? [];
  const calendar = useCalendar();
  const record = useRecordPayment();
  const ways = usePaymentTotals({}).data;
  const waysId = useId();
  const peopleId = useId();

  const [customer, setCustomer] = useState<string | null>(customerId ?? null);
  const [chosen, setChosen] = useState<Chosen>(invoice ? [invoice.id] : 'all');
  /** Null until somebody types: then it is what the ticked bills come to. */
  const [amount, setAmount] = useState<string | null>(null);
  const [picked, setPicked] = useState<string | null>(null);
  const [method, setMethod] = useState(lastMethod);
  const [reference, setReference] = useState('');
  const [takenBy, setTakenBy] = useState('');
  const [note, setNote] = useState('');
  const [at, setAt] = useState('');
  const [rateText, setRateText] = useState<string | null>(null);
  const [turned, setTurned] = useState(false);

  // The picker is only loaded when the dialog needs one.
  const picker = useCustomers(customerId ? { limit: 1 } : { limit: PICKER });
  const reading = !record.isPending && !record.isSuccess;

  // Their unpaid bills, whatever is typed: the engine's own list of them.
  const open = usePaymentPreview(
    customer ? { customer_id: customer, settles: 'oldest_first' } : null,
    reading,
  );
  const bills = open.data?.split ?? [];
  const theirs = chosenBills(chosen, bills);
  const billed = bills[0]?.outstanding.currency ?? null;
  const currency =
    picked ??
    billed ??
    invoice?.currency ??
    defaultCurrency ??
    picker.data?.customers.find((row) => row.id === customer)?.currency ??
    '';

  const today = calendar === null ? '' : dayText(Date.now(), calendar);
  const needsRate = theirs.length > 0 && billed !== null && currency !== '' && currency !== billed;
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
  // What the payment would do, as far as it is known. Without an amount, what
  // the ticked bills come to is the answer that is asked for.
  const asking: PaymentInput | null =
    customer === null ||
    !open.data ||
    currency === '' ||
    (amount === null && !settles) ||
    (amount !== null && !(typed?.ok && typed.amount.minor > 0)) ||
    (needsRate && !conversion)
      ? null
      : {
          customer_id: customer,
          ...(settles ? { settles } : {}),
          ...(typed?.ok ? { amount: typed.amount.input } : { currency }),
          ...(conversion ? { conversion } : {}),
        };
  const asked = useSettled(
    asking,
    (amount === null || amount === '') && (rateText === null || rateText === '') ? 0 : TYPING_MS,
  );
  const preview = usePaymentPreview(asked, reading);
  const worked = asked !== null && preview.data && !preview.isError ? preview.data : null;
  const all = worked?.pays_all ?? null;
  const shown = amount ?? (all ? amountText(all) : '');
  const received = typed?.ok ? typed.amount : null;

  // The day the money changed hands, in the business's calendar. A date that
  // was typed and cannot be read is not "now".
  const paidAt = dayStart(at, calendar);
  const dateUnread = at.trim() !== '' && paidAt === null;
  const toCome = notYet(paidAt, Date.now());
  const ready =
    worked !== null &&
    !preview.isFetching &&
    worked.payment.amount.minor > 0 &&
    method.trim() !== '' &&
    !dateUnread &&
    toCome === undefined;

  const submit = (dateConfirmed = false) => {
    if (customer === null || worked === null) return;
    record.mutate(
      {
        customer_id: customer,
        ...(settles ? { settles } : {}),
        amount: { currency, minor: worked.payment.amount.minor },
        method: method.trim(),
        ...(reference.trim() === '' ? {} : { reference: reference.trim() }),
        ...(takenBy.trim() === '' ? {} : { taken_by: takenBy.trim() }),
        ...(note.trim() === '' ? {} : { note: note.trim() }),
        ...(paidAt === null ? {} : { at: paidAt }),
        ...(conversion ? { conversion } : {}),
        ...(dateConfirmed ? { date_confirmed: true } : {}),
      },
      {
        onSuccess: (recorded) => {
          remember(
            method.trim(),
            rate && conversion ? { from: rate.from, to: rate.to, text: rate.text, day: today } : null,
            today,
          );
          const pays = paysText(recorded.split);
          toast.success(
            `${recorded.payment.number ?? 'The payment'}: ${formatMoney(recorded.payment.amount)} received`,
            {
              description: [
                pays === ''
                  ? 'It pays no bill, and stands on account.'
                  : `It pays ${pays}.`,
                sentences(recorded.warnings),
              ]
                .filter((part) => part !== '')
                .join(' '),
            },
          );
          onClose();
        },
      },
    );
  };

  /** Another customer has other bills, and another currency. */
  const chooseCustomer = (id: string | null) => {
    setCustomer(id);
    setChosen('all');
    setAmount(null);
    setPicked(null);
    setRateText(null);
    setTurned(false);
    record.reset();
  };

  const refusal = record.error ?? (asked === null ? null : preview.error);
  const more = all && received && received.minor !== all.minor ? all : null;

  return (
    <Dialog
      open
      onClose={onClose}
      size="lg"
      title="Record a payment"
      description={
        invoice
          ? `From ${named(invoice.customer_name)}: what was actually received, and the bills it pays. Nothing else can mark an invoice paid.`
          : 'What was actually received, and the bills it pays. Nothing else can mark an invoice paid.'
      }
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            loading={record.isPending}
            disabled={!ready}
            onClick={() => submit()}
          >
            Record it
          </Button>
        </>
      }
    >
      <div className={styles.form}>
        <Refused
          error={refusal}
          onDateRight={() => submit(true)}
          pending={record.isPending}
        />
        <div className={styles.split}>
          <div className={styles.form}>
            {customerId === undefined && (
              <Field
                label="Customer"
                required
                hint={
                  (picker.data?.matching ?? 0) > PICKER
                    ? `The first ${formatCount(PICKER)} customers by name. For anybody else, record it from their own page.`
                    : undefined
                }
              >
                <Combobox
                  value={customer}
                  onChange={chooseCustomer}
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
              label="Amount received"
              required
              autoFocus={customerId !== undefined}
              value={shown}
              onChange={(value) => {
                setAmount(value);
                record.reset();
              }}
              currency={currency}
              onCurrencyChange={(code) => {
                // The same figure in another currency is another amount.
                setPicked(code);
                setAmount(null);
                setRateText(null);
                setTurned(false);
                record.reset();
              }}
              currencies={currencies}
              error={
                received && received.minor <= 0
                  ? 'A payment is more than nothing. One that was wrong is voided, not taken off.'
                  : undefined
              }
              hint={
                more ? (
                  <>
                    The ticked bills come to{' '}
                    <button
                      type="button"
                      className={styles.linkButton}
                      onClick={() => setAmount(null)}
                    >
                      {formatMoney(more)}
                    </button>
                    .
                  </>
                ) : amount === null && all ? (
                  'What the ticked bills come to. Type what was handed over if it is another sum.'
                ) : (
                  'What was handed over, in the currency it was handed over in.'
                )
              }
            />

            {rate && billed !== null && (
              <RateField
                rate={rate}
                bills={billed}
                money={currency}
                onChange={(text) => {
                  setRateText(text);
                  record.reset();
                }}
                onTurn={() => {
                  setTurned(!turned);
                  setRateText('');
                }}
              />
            )}

            <div className={styles.pair}>
              <Field label="How it came in" required hint="Cash, bank transfer, a wallet.">
                <Input
                  list={waysId}
                  value={method}
                  onChange={(event) => setMethod(event.target.value)}
                  placeholder="cash"
                />
              </Field>
              <Field label="Taken by" hint="Who took it, if that is worth knowing.">
                <Input
                  list={peopleId}
                  value={takenBy}
                  onChange={(event) => setTakenBy(event.target.value)}
                />
              </Field>
            </div>
            <Names id={waysId} names={ways?.by_method} />
            <Names id={peopleId} names={ways?.by_person} />

            <div className={styles.pair}>
              <Field
                label="Day it was received"
                error={
                  dateUnread
                    ? calendar === null
                      ? 'The business’s calendar is not known, so a date cannot be read. Leave it empty for now.'
                      : 'That is not a date.'
                    : toCome
                }
                hint={
                  calendar === null
                    ? 'Empty is now.'
                    : `Empty is now: today is ${today} (${offsetName(calendar)}).`
                }
              >
                <Input type="date" value={at} onChange={(event) => setAt(event.target.value)} />
              </Field>
              <Field label="Reference">
                <Input
                  mono
                  value={reference}
                  onChange={(event) => setReference(event.target.value)}
                  placeholder="its number"
                />
              </Field>
            </div>

            <Field label="Note">
              <Textarea rows={2} value={note} onChange={(event) => setNote(event.target.value)} />
            </Field>
          </div>

          <div className={styles.form} role="group" aria-label="What it pays">
            <p className={styles.statLabel}>What it pays</p>
            {customer === null ? (
              <p className={styles.note}>Choose a customer to see what they owe.</p>
            ) : open.isError ? (
              <ErrorState
                size="compact"
                title="What they owe could not be read"
                error={open.error}
                onRetry={() => void open.refetch()}
              />
            ) : !open.data ? (
              <Skeleton shape="block" height={120} />
            ) : bills.length === 0 ? (
              <p className={styles.note}>
                They owe nothing. This money stands on account, where it can be set against a later
                bill.
              </p>
            ) : (
              <BillSplit
                bills={bills}
                split={worked?.split ?? null}
                chosen={chosen}
                left={worked?.left ?? null}
                onToggle={(id) => {
                  setChosen(toggled(chosen, bills, id));
                  record.reset();
                }}
              />
            )}
          </div>
        </div>
      </div>
    </Dialog>
  );
}

/** What has been typed here before, offered again. */
function Names({ id, names }: { id: string; names: readonly { name: string }[] | undefined }) {
  return (
    <datalist id={id}>
      {(names ?? [])
        .filter((row) => row.name !== '')
        .map((row) => (
          <option key={row.name} value={row.name} />
        ))}
    </datalist>
  );
}
