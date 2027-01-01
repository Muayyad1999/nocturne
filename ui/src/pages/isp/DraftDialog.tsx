/**
 * Drafting an invoice for one customer: for a period somebody chooses, for a
 * plan's own quarter or year, for a single charge, or empty.
 *
 * The button this replaces drafted last month and nothing else, and when the
 * engine refused — last month is billed already, the plan is sold by the
 * year — it said nothing at all. So this dialog works the other way round:
 *
 * * **what the draft would say is on screen before it is made.** The preview
 *   is `isp.invoice.draft {dry_run: true}`, the same work in the engine with
 *   nothing written, so what is shown is what will be made and no price is
 *   worked out here;
 * * **a refusal stands where the preview would**, in the engine's words, with
 *   the way on beside it: the bill that is in the way as a link, and a button
 *   for each plan or period that is on no bill;
 * * **what the draft would leave behind is said too**: days before the period
 *   that nobody was billed for, and plans it cannot charge.
 *
 * What there is to choose from comes from the engine as well
 * (`drafting.ts`). Nothing here issues anything: the draft opens when it is
 * made, to be read, corrected and issued there.
 */

import { FilePlus2 } from 'lucide-react';
import { useMemo, useState } from 'react';
import type { DraftedInvoice, InvoiceLine, Skipped } from '@/api/types/isp';
import type { RpcError } from '@/api/errors';
import { Button } from '@/design/Button';
import { Dialog } from '@/design/Dialog';
import { ErrorState } from '@/design/ErrorState';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { RadioGroup } from '@/design/RadioGroup';
import { Select } from '@/design/Select';
import { Skeleton } from '@/design/Skeleton';
import { toast } from '@/design/Toast';
import { AmountField } from './AmountField';
import { isolated } from './bidi';
import { invoiceName, invoicePeriod, lineSubtitle, stretchText } from './billing-rows';
import { ChargeChoice } from './ChargeChoice';
import { dayText } from './calendar';
import { sentence } from './closing';
import { useCurrencies, useCustomer, useDraftInvoice, useDraftPreview } from './data';
import {
  CHARGE,
  choiceFor,
  DAYS,
  daysProblem,
  draftChoices,
  draftParams,
  draftRefusal,
  EMPTY_DRAFT,
  firstChoice,
  takesPlans,
  type DraftStart,
} from './drafting';
import { Amount, Dated, Words } from './Figures';
import { digitsOf, formatMoney, parseAmount } from './money';
import { STATE_WORDS } from './records';
import { Refused } from './Refused';
import { RoundOffer } from './RoundOffer';
import { useSettled } from './settled';
import styles from './isp.module.css';

/** How long the typing of a charge rests before the engine is asked. */
const TYPING_MS = 350;

export interface DraftDialogProps {
  open: boolean;
  onClose: () => void;
  customerId: string | null;
  /** Opened for certain days — a final bill — rather than for what comes first. */
  start?: DraftStart | null;
  /** Shows an invoice: the draft that was made, or the bill that is in the way. */
  onOpenInvoice: (id: string) => void;
  /**
   * Called when the draft is made, by whoever has something else on screen to
   * go on with: the draft is then offered, and not opened over it.
   */
  onDrafted?: () => void;
}

/** A dialog of its own each time it opens: a new choice, and no old refusal. */
export function DraftDialog({ open, customerId, ...rest }: DraftDialogProps) {
  return open && customerId !== null ? <Draft customerId={customerId} {...rest} /> : null;
}

