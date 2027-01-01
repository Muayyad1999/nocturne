/**
 * One invoice: its lines, its settlement, its payments, its credit notes,
 * and what may be done to it.
 *
 * The lifecycle is the backend's and this drawer only offers what the
 * document's state allows (`billing-rows.ts: invoiceActions`), because every
 * other button could only produce a refusal:
 *
 * * a **draft** can have lines added and removed, and can be issued;
 * * an **issued** invoice is frozen — no line, no total, no currency ever
 *   changes again. It can take payments while something is owed on it, and
 *   credit notes while less than its total has been credited;
 * * a wrong invoice is **voided with a reason** and **reissued**, which
 *   leaves the void original readable, keeps its number, and hands back a
 *   fresh draft that `replaces` it, so the trail shows what happened;
 * * an invoice with a payment or a credit note standing against it cannot
 *   be voided at all, and the reason is said here rather than found out by
 *   trying.
 *
 * Nothing marks an invoice paid. `status`, `paid`, `credited` and
 * `outstanding` are derived at read time from two kinds of document: a
 * recorded payment, which is money that arrived, and a credit note, which is
 * an amount written off with its reason. The four figures are shown together
 * so that they can be seen to add up, and the two kinds are never merged.
 *
 * An invoice that replaces another, or was replaced, says so with a link and
 * the other's number. The record holds an id for each, which is nothing
 * anybody can read out over the telephone, so it is never written here.
 *
 * The dates on an invoice — its period, when it was issued, when it falls
 * due — are days of the calendar the invoice was **written in**
 * (`utc_offset_minutes` on the invoice), not of the browser's zone and not
 * of the setting as it is now. Whether it is overdue is the engine's answer.
 */

import { Ban, Plus, ReceiptText, RefreshCw, Send, Trash2 } from 'lucide-react';
import { useEffect, useState } from 'react';
import { Link } from 'react-router';
import type { CreditNote, InvoiceRef, InvoiceView, Payment, Settlement } from '@/api/types/isp';
import { Badge } from '@/design/Badge';
import { Button } from '@/design/Button';
import { Dialog } from '@/design/Dialog';
import { Drawer } from '@/design/Drawer';
import { ErrorState } from '@/design/ErrorState';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { KeyValue } from '@/design/KeyValue';
import { Skeleton } from '@/design/Skeleton';
import { Textarea } from '@/design/Textarea';
import { toast } from '@/design/Toast';
import { cx } from '@/lib/cx';
import { AmountField } from './AmountField';
import { isolated, named } from './bidi';
import {
  dueText,
  invoiceActions,
  invoiceName,
  invoicePeriod,
  lineSubtitle,
  settlement,
  statusWords,
  voidBlockedReason,
} from './billing-rows';
import { ChargeChoice } from './ChargeChoice';
import { dayStart, dayText, dayTimeText, offsetName } from './calendar';
import { sentence } from './closing';
import { CreditDialog, VoidCreditDialog } from './CreditDialogs';
import { CreditNoteList } from './CreditNoteList';
import {
  useAddLine,
  useCalendar,
  useCurrencies,
  useInvoice,
  useIssueInvoice,
  useRemoveLine,
  useReissueInvoice,
  useVoidInvoice,
} from './data';
import { Amount, Words } from './Figures';
import { digitsOf, formatMoney, parseAmount, rateText } from './money';
import { PaymentDialog } from './PaymentDialog';
import { TakeBackDialog } from './ReceiptDialogs';
import { Refused } from './Refused';
import { RoundOffer } from './RoundOffer';
import styles from './isp.module.css';

export interface InvoiceDrawerProps {
  invoiceId: string | null;
  onClose: () => void;
  /** Shows another invoice in this one's place: the one it replaces, or its replacement. */
  onOpenInvoice: (id: string) => void;
}

export function InvoiceDrawer({ invoiceId, onClose, onOpenInvoice }: InvoiceDrawerProps) {
  const invoice = useInvoice(invoiceId);
  const [paying, setPaying] = useState(false);

  return (
    <Drawer
      open={invoiceId !== null}
      onClose={onClose}
      size="lg"
      title={invoice.data?.number ?? (invoice.isPending ? 'Invoice' : 'Draft invoice')}
      description={
        invoice.data
          ? `${named(invoice.data.customer_name)} · ${invoicePeriod(invoice.data)}`
          : undefined
      }
    >
      {invoice.isError && (
        <ErrorState
          size="compact"
          title="That invoice could not be read"
          error={invoice.error}
          onRetry={() => void invoice.refetch()}
        />
      )}
      {invoice.isPending && <Skeleton shape="block" height={280} />}
      {invoice.data && (
        // One body per invoice: a question asked of the last one is not
        // still open when the link to its replacement is followed.
        <Body
          key={invoice.data.id}
          invoice={invoice.data}
          onClose={onClose}
          onPay={() => setPaying(true)}
          onOpenInvoice={onOpenInvoice}
        />
      )}
      {invoice.data && (
        <PaymentDialog
          open={paying}
          onClose={() => setPaying(false)}
          customerId={invoice.data.customer_id}
          invoice={invoice.data}
        />
      )}
    </Drawer>
  );
}

