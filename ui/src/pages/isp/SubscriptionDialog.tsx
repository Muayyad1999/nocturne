/**
 * Selling a plan, and changing one.
 *
 * Both begin with the **tariff**. Choosing one fills in its megabits and its
 * price, and either can still be changed for this customer: a negotiated
 * figure is a property of the agreement, not of the tariff. What was agreed
 * is then the subscription's **own copy**, which no change of the tariff ever
 * moves.
 *
 * Changing what somebody pays is an **amendment**, not an edit: the old terms
 * count up to the day before the date given and new ones start on it, so
 * invoices already issued on the old terms stay exactly as they were. It used
 * to ask for megabits and a price and leave the name: a customer moved from
 * Home 20 to Home 50 paid for the second and was called the first, on every
 * bill. So the tariff comes first there too, and its name comes with it. The
 * tariff they are on may be chosen again, which takes over its figures as
 * they are today.
 *
 * The price must be in the customer's own currency — the engine refuses
 * anything else, since every invoice of theirs is in it — so a tariff in
 * another currency is in the list and cannot be chosen.
 *
 * The date a plan starts, or new terms take over, is a day of the business's
 * calendar and is sent as that day (`first_day`), so that no browser works
 * out where its midnight is. The day is charged whole, at the new terms.
 *
 * Other megabits are other megabits in the book. What the line carries is set
 * on the router, so an amendment that changes them says that it did not, and
 * leads there.
 */

import { useState } from 'react';
import type {
  Day,
  Period,
  PricedCharge,
  SavedSubscription,
  Service,
  SubscriptionRow,
  TariffRow,
  Unit,
} from '@/api/types/isp';
import { Button } from '@/design/Button';
import { Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Select } from '@/design/Select';
import { Textarea } from '@/design/Textarea';
import { toast } from '@/design/Toast';
import { AmountField } from './AmountField';
import { named } from './bidi';
import { ChargeChoice } from './ChargeChoice';
import { dayBefore, dayStart, dayText, offsetName } from './calendar';
import { sentence, sentences } from './closing';
import {
  useAmendSubscription,
  useCalendar,
  useCreateSubscription,
  useCurrencies,
  useTariffs,
} from './data';
import { Dated } from './Figures';
import { digitsOf, formatMoney, moneyLike, parseAmount } from './money';
import { PortNote } from './PortNote';
import {
  AGREED_NOTE,
  agreedText,
  AMEND_NOTE,
  PERIOD_WORDS,
  speedText,
  UNIT_PRICE_WORDS,
  UNIT_WORDS,
  uploadOf,
} from './records';
import { Refused } from './Refused';
import styles from './isp.module.css';

export interface SubscriptionDialogProps {
  open: boolean;
  /** The subscription being amended, or null to sell a new plan. */
  subscription: SubscriptionRow | null;
  customerId: string;
  /** The customer's currency: every figure of theirs is in it. */
  currency: string;
  /** What serves them, for the way to the port whose speed this leaves alone. */
  service: Service;
  /** The latest day of the plan being amended that is on a bill. */
  billedTo?: Day | null;
  onClose: () => void;
}

/** A dialog of its own each time it opens, filled in from the plan it is opened on. */
export function SubscriptionDialog({ open, ...rest }: SubscriptionDialogProps) {
  return open ? <Terms key={rest.subscription?.id ?? ''} {...rest} /> : null;
}