function Draft({
  onClose,
  customerId,
  start = null,
  onOpenInvoice,
  onDrafted,
}: Omit<DraftDialogProps, 'open' | 'customerId'> & { customerId: string }) {
  // The customer page reads the same thing, so this is usually there already.
  const detail = useCustomer(customerId, 50);
  const currencies = useCurrencies();
  const create = useDraftInvoice();
  const reset = create.reset;

  /**
   * Null until somebody chooses: until then it is what the dialog was opened
   * for, or what the ledger suggests.
   */
  const [picked, setPicked] = useState<string | null>(null);
  const [firstDay, setFirstDay] = useState(start?.firstDay ?? '');
  const [lastDay, setLastDay] = useState(start?.lastDay ?? '');
  const [plan, setPlan] = useState(start?.plan ?? '');
  const [description, setDescription] = useState('');
  const [amount, setAmount] = useState('');

  const customer = detail.data?.customer;
  const billing = detail.data?.billing;
  const waiting = detail.data?.next_bill.length ?? 0;
  const choices = useMemo(
    () => (billing ? draftChoices(billing, waiting) : []),
    [billing, waiting],
  );
  const choice =
    picked ?? (billing ? (start ? choiceFor(start, billing) : firstChoice(billing)) : '');

  const digits = customer ? digitsOf(currencies.data ?? [], customer.currency) : undefined;
  const parsed =
    customer && digits !== undefined ? parseAmount(amount, customer.currency, digits) : null;
  const form = {
    choice,
    firstDay,
    lastDay,
    plan,
    description,
    amount: parsed?.ok && parsed.amount.minor > 0 ? parsed.amount.input : null,
  };
  const params = customer ? draftParams(customer.id, form, choices) : null;
  const asked = useSettled(params, choice === CHARGE ? TYPING_MS : 0);
  const preview = useDraftPreview(asked, !create.isPending && !create.isSuccess);
  const problem = choice === DAYS ? daysProblem(form) : null;

  /** The days themselves, for one plan or all: what every way on comes down to. */
  const chooseDays = (first: string, last: string, only: string) => {
    setPicked(DAYS);
    setFirstDay(first);
    setLastDay(last);
    setPlan(only);
    reset();
  };

  /** The quarter or year the button names, which need not be the plan's next. */
  const chooseOwnPeriod = ({ own_period, subscription_id }: Skipped) => {
    if (!own_period || !billing) return;
    const { first_day, last_day } = own_period;
    const own = choiceFor(
      { firstDay: first_day, lastDay: last_day, plan: subscription_id },
      billing,
    );
    if (own === DAYS) {
      chooseDays(first_day, last_day, subscription_id);
      return;
    }
    setPicked(own);
    reset();
  };

  const openInvoice = (id: string) => {
    onClose();
    onOpenInvoice(id);
  };

  const submit = () => {
    if (!params) return;
    create.mutate(params, {
      onSuccess: ({ invoice }) => {
        const open = () => openInvoice(invoice.id);
        toast.success(`A draft for ${formatMoney(invoice.total)} is ready`, {
          description: 'Nothing has been issued. Read it, then issue it.',
          ...(onDrafted ? { action: { label: 'Open it', onSelect: open } } : {}),
        });
        if (!onDrafted) {
          open();
          return;
        }
        onClose();
        onDrafted();
      },
    });
  };

  const plans = billing?.plans ?? [];
  const refusal = create.error ?? preview.error;

  return (
    <Dialog
      open
      onClose={onClose}
      size="lg"
      title={customer ? `Draft an invoice for ${customer.name}` : 'Draft an invoice'}
      description="Choose what it is for. What it would say is worked out from what they were sold, and nothing is written until you create it."
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            icon={FilePlus2}
            loading={create.isPending}
            // Only what is on screen can be created: not a preview that is
            // still on its way, nor one that was refused.
            disabled={asked === null || !preview.data || preview.isError || preview.isFetching}
            onClick={submit}
          >
            Create the draft
          </Button>
        </>
      }
    >
      {detail.isError ? (
        <ErrorState
          size="compact"
          title="What they have to be billed for could not be read"
          error={detail.error}
          onRetry={() => void detail.refetch()}
        />
      ) : !customer || !billing ? (
        <Skeleton shape="block" height={320} />
      ) : (
        <div className={styles.split}>
          <div className={styles.form}>
            {customer.state !== 'active' && (
              <p className={styles.note}>
                This account is {STATE_WORDS[customer.state].label.toLowerCase()}. A bill can still
                be made for it.
              </p>
            )}
            <Field label="What it is for">
              <RadioGroup
                value={choice}
                onChange={(value) => {
                  setPicked(value);
                  reset();
                }}
                options={choices.map((entry) => ({
                  value: entry.value,
                  label: entry.label,
                  description: entry.description,
                }))}
              />
            </Field>

            {choice === DAYS && (
              <>
                <div className={styles.pair}>
                  <Field label="First day" required>
                    <Input
                      type="date"
                      value={firstDay}
                      onChange={(event) => setFirstDay(event.target.value)}
                    />
                  </Field>
                  <Field label="Last day" required>
                    <Input
                      type="date"
                      value={lastDay}
                      onChange={(event) => setLastDay(event.target.value)}
                    />
                  </Field>
                </div>
                {problem !== null && <p className={styles.error}>{problem}</p>}
              </>
            )}

            {takesPlans(choice) && plans.length > 1 && (
              <Field label="Which of their plans">
                <Select
                  value={plan}
                  onChange={(event) => setPlan(event.target.value)}
                  options={[
                    { value: '', label: 'All of them' },
                    ...plans.map((row) => ({
                      value: row.subscription_id,
                      label: `Only ${row.tariff_name}, since ${row.first_day}`,
                    })),
                  ]}
                />
              </Field>
            )}

            {choice === CHARGE && (
              <>
                <ChargeChoice
                  currency={customer.currency}
                  onChoose={(one) => {
                    setDescription(one.name);
                    setAmount(one.price.text);
                  }}
                />
                <Field label="Description" required>
                  <Input
                    value={description}
                    placeholder="Installation"
                    onChange={(event) => setDescription(event.target.value)}
                  />
                </Field>
                <AmountField
                  label="Amount"
                  required
                  value={amount}
                  onChange={setAmount}
                  currency={customer.currency}
                  currencies={currencies.data ?? []}
                  error={
                    parsed?.ok && parsed.amount.minor <= 0
                      ? 'A charge is more than nothing. What a customer is owed is a credit note.'
                      : undefined
                  }
                />
              </>
            )}
          </div>

          <div className={styles.form} role="status" aria-label="What it would say">
            {refusal ? (
              <Refusal
                error={refusal}
                onOpenInvoice={openInvoice}
                onDays={chooseDays}
                onOwnPeriod={chooseOwnPeriod}
              />
            ) : params === null ? (
              <p className={styles.note}>
                <Words>
                  {choice === CHARGE
                    ? 'say what the charge is for and how much it is'
                    : 'choose both days to see what it would say'}
                </Words>
              </p>
            ) : preview.data && asked !== null ? (
              <Drafted
                drafted={preview.data}
                empty={choice === EMPTY_DRAFT}
                onDays={(first, last) => chooseDays(first, last, plan)}
                onOwnPeriod={chooseOwnPeriod}
                onOpenInvoice={openInvoice}
              />
            ) : (
              <Skeleton shape="block" height={180} />
            )}
          </div>
        </div>
      )}
    </Dialog>
  );
}