type Asking = 'none' | 'issue' | 'void' | 'reissue' | 'line' | 'credit';

function Body({
  invoice,
  onClose,
  onPay,
  onOpenInvoice,
}: {
  invoice: InvoiceView;
  onClose: () => void;
  onPay: () => void;
  onOpenInvoice: (id: string) => void;
}) {
  const [asking, setAsking] = useState<Asking>('none');
  const [voidingCredit, setVoidingCredit] = useState<CreditNote | null>(null);
  const actions = invoiceActions(invoice);
  const blocked = voidBlockedReason(invoice);
  const removeLine = useRemoveLine();
  const words = statusWords(invoice.status);
  // The setting, for what happened to the invoice afterwards; the invoice's
  // own offset, for the dates it was written with.
  const calendar = useCalendar();
  const own = invoice.utc_offset_minutes;
  const link = (label: string, other: InvoiceRef | null) =>
    other === null
      ? []
      : [
          {
            label,
            value: (
              <button
                type="button"
                className={styles.linkButton}
                onClick={() => onOpenInvoice(other.id)}
              >
                {invoiceName(other)}
              </button>
            ),
          },
        ];

  return (
    <div className={styles.sections}>
      <div className={styles.inlineGroup}>
        <Badge tone={words.tone} variant="outline">
          {words.label}
        </Badge>
        <span className={styles.quiet}>{words.meaning}</span>
      </div>

      <KeyValue
        items={[
          {
            label: 'Customer',
            value: (
              <Link to={`/isp/customer/${invoice.customer_id}`} onClick={onClose}>
                {invoice.customer_name}
              </Link>
            ),
          },
          {
            label: 'Period',
            value: invoicePeriod(invoice),
            mono: true,
          },
          ...(invoice.for_subscription === null
            ? []
            : [
                {
                  label: 'Made for',
                  value: `${
                    invoice.lines.find((line) => line.kind === 'subscription')?.tariff_name ??
                    'one plan'
                  } alone. Any other plan of theirs is billed apart.`,
                },
              ]),
          {
            label: 'Issued',
            value:
              invoice.issued_at === null ? (
                <Words>not issued yet</Words>
              ) : (
                dayTimeText(invoice.issued_at, own)
              ),
            mono: invoice.issued_at !== null,
          },
          {
            label: 'Due',
            value:
              invoice.due_at === null ? (
                <Words>no due date</Words>
              ) : (
                `${dayText(invoice.due_at, own)} · ${dueText(invoice, {
                  now: Date.now(),
                  offset: calendar,
                })}`
              ),
          },
          // Said only when the two differ, which is after the setting was
          // changed: these dates are then not days of today's calendar.
          ...(calendar !== null && calendar !== own
            ? [
                {
                  label: 'Calendar',
                  value: `written in ${offsetName(own)}; its dates stay days of that calendar, though the business’s is now ${offsetName(calendar)}`,
                },
              ]
            : []),
          ...(invoice.state === 'void'
            ? [
                {
                  label: 'Voided',
                  value: `${dayTimeText(invoice.voided_at, calendar)} — ${invoice.void_reason}`,
                },
              ]
            : []),
          ...link('Replaces', invoice.replaces_invoice),
          ...link('Replaced by', invoice.replaced_by_invoice),
        ]}
      />

      <table className={styles.lines}>
        <thead>
          <tr>
            <th>Line</th>
            <th>Amount</th>
            {actions.edit && <th aria-label="Remove" />}
          </tr>
        </thead>
        <tbody>
          {invoice.lines.length === 0 && (
            <tr>
              <td colSpan={actions.edit ? 3 : 2}>
                <Words>
                  no lines — nothing is charged for on this invoice yet
                </Words>
              </td>
            </tr>
          )}
          {invoice.lines.map((line) => (
            <tr key={line.id}>
              <td>
                <span className={styles.lineDescription}>{isolated(line.description)}</span>
                {lineSubtitle(line, formatMoney) !== '' && (
                  <span className={styles.lineSubtitle}>{lineSubtitle(line, formatMoney)}</span>
                )}
              </td>
              <td>
                <Amount money={line.amount} />
              </td>
              {actions.edit && (
                <td>
                  <Button
                    size="sm"
                    icon={Trash2}
                    aria-label={`Remove ${line.description}`}
                    loading={removeLine.isPending}
                    onClick={() =>
                      removeLine.mutate({ invoice_id: invoice.id, line_id: line.id })
                    }
                  />
                </td>
              )}
            </tr>
          ))}
        </tbody>
        <tfoot>
          <tr>
            <td>Total</td>
            <td>
              <Amount money={invoice.total} />
            </td>
            {actions.edit && <td />}
          </tr>
        </tfoot>
      </table>

      <Refused error={removeLine.error} />
      {invoice.state === 'draft' && <RoundOffer totals={[invoice.total]} draft={invoice} />}

      {/* The sum, in the order it is done: total, less paid, less credited.
          Only an issued invoice is owed: a draft has not been asked for and
          a void one has been withdrawn, so neither has anything outstanding
          to state. */}
      {invoice.state === 'issued' && (
        <div role="group" aria-label="Settlement">
          <KeyValue
            items={settlement(invoice).map((figure) => ({
              label: figure.label,
              value: (
                <>
                  <Amount money={figure.money} muted={figure.muted} />
                  <span className={styles.rowSub}>{figure.note}</span>
                </>
              ),
            }))}
          />
        </div>
      )}

      <Payments invoice={invoice} />

      {(invoice.state === 'issued' || invoice.credits.length > 0) && (
        <div role="group" aria-label="Credit notes">
          <CreditNoteList
            credits={invoice.credits}
            calendar={calendar}
            empty="no credit note stands against this invoice — nothing has been written off"
            onVoid={setVoidingCredit}
          />
        </div>
      )}

      {blocked && <p className={styles.warning}>{blocked}</p>}

      <div className={styles.inlineGroup}>
        {actions.edit && (
          <Button icon={Plus} onClick={() => setAsking('line')}>
            Add a line…
          </Button>
        )}
        {actions.issue && (
          <Button variant="primary" icon={Send} onClick={() => setAsking('issue')}>
            Issue…
          </Button>
        )}
        {actions.pay && (
          <Button variant="primary" onClick={onPay}>
            Record a payment…
          </Button>
        )}
        {actions.credit && (
          <Button icon={ReceiptText} onClick={() => setAsking('credit')}>
            Issue a credit note…
          </Button>
        )}
        {actions.reissue && (
          <Button icon={RefreshCw} onClick={() => setAsking('reissue')}>
            Void and reissue…
          </Button>
        )}
        {actions.void && (
          <Button variant="danger" icon={Ban} onClick={() => setAsking('void')}>
            Void…
          </Button>
        )}
      </div>

      <IssueDialog
        open={asking === 'issue'}
        invoice={invoice}
        onClose={() => setAsking('none')}
      />
      <VoidDialog
        open={asking === 'void' || asking === 'reissue'}
        reissue={asking === 'reissue'}
        invoice={invoice}
        onClose={() => setAsking('none')}
        onOpenInvoice={onOpenInvoice}
      />
      <LineDialog open={asking === 'line'} invoice={invoice} onClose={() => setAsking('none')} />
      <CreditDialog
        open={asking === 'credit'}
        onClose={() => setAsking('none')}
        customerId={invoice.customer_id}
        invoice={invoice}
      />
      <VoidCreditDialog credit={voidingCredit} onClose={() => setVoidingCredit(null)} />
    </div>
  );
}

