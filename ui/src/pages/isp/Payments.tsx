/**
 * The payments: what came in, in the currency it came in, and what each
 * receipt settles.
 *
 * It is also the day's cash. Filtered to today and to cash, the line at the
 * foot is what should be in the drawer, currency by currency: the engine adds
 * up **all** the payments the filter finds (`isp.payments.totals`) and not the
 * page on screen. Deposits stand beside it and in no sum: that money is in the
 * same drawer and is not ours.
 *
 * A payment is never deleted. One recorded in error is **voided** with its own
 * reason, and both records stay. One against the wrong bill is taken off it,
 * which is not the same: the money did come. A credit note is not a payment
 * and is not in this list: nothing was received.
 *
 * Each receipt says which bills it pays and how much of each, with the rate it
 * was taken at exactly as it was quoted, worked out once and never recomputed;
 * and what is left of it, which stands on account. Those sentences are read
 * whole: the cell wraps, and its row grows with it.
 *
 * `isp.payments` carries the customer's id and not their name, so the names
 * come from a page of customers (`data.ts: useCustomerNamer`), and a row
 * whose customer is not in it still links to their page (see `NOTES.md`).
 *
 * The list mixes currencies, so "Received" sorts within a currency and never
 * across them, and the day a payment is listed under is a day of the
 * business's calendar.
 *
 * The list is newest first, and Next continues after the last payment on
 * screen: payments recorded while somebody reads it sort in front, and a page
 * asked for by a count of rows would show some of this one again
 * (`paging.ts`). Its columns fit the smallest window the application
 * supports, State included.
 */

import { HandCoins } from 'lucide-react';
import { useMemo, useState } from 'react';
import { Link } from 'react-router';
import type { Payment, PaymentsParams, PaymentState } from '@/api/types/isp';
import { Badge } from '@/design/Badge';
import { Button } from '@/design/Button';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Input } from '@/design/Input';
import { Select } from '@/design/Select';
import { Table, type TableColumn } from '@/design/Table';
import { Toolbar, ToolbarSpacer } from '@/design/Toolbar';
import { formatCount, plural } from '@/lib/format';
import { dayText } from './calendar';
import { useCalendar, useCustomerNamer, usePayments, usePaymentTotals } from './data';
import { ANY_DAY, daysText, daysWindow, stretchChoices, type Stretch } from './days-filter';
import { Amount, Figures, Words } from './Figures';
import { InvoiceDrawer } from './InvoiceDrawer';
import { moneySortKey } from './money';
import { cursorAfter, cursorParam, usePages } from './paging';
import { PaymentDialog } from './PaymentDialog';
import { ReceiptPays } from './ReceiptPays';
import { SettleDialog, TakeBackDialog, VoidPaymentDialog, type SettleTarget } from './ReceiptDialogs';
import { receiptActions, receiptState } from './receipts';
import styles from './isp.module.css';

const PAGE = 50;
/** An option's value: all of them, or one name, which may itself be empty. */
const ALL = '';
const only = (name: string) => `=${name}`;