/** What the draft would say, and what it would leave out. */
function Drafted({
  drafted,
  empty,
  onDays,
  onOwnPeriod,
  onOpenInvoice,
}: {
  drafted: DraftedInvoice;
  empty: boolean;
  onDays: (first: string, last: string) => void;
  onOwnPeriod: (skipped: Skipped) => void;
  onOpenInvoice: (id: string) => void;
}) {
  const { invoice, skipped, warnings, earlier } = drafted;
  return (
    <>
      <div className={styles.preview}>
        <p className={styles.previewTitle}>What it would say</p>
        <p className={styles.quiet}>{invoicePeriod(invoice)}</p>
        <table className={styles.lines}>
          <tbody>
            {invoice.lines.length === 0 && (
              <tr>
                <td colSpan={2}>
                  <Words>
                    {empty ? 'no lines yet — they are added by hand on the draft' : 'no lines'}
                  </Words>
                </td>
              </tr>
            )}
            {invoice.lines.map((line) => (
              <LineRow key={line.id} line={line} />
            ))}
          </tbody>
          <tfoot>
            <tr>
              <td>Total</td>
              <td>
                <Amount money={invoice.total} />
              </td>
            </tr>
          </tfoot>
        </table>
      </div>

      <RoundOffer totals={[invoice.total]} />
      {earlier && (
        <div className={styles.warning}>
          <p className={styles.note}>
            <Dated>
              {`${stretchText(earlier)} is on no bill either, and this one would leave it behind.`}
            </Dated>
          </p>
          <Button
            size="sm"
            onClick={() =>
              onDays(
                earlier.first_day,
                dayText(invoice.period_end - 1, invoice.utc_offset_minutes),
              )
            }
          >
            Bill from {earlier.first_day}
          </Button>
        </div>
      )}
      <NotCharged skipped={skipped} onOwnPeriod={onOwnPeriod} onOpenInvoice={onOpenInvoice} />
      {warnings.map((warning) => (
        <p key={warning} className={styles.note}>
          <Dated>{sentence(warning)}</Dated>
        </p>
      ))}
    </>
  );
}