function Payments({ invoice }: { invoice: InvoiceView }) {
  const currencies = useCurrencies();
  const calendar = useCalendar();
  const [takingOff, setTakingOff] = useState<{ payment: Payment; settlement: Settlement } | null>(null);
  if (invoice.payments.length === 0) {
    return (
      <p className={styles.note}>
        <Words>
          {invoice.state === 'draft'
            ? 'a draft takes no payment: it is issued first'
            : invoice.state === 'void'
              ? 'no payment was recorded against this invoice before it was withdrawn'
              : 'no payment is recorded against this invoice — what it says is outstanding moves only with a recorded payment or a credit note'}
        </Words>
      </p>
    );
  }
  return (
    <>
      <table className={cx(styles.lines, styles.stacked)}>
        <thead>
          <tr>
            <th>Payment</th>
            <th>Settles of this invoice</th>
            <th aria-label="Actions" />
          </tr>
        </thead>
        <tbody>
          {invoice.payments.flatMap((payment) =>
            // One receipt may pay several bills. This one's part is what is
            // said here, and a part that was taken off again stays readable.
            payment.settles
              .filter((one) => one.invoice_id === invoice.id)
              .map((one) => {
                const stands = one.state === 'standing' && payment.state === 'recorded';
                return (
                  <tr key={one.id}>
                    <td>
                      <span className={styles.lineDescription}>
                        {payment.number !== null && `${payment.number}: `}
                        {formatMoney(payment.amount)} by {payment.method}
                      </span>
                      <span className={styles.lineSubtitle}>
                        {dayText(payment.at, calendar)}
                        {payment.reference === '' ? '' : ` · ${payment.reference}`}
                        {payment.state === 'void' ? ` · void: ${payment.void_reason}` : ''}
                      </span>
                      {one.state === 'taken_back' && payment.state !== 'void' && (
                        <span className={styles.lineSubtitle}>
                          taken off on {dayText(one.taken_back_at, calendar)}: {one.reason}
                        </span>
                      )}
                      {one.conversion && (
                        <span className={styles.lineSubtitle}>
                          at{' '}
                          <span className={styles.day}>
                            {rateText(one.conversion, currencies.data ?? [])}
                          </span>
                          {one.settled_exact ? '' : ' (what it settles was rounded)'}
                        </span>
                      )}
                    </td>
                    <td className={styles.right} data-label={stands ? 'settles' : 'settled'}>
                      <Amount money={one.settled} muted={!stands} />
                    </td>
                    <td>
                      {stands && (
                        <Button
                          size="sm"
                          aria-label={`Take ${payment.number ?? 'this payment'} off this invoice`}
                          onClick={() => setTakingOff({ payment, settlement: one })}
                        >
                          Take it off…
                        </Button>
                      )}
                    </td>
                  </tr>
                );
              }),
          )}
        </tbody>
      </table>
      <TakeBackDialog
        payment={takingOff?.payment ?? null}
        settlement={takingOff?.settlement}
        onClose={() => setTakingOff(null)}
      />
    </>
  );
}