export function Payments() {
  const calendar = useCalendar();
  const pages = usePages(PAGE);
  const [state, setState] = useState('');
  const [days, setDays] = useState(ANY_DAY);
  const [method, setMethod] = useState(ALL);
  const [person, setPerson] = useState(ALL);
  const [recording, setRecording] = useState(false);
  const [voiding, setVoiding] = useState<Payment | null>(null);
  const [settling, setSettling] = useState<SettleTarget | null>(null);
  const [takingBack, setTakingBack] = useState<Payment | null>(null);
  const [openInvoice, setOpenInvoice] = useState<string | null>(null);

  // Read each time and not once: this page stays open overnight, and "Today"
  // in the morning is not yesterday's drawer. The window is made of whole days,
  // so the list is asked for again when the day changes and not before.
  const now = Date.now();
  const found = daysWindow(days, now, calendar);
  const since = found.ok ? found.window.since : undefined;
  const until = found.ok ? found.window.until : undefined;
  const filter: PaymentsParams = useMemo(
    () => ({
      ...(state === '' ? {} : { state: state as PaymentState }),
      ...(since === undefined ? {} : { since }),
      ...(until === undefined ? {} : { until }),
      ...(method === ALL ? {} : { method: method.slice(1) }),
      ...(person === ALL ? {} : { taken_by: person.slice(1) }),
    }),
    [state, since, until, method, person],
  );
  const params = useMemo(
    () => ({ ...filter, limit: PAGE, ...cursorParam(pages.walked) }),
    [filter, pages.walked],
  );

  const payments = usePayments(params);
  const totals = usePaymentTotals(filter);
  const nameOf = useCustomerNamer();
  const rows = found.ok ? (payments.data ?? []) : [];
  const after = cursorAfter(rows, PAGE);
  const filtered = state !== '' || days.stretch !== 'any' || method !== ALL || person !== ALL;
  /** Any change of what is listed begins at its first page. */
  const choose = (change: () => void) => {
    change();
    pages.reset();
  };

  const columns: readonly TableColumn<Payment>[] = [
    {
      id: 'at',
      header: 'When',
      required: true,
      width: 130,
      sortValue: (row) => row.at,
      cell: (row) => (
        <span className={styles.amount}>
          {dayText(row.at, calendar)}
          <span className={styles.rowSub}>{row.number ?? 'not numbered'}</span>
        </span>
      ),
    },
    {
      id: 'customer',
      header: 'Customer',
      width: 160,
      sortValue: (row) => nameOf(row.customer_id).toLowerCase(),
      cell: (row) => (
        <Link className={styles.wraps} to={`/isp/customer/${row.customer_id}`}>
          {nameOf(row.customer_id)}
        </Link>
      ),
    },
    {
      id: 'amount',
      header: 'Received',
      width: 130,
      align: 'right',
      sortValue: (row) => moneySortKey(row.amount),
      cell: (row) => <Amount money={row.amount} muted={row.state === 'void'} />,
    },
    {
      id: 'pays',
      header: 'Pays',
      cell: (row) => <ReceiptPays payment={row} onOpenInvoice={setOpenInvoice} />,
    },
    {
      id: 'method',
      header: 'How',
      width: 140,
      sortValue: (row) => row.method,
      cell: (row) => (
        <span className={styles.wraps}>
          {row.method}
          {row.reference !== '' && <span className={styles.rowSub}>{row.reference}</span>}
          {row.taken_by !== '' && <span className={styles.rowSub}>by {row.taken_by}</span>}
        </span>
      ),
    },
    {
      id: 'state',
      header: 'State',
      width: 150,
      sortValue: (row) => receiptState(row).label,
      cell: (row) => {
        const words = receiptState(row);
        return (
          <span className={styles.wraps}>
            <Badge tone={words.tone} variant="outline">
              {words.label}
            </Badge>
            {row.state === 'void' && <span className={styles.rowSub}>{row.void_reason}</span>}
          </span>
        );
      },
    },
  ];

  if (payments.isError) {
    return (
      <div className={styles.scrollPane}>
        <ErrorState
          title="The payments could not be read"
          error={payments.error}
          onRetry={() => void payments.refetch()}
        />
      </div>
    );
  }

  const ways = totals.data?.by_method ?? [];
  const people = totals.data?.by_person ?? [];

  return (
    <div className={styles.pane}>
      <Toolbar className={styles.toolbar}>
        <Select
          className={styles.filter}
          aria-label="Which days"
          value={days.stretch}
          onChange={(event) =>
            choose(() => setDays({ ...days, stretch: event.target.value as Stretch }))
          }
          options={stretchChoices(now, calendar)}
        />
        {days.stretch === 'days' && (
          <>
            <Input
              type="date"
              className={styles.filter}
              aria-label="From"
              value={days.from}
              onChange={(event) => choose(() => setDays({ ...days, from: event.target.value }))}
            />
            <Input
              type="date"
              className={styles.filter}
              aria-label="To"
              value={days.to}
              onChange={(event) => choose(() => setDays({ ...days, to: event.target.value }))}
            />
          </>
        )}
        <Select
          className={styles.filter}
          aria-label="Way of paying"
          value={method}
          onChange={(event) => choose(() => setMethod(event.target.value))}
          options={[
            { value: ALL, label: 'Any way of paying' },
            ...withChosen(ways, method).map((name) => ({ value: only(name), label: name })),
          ]}
        />
        {(people.some((row) => row.name !== '') || person !== ALL) && (
          <Select
            className={styles.filter}
            aria-label="Who took it"
            value={person}
            onChange={(event) => choose(() => setPerson(event.target.value))}
            options={[
              { value: ALL, label: 'Taken by anybody' },
              ...withChosen(people, person).map((name) => ({
                value: only(name),
                label: name === '' ? 'Nobody is named' : name,
              })),
            ]}
          />
        )}
        <Select
          className={styles.filter}
          aria-label="Payment state"
          value={state}
          onChange={(event) => choose(() => setState(event.target.value))}
          options={[
            { value: '', label: 'Recorded and void' },
            { value: 'recorded', label: 'Recorded' },
            { value: 'void', label: 'Void' },
          ]}
        />
        <ToolbarSpacer />
        <Button variant="primary" icon={HandCoins} onClick={() => setRecording(true)}>
          Record a payment…
        </Button>
      </Toolbar>

      {!found.ok && (
        <p className={styles.error} role="alert">
          {found.error}
        </p>
      )}

      <div className={styles.tableWrap}>
        <Table
          id="isp.payments"
          aria-label="Payments"
          columns={columns}
          rows={rows}
          rowKey={(row) => row.id}
          loading={found.ok && payments.isPending}
          fill
          defaultSort={{ columnId: 'at', direction: 'desc' }}
          rowActions={(row) => {
            const actions = receiptActions(row);
            return [
              ...(actions.settle
                ? [
                    {
                      label: 'Set against a bill…',
                      onSelect: () =>
                        setSettling({
                          customer_id: row.customer_id,
                          customer_name: nameOf(row.customer_id),
                          payment: row,
                        }),
                    },
                  ]
                : []),
              ...(actions.takeBack
                ? [{ label: 'Take off a bill…', onSelect: () => setTakingBack(row) }]
                : []),
              ...(actions.void
                ? [
                    {
                      label: 'Void…',
                      tone: 'danger' as const,
                      onSelect: () => setVoiding(row),
                    },
                  ]
                : []),
            ];
          }}
          empty={
            filtered ? (
              <EmptyState
                icon={HandCoins}
                size="compact"
                title="No payment like that"
                description="Nothing was recorded that fits the choices above."
                action={
                  <Button
                    onClick={() =>
                      choose(() => {
                        setState('');
                        setDays(ANY_DAY);
                        setMethod(ALL);
                        setPerson(ALL);
                      })
                    }
                  >
                    Show every payment
                  </Button>
                }
              />
            ) : (
              <EmptyState
                icon={HandCoins}
                size="compact"
                title="No payments recorded"
                description="A payment is what was actually received, and nothing else marks an invoice paid. An amount that was written off instead is a credit note, which is not listed here: it is not money."
                action={
                  <Button variant="primary" icon={HandCoins} onClick={() => setRecording(true)}>
                    Record a payment…
                  </Button>
                }
              />
            )
          }
        />

        {found.ok && (
          <div className={styles.sums} role="group" aria-label="What they come to">
            {totals.isError ? (
              <span className={styles.note}>
                The sums could not be read.{' '}
                <button
                  type="button"
                  className={styles.linkButton}
                  onClick={() => void totals.refetch()}
                >
                  Read them again
                </button>
              </span>
            ) : !totals.data ? (
              <Words>adding up…</Words>
            ) : state === 'void' ? (
              <Words>a void payment was never received, so these come to nothing</Words>
            ) : (
              <>
                <span className={styles.sum}>
                  <span className={styles.statLabel}>Received {daysText(days, now, calendar)}</span>
                  <Figures totals={totals.data.received} layout="inline" />
                  <span className={styles.count}>{plural(totals.data.payments, 'payment')}</span>
                </span>
                {method === ALL &&
                  ways.length > 1 &&
                  ways.map((way) => (
                    <span key={way.name} className={styles.sum}>
                      <span className={styles.statLabel}>{way.name}</span>
                      <Figures totals={way.received} layout="inline" />
                    </span>
                  ))}
                {(
                  [
                    ['Deposits taken', totals.data.deposits_taken],
                    ['Deposits given back', totals.data.deposits_given_back],
                    ['Deposits kept', totals.data.kept_deposits],
                  ] as const
                ).map(
                  ([label, sums]) =>
                    sums.length > 0 && (
                      <span key={label} className={styles.sum}>
                        <span className={styles.statLabel}>{label}</span>
                        <Figures totals={sums} layout="inline" />
                        <span className={styles.count}>not in it</span>
                      </span>
                    ),
                )}
              </>
            )}
          </div>
        )}

        <div className={styles.paging}>
          <span className={styles.count}>
            {rows.length === 0
              ? 'nothing on this page'
              : `${formatCount(pages.first)}–${formatCount(pages.first - 1 + rows.length)}`}
          </span>
          <ToolbarSpacer />
          <Button
            size="sm"
            disabled={!pages.hasPrevious || payments.isFetching}
            onClick={pages.previous}
          >
            Previous
          </Button>
          <Button
            size="sm"
            disabled={after === null || payments.isFetching}
            onClick={() => {
              if (after !== null) pages.next(after);
            }}
          >
            Next
          </Button>
        </div>
      </div>

      <PaymentDialog open={recording} onClose={() => setRecording(false)} />
      <SettleDialog target={settling} onClose={() => setSettling(null)} />
      <TakeBackDialog payment={takingBack} onClose={() => setTakingBack(null)} />
      <VoidPaymentDialog payment={voiding} onClose={() => setVoiding(null)} />
      <InvoiceDrawer
        invoiceId={openInvoice}
        onClose={() => setOpenInvoice(null)}
        onOpenInvoice={setOpenInvoice}
      />
    </div>
  );
}

/** The names to choose from, and the one that is chosen though no payment has it now. */
function withChosen(rows: readonly { name: string }[], chosen: string): string[] {
  const names = rows.map((row) => row.name);
  const name = chosen.slice(1);
  return chosen === ALL || names.includes(name) ? names : [...names, name];
}