function LineRow({ line }: { line: InvoiceLine }) {
  const subtitle = lineSubtitle(line, formatMoney);
  return (
    <tr>
      <td>
        <span className={styles.lineDescription}>{isolated(line.description)}</span>
        {subtitle !== '' && <span className={styles.lineSubtitle}>{subtitle}</span>}
      </td>
      <td>
        <Amount money={line.amount} />
      </td>
    </tr>
  );
}

/** The plans a bill does not charge, each with its reason and the way on. */
function NotCharged({
  skipped,
  onOwnPeriod,
  onOpenInvoice,
}: {
  skipped: readonly Skipped[];
  onOwnPeriod: (skipped: Skipped) => void;
  onOpenInvoice: (id: string) => void;
}) {
  return skipped.map((row) => (
    <div key={row.subscription_id} className={styles.warning}>
      <p className={styles.note}>
        <strong>{row.tariff_name}</strong> is not charged: <Dated>{sentence(row.reason)}</Dated>
      </p>
      <WayOn skipped={row} onOwnPeriod={onOwnPeriod} onOpenInvoice={onOpenInvoice} />
    </div>
  ));
}

function WayOn({
  skipped,
  onOwnPeriod,
  onOpenInvoice,
}: {
  skipped: Skipped;
  onOwnPeriod: (skipped: Skipped) => void;
  onOpenInvoice: (id: string) => void;
}) {
  const { own_period: own, on } = skipped;
  if (own) {
    return (
      <Button size="sm" onClick={() => onOwnPeriod(skipped)}>
        Bill {skipped.tariff_name} for {stretchText(own)}
      </Button>
    );
  }
  if (on) {
    return (
      <Button size="sm" onClick={() => onOpenInvoice(on.id)}>
        Open {invoiceName(on)}
      </Button>
    );
  }
  return null;
}

/** Why there is no draft, in the engine's words, and what can be done instead. */
function Refusal({
  error,
  onOpenInvoice,
  onDays,
  onOwnPeriod,
}: {
  error: RpcError;
  onOpenInvoice: (id: string) => void;
  onDays: (first: string, last: string, plan: string) => void;
  onOwnPeriod: (skipped: Skipped) => void;
}) {
  const details = draftRefusal(error);
  const inTheWay = details?.invoice_id;
  return (
    <>
      <Refused error={error} />
      <div className={styles.inlineGroup}>
        {inTheWay !== undefined && (
          <Button size="sm" onClick={() => onOpenInvoice(inTheWay)}>
            Open {invoiceName({ number: details?.number ?? null })}
          </Button>
        )}
        {(details?.unbilled ?? []).map((row) => (
          <Button
            key={`${row.subscription_id} ${row.first_day}`}
            size="sm"
            onClick={() => onDays(row.first_day, row.last_day, row.subscription_id)}
          >
            Bill {row.tariff_name} for {stretchText(row)}
          </Button>
        ))}
        {(details?.skipped ?? []).map((row) => (
          <WayOn
            key={row.subscription_id}
            skipped={row}
            onOwnPeriod={onOwnPeriod}
            onOpenInvoice={onOpenInvoice}
          />
        ))}
      </div>
    </>
  );
}