function IssueDialog({
  open,
  invoice,
  onClose,
}: {
  open: boolean;
  invoice: InvoiceView;
  onClose: () => void;
}) {
  const issue = useIssueInvoice();
  const reset = issue.reset;
  const [due, setDue] = useState('');
  const [issued, setIssued] = useState('');

  useEffect(() => {
    if (open) {
      setDue('');
      setIssued('');
      reset();
    }
  }, [open, reset]);

  // An invoice's due and issue dates are days of the calendar it was drafted
  // in, and the engine reads them in that one — so the invoice's own offset,
  // not the setting, in the rare case the setting changed while it was a
  // draft. The engine takes any instant of the day meant; this sends its
  // first moment.
  const own = invoice.utc_offset_minutes;
  const dueAt = dayStart(due, own);
  const issuedAt = dayStart(issued, own);
  const unreadable =
    (due.trim() !== '' && dueAt === null) || (issued.trim() !== '' && issuedAt === null);

  const submit = (dateConfirmed = false) => {
    if (unreadable) return;
    issue.mutate(
      {
        id: invoice.id,
        ...(dueAt === null ? {} : { due_at: dueAt }),
        ...(issuedAt === null ? {} : { issued_at: issuedAt }),
        ...(dateConfirmed ? { date_confirmed: true } : {}),
      },
      {
        onSuccess: (issuedInvoice) => {
          toast.success(
            `Invoice ${issuedInvoice.number ?? ''} is issued to ${issuedInvoice.customer_name}`,
            { description: 'It is frozen now: a wrong invoice is voided and reissued.' },
          );
          onClose();
        },
      },
    );
  };

  return (
    <Dialog
      open={open}
      onClose={onClose}
      size="sm"
      title="Issue this invoice"
      description="Issuing allocates its number and freezes it: nothing recalculates an issued invoice, ever. A wrong one is voided with a reason and reissued."
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            loading={issue.isPending}
            disabled={unreadable}
            onClick={() => submit()}
          >
            Issue it
          </Button>
        </>
      }
    >
      <div className={styles.form}>
        <Refused error={issue.error} onDateRight={() => submit(true)} pending={issue.isPending} />
        <Field
          label="Due date"
          hint={`Leave it empty for your payment terms (ISP → Settings). It may be the day of issue and not a day before it, and the invoice is overdue only once that day is over. A day of the invoice’s calendar (${offsetName(
            own,
          )}); today is ${dayText(Date.now(), own)}.`}
        >
          <Input type="date" value={due} onChange={(event) => setDue(event.target.value)} />
        </Field>
        <Field
          label="Issued on"
          hint="For entering an invoice that already exists on paper. It may not be in the future; leave it empty for now."
        >
          <Input type="date" value={issued} onChange={(event) => setIssued(event.target.value)} />
        </Field>
      </div>
    </Dialog>
  );
}