function Terms({
  subscription,
  customerId,
  currency,
  service,
  billedTo = null,
  onClose,
}: Omit<SubscriptionDialogProps, 'open'>) {
  const tariffs = useTariffs();
  const currencies = useCurrencies();
  const calendar = useCalendar();
  const create = useCreateSubscription();
  const amend = useAmendSubscription();
  const amending = subscription !== null;
  const mutation = amending ? amend : create;

  /** Empty: none chosen yet, or, for an amendment, the terms as agreed. */
  const [tariffId, setTariffId] = useState('');
  const [mbit, setMbit] = useState(subscription === null ? '' : String(subscription.mbit));
  const [upload, setUpload] = useState(
    subscription?.upload_mbit == null ? '' : String(subscription.upload_mbit),
  );
  /** What they pay once with it: on their next bill. */
  const [charges, setCharges] = useState<PricedCharge[]>([]);
  const [price, setPrice] = useState(subscription?.unit_price.text ?? '');
  const [unit, setUnit] = useState<Unit | ''>('');
  const [period, setPeriod] = useState<Period | ''>('');
  const [typedFrom, setFrom] = useState<string | null>(null);
  const [note, setNote] = useState('');

  const today = calendar === null ? '' : dayText(Date.now(), calendar);
  // Today, in the field and not only in a hint: what is sent is what is seen.
  // Terms that have not begun are amended from their own first day.
  const from =
    typedFrom ?? (subscription && subscription.first_day > today ? subscription.first_day : today);

  /** The first day that will count, which is today when the field is emptied. */
  const starts = from.trim() === '' ? today : from;

  const chosen: TariffRow | undefined = (tariffs.data ?? []).find((row) => row.id === tariffId);
  const digits = digitsOf(currencies.data ?? [], currency);
  const parsedPrice =
    price.trim() === '' || digits === undefined ? null : parseAmount(price, currency, digits);
  const up = uploadOf(upload);
  const mbitValid = /^[1-9]\d*$/.test(mbit.trim());

  /** How the price that stands in the field is quoted, and for how long. */
  const quoted: Unit = unit !== '' ? unit : (chosen?.unit ?? subscription?.unit ?? 'flat');
  const charged: Period =
    period !== '' ? period : (chosen?.period ?? subscription?.period ?? 'monthly');

  const fromProblem =
    from.trim() === ''
      ? null
      : dayStart(from, 0) === null
        ? 'That is not a date.'
        : subscription && from < subscription.first_day
          ? `These terms began on ${subscription.first_day}. To correct them from the very start, choose that day.`
          : subscription?.last_day && from > subscription.last_day
            ? `The plan ends on ${subscription.last_day}, so new terms cannot begin after it.`
            : null;

  const changed =
    subscription === null ||
    tariffId !== '' ||
    mbit.trim() !== String(subscription.mbit) ||
    up !== (subscription.upload_mbit ?? 0) ||
    (parsedPrice?.ok === true && parsedPrice.amount.minor !== subscription.unit_price.minor);
  const ready =
    mbitValid &&
    up !== null &&
    parsedPrice?.ok === true &&
    fromProblem === null &&
    changed &&
    (amending || tariffId !== '');

  const chooseTariff = (id: string) => {
    setTariffId(id);
    const row = (tariffs.data ?? []).find((known) => known.id === id);
    if (row) {
      setMbit(String(row.mbit));
      setUpload(row.upload_mbit === null ? '' : String(row.upload_mbit));
      setPrice(row.price.text);
    } else if (subscription) {
      setMbit(String(subscription.mbit));
      setUpload(subscription.upload_mbit === null ? '' : String(subscription.upload_mbit));
      setPrice(subscription.unit_price.text);
    }
  };

  const done = (saved: SavedSubscription) => {
    const agreed = `${formatMoney(saved.subscription.price)} ${
      PERIOD_WORDS[saved.subscription.period]
    }`;
    const title = amending
      ? `${today !== '' && from > today ? `From ${from}` : 'Now'} ${agreed}`
      : `${named(saved.subscription.tariff_name)}: ${agreed}`;
    if (saved.warnings.length > 0) {
      // Kept until it is read: it is about money somebody would be charged
      // twice, or at the wrong price.
      toast.warning(title, {
        description: sentences(saved.warnings),
        duration: null,
      });
    } else {
      toast.success(title, {
        description:
          saved.charges.length === 0
            ? sentence(saved.note)
            : `${saved.charges.map((one) => `${named(one.description)}, ${formatMoney(one.amount)}`).join('; ')}: on their next bill.`,
      });
    }
    onClose();
  };

  const submit = () => {
    if (!ready || parsedPrice?.ok !== true || up === null) return;
    const terms = {
      mbit: Number(mbit.trim()),
      upload_mbit: up,
      price: parsedPrice.amount.input,
      ...(from.trim() === '' ? {} : { first_day: from.trim() }),
      ...(note.trim() === '' ? {} : { note: note.trim() }),
    };
    if (subscription) {
      amend.mutate(
        { id: subscription.id, ...(tariffId === '' ? {} : { tariff_id: tariffId }), ...terms },
        { onSuccess: done },
      );
      return;
    }
    create.mutate(
      {
        customer_id: customerId,
        tariff_id: tariffId,
        ...(unit === '' ? {} : { unit }),
        ...(period === '' ? {} : { period }),
        ...terms,
        ...(charges.length === 0
          ? {}
          : {
              charges: charges.map((one) => ({
                description: one.name,
                amount: { currency: one.price.currency, minor: one.price.minor },
              })),
            }),
      },
      { onSuccess: done },
    );
  };

  const tariffHint = amending
    ? chosen
      ? 'Its name, its megabits and its price become theirs. Both figures can still be changed here.'
      : 'Choosing one fills in its megabits and its price, and the plan takes its name.'
    : chosen
      ? `${formatMoney(chosen.period_price)} ${PERIOD_WORDS[chosen.period]} at the tariff's own figures.`
      : 'Choosing one fills in its megabits and its price.';

  return (
    <Dialog
      open
      onClose={onClose}
      size="md"
      title={amending ? `Amend the ${subscription.tariff_name} plan` : 'Sell a plan'}
      description={amending ? AMEND_NOTE : AGREED_NOTE}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" loading={mutation.isPending} disabled={!ready} onClick={submit}>
            {amending ? 'Amend the terms' : 'Sell it'}
          </Button>
        </>
      }
    >
      <div className={styles.form}>
        <Refused error={mutation.error} />
        <Refused error={tariffs.error} what="The tariffs could not be read" />

        <Field label="Tariff" required={!amending} hint={tariffHint}>
          <Select
            value={tariffId}
            onChange={(event) => chooseTariff(event.target.value)}
            options={[
              amending
                ? { value: '', label: `${subscription.tariff_name}, as it was agreed` }
                : { value: '', label: 'Choose a tariff', disabled: true },
              ...(tariffs.data ?? []).map((row) => ({
                value: row.id,
                label: `${named(row.name)}${
                  row.id === subscription?.tariff_id ? ', as it is sold today' : ''
                } — ${speedText(row)}, ${formatMoney(row.period_price)} ${PERIOD_WORDS[row.period]}`,
                // A tariff priced in another currency cannot be sold to
                // this customer: every figure of theirs is in theirs.
                disabled: row.price.currency !== currency,
              })),
            ]}
          />
        </Field>

        <div className={styles.pair}>
          <Field
            label="Megabits per second"
            required
            error={mbit.trim() === '' || mbitValid ? undefined : 'A whole number, greater than zero.'}
          >
            <Input
              mono
              inputMode="numeric"
              value={mbit}
              invalid={mbit.trim() !== '' && !mbitValid}
              onChange={(event) => setMbit(event.target.value)}
            />
          </Field>
          <Field
            label="Upload, Mbit/s"
            hint="Empty is the same both ways."
            error={up === null ? 'A whole number, or empty.' : undefined}
          >
            <Input
              mono
              inputMode="numeric"
              value={upload}
              invalid={up === null}
              onChange={(event) => setUpload(event.target.value)}
              placeholder={mbitValid ? mbit.trim() : undefined}
            />
          </Field>
        </div>
        <AmountField
          label={UNIT_PRICE_WORDS[quoted]}
          required
          value={price}
          onChange={setPrice}
          currency={currency}
          currencies={currencies.data ?? []}
          hint="A figure agreed with this customer belongs here, not on the tariff."
        />

        {!amending && (
          <div className={styles.pair}>
            <Field label="Priced" hint="Leave it as the tariff's unless this customer differs.">
              <Select
                value={unit}
                onChange={(event) => setUnit(event.target.value as Unit | '')}
                options={[
                  {
                    value: '',
                    label: chosen ? `As the tariff, ${UNIT_WORDS[chosen.unit]}` : 'As the tariff',
                  },
                  { value: 'per_mbit', label: 'Per megabit' },
                  { value: 'flat', label: 'Flat, for the whole plan' },
                ]}
              />
            </Field>
            <Field label="Charged">
              <Select
                value={period}
                onChange={(event) => setPeriod(event.target.value as Period | '')}
                options={[
                  { value: '', label: chosen ? `As the tariff, ${chosen.period}` : 'As the tariff' },
                  { value: 'monthly', label: 'Monthly' },
                  { value: 'quarterly', label: 'Quarterly' },
                  { value: 'yearly', label: 'Yearly' },
                ]}
              />
            </Field>
          </div>
        )}

        <Field
          label={amending ? 'The new terms start' : 'Starts'}
          error={fromProblem ?? undefined}
          hint={
            <Dated>
              {`${
                amending
                  ? 'The first day at the new terms, charged whole; the day before is the last at the old ones.'
                  : 'Its first day, charged whole. A plan that starts part way through a month is charged for the days that are left of it, with the sum on the bill.'
              }${
                calendar === null
                  ? ' The business’s calendar is not known here: leave it empty for today.'
                  : ` A day of the business’s calendar (${offsetName(calendar)}); today is ${today}.`
              }`}
            </Dated>
          }
        >
          <Input type="date" value={from} onChange={(event) => setFrom(event.target.value)} />
        </Field>

        {subscription && ready && parsedPrice?.ok && (
          <div className={styles.preview} role="status">
            <p className={styles.note}>
              {starts === subscription.first_day ? (
                <>The terms it began with are taken back whole: </>
              ) : (
                <>
                  Until <span className={styles.day}>{dayBefore(starts)}</span>,{' '}
                  {named(subscription.tariff_name)}:{' '}
                </>
              )}
              {agreedText(subscription, formatMoney(subscription.unit_price))}
            </p>
            <p className={styles.note}>
              <strong>
                From <span className={styles.day}>{starts}</span>,{' '}
                {named(chosen?.name ?? subscription.tariff_name)}:
              </strong>{' '}
              {agreedText(
                { mbit: Number(mbit.trim()), upload_mbit: up || null, unit: quoted, period: charged },
                formatMoney(moneyLike(subscription.unit_price, parsedPrice.amount.minor)),
              )}
            </p>
          </div>
        )}
        {subscription && billedTo !== null && starts !== '' && starts <= billedTo && (
          <p className={styles.warning}>
            <Dated>
              {`They are billed to ${billedTo} already, at the old terms. The new ones are charged for the days after that. To charge them from ${starts}, void that bill and draft it again.`}
            </Dated>
          </p>
        )}

        {subscription &&
          mbitValid &&
          up !== null &&
          (Number(mbit.trim()) !== subscription.mbit || up !== (subscription.upload_mbit ?? 0)) && (
          <div>
            <p className={styles.note}>
              That is what the book will say. What their line carries is set on the router, and
              stays as it is until somebody changes it there.
            </p>
            <PortNote service={service} />
          </div>
        )}

        {!amending && (
          <div>
            <ChargeChoice
              currency={currency}
              label="Charged once with it"
              onChoose={(charge) => setCharges([...charges, charge])}
            />
            {charges.length > 0 && (
              <ul className={styles.chips} aria-label="Charged once, on their next bill">
                {charges.map((charge, index) => (
                  <li key={`${charge.id} ${index}`} className={styles.inlineGroup}>
                    {named(charge.name)}, {formatMoney(charge.price)}, on their next bill
                    <Button
                      size="sm"
                      aria-label={`Leave out ${charge.name}`}
                      onClick={() => setCharges(charges.filter((_, other) => other !== index))}
                    >
                      Leave it out
                    </Button>
                  </li>
                ))}
              </ul>
            )}
          </div>
        )}

        <Field label="Note">
          <Textarea rows={2} value={note} onChange={(event) => setNote(event.target.value)} />
        </Field>
      </div>
    </Dialog>
  );
}