function VoidDialog({
  open,
  reissue,
  invoice,
  onClose,
  onOpenInvoice,
}: {
  open: boolean;
  reissue: boolean;
  invoice: InvoiceView;
  onClose: () => void;
  onOpenInvoice: (id: string) => void;
}) {
  const voidIt = useVoidInvoice();
  const reissueIt = useReissueInvoice();
  const mutation = reissue ? reissueIt : voidIt;
  const reset = mutation.reset;
  const [reason, setReason] = useState('');

  useEffect(() => {
    if (open) {
      setReason('');
      reset();
    }
  }, [open, reset]);

  const submit = () => {
    const params = { id: invoice.id, reason: reason.trim() };
    if (reissue) {
      reissueIt.mutate(params, {
        onSuccess: (result) => {
          toast.success('Voided, and a draft replacement is ready', {
            description: sentence(result.note),
            action: { label: 'Open the draft', onSelect: () => onOpenInvoice(result.draft.id) },
          });
          onClose();
        },
      });
      return;
    }
    voidIt.mutate(params, {
      onSuccess: (voided) => {
        toast.success(`${voided.number ?? 'The draft'} is void`, {
          description: 'It is kept, and still readable: a void invoice is never deleted.',
        });
        onClose();
      },
    });
  };

  return (
    <Dialog
      open={open}
      onClose={onClose}
      size="sm"
      title={reissue ? 'Void this invoice and draft its replacement' : 'Void this invoice'}
      description={
        reissue
          ? 'The original is voided, keeps its number and stays readable; its lines are copied into a new draft that replaces it, so the correction can be made before anything is issued.'
          : 'A void invoice is never deleted: it stays, with the reason, because somebody will ask about it.'
      }
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="danger"
            loading={mutation.isPending}
            disabled={reason.trim() === ''}
            onClick={submit}
          >
            {reissue ? 'Void and reissue' : 'Void it'}
          </Button>
        </>
      }
    >
      <div className={styles.form}>
        <Refused error={mutation.error} />
        <Field label="Reason" required hint="This is what the trail will say happened.">
          <Textarea
            autoFocus
            rows={3}
            value={reason}
            onChange={(event) => setReason(event.target.value)}
            placeholder="The megabits were wrong"
          />
        </Field>
      </div>
    </Dialog>
  );
}

function LineDialog({
  open,
  invoice,
  onClose,
}: {
  open: boolean;
  invoice: InvoiceView;
  onClose: () => void;
}) {
  const currencies = useCurrencies();
  const add = useAddLine();
  const reset = add.reset;
  const [description, setDescription] = useState('');
  const [amount, setAmount] = useState('');

  useEffect(() => {
    if (open) {
      setDescription('');
      setAmount('');
      reset();
    }
  }, [open, reset]);

  const digits = digitsOf(currencies.data ?? [], invoice.currency);
  const parsed = digits === undefined ? null : parseAmount(amount, invoice.currency, digits);

  const submit = () => {
    if (!parsed?.ok) return;
    add.mutate(
      {
        invoice_id: invoice.id,
        description: description.trim(),
        amount: parsed.amount.input,
      },
      {
        onSuccess: () => {
          toast.success('The line was added');
          onClose();
        },
      },
    );
  };

  return (
    <Dialog
      open={open}
      onClose={onClose}
      size="sm"
      title="Add a line by hand"
      description={`An installation, a discount, a correction. It is in ${invoice.currency}, like the rest of this invoice, and a discount is a negative amount.`}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            loading={add.isPending}
            disabled={description.trim() === '' || parsed?.ok !== true}
            onClick={submit}
          >
            Add the line
          </Button>
        </>
      }
    >
      <div className={styles.form}>
        <Refused error={add.error} />
        <ChargeChoice
          currency={invoice.currency}
          onChoose={(charge) => {
            setDescription(charge.name);
            setAmount(charge.price.text);
          }}
        />
        <Field label="Description" required>
          <Input
            autoFocus
            value={description}
            onChange={(event) => setDescription(event.target.value)}
            placeholder="Installation"
          />
        </Field>
        <AmountField
          label="Amount"
          required
          value={amount}
          onChange={setAmount}
          currency={invoice.currency}
          currencies={currencies.data ?? []}
        />
      </div>
    </Dialog>
  );
}
