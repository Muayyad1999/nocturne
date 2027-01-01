/**
 * Who owes what, for how long, and what to do about it: a list to work
 * through with a telephone ({@link ToRing}), and beneath it the ages.
 *
 * The list is the engine's, in the order to work through it: a promise whose
 * day has come, then the longest overdue, then what is not due yet, and at
 * the end whoever named a day that is still to come. Everything ringing them
 * takes is in the row: the phone, where they are, what is overdue, and the
 * money of theirs we already hold, which stands beside what they owe and is
 * never taken off it until somebody sets it against their bills.
 *
 * The ages are one report per currency, side by
 * side, because an amount owed in dinars and an amount owed in dollars are
 * two facts and adding them would be a third thing that is not true. The
 * engine returns them that way and has nowhere to put a total across them;
 * neither has this screen.
 *
 * The first band is "not yet due", and it is not coloured as late, because it
 * is not. A customer with nothing overdue has `oldest_days: null`, which is
 * written as a sentence rather than as nought days. What is overdue, and by
 * how many days, is the engine's reading in the business's calendar.
 *
 * Beside the debts, and never taken off them, is what stands in customers'
 * favour: invoices settled beyond their total. It has its own card per
 * currency, because a customer who owes on one invoice and is in credit on
 * another should not be chased as if the credit did not exist — and because
 * nobody has set the one against the other.
 *
 * And nothing here cuts anybody off. Arrears are a record: `nocturne-isp` has
 * no write path to a device, so the screen says who is behind and leaves the
 * decision where it belongs.
 */

import { Banknote, FileDown } from 'lucide-react';
import { useMemo, useState } from 'react';
import { Link } from 'react-router';
import type { AgedReport, FavourReport } from './ageing';
import type { Arrears as ArrearsData, Bucket, CustomerArrears } from '@/api/types/isp';
import { Badge } from '@/design/Badge';
import { Button } from '@/design/Button';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Panel } from '@/design/Panel';
import { ProgressBar } from '@/design/ProgressBar';
import { SearchInput } from '@/design/SearchInput';
import { Select } from '@/design/Select';
import { Skeleton } from '@/design/Skeleton';
import { Table, type TableColumn } from '@/design/Table';
import { Toolbar, ToolbarSpacer } from '@/design/Toolbar';
import { download } from '@/lib/download';
import { formatCount, plural } from '@/lib/format';
import {
  bucketMeaning,
  bucketTone,
  byCurrency,
  inFavour,
  oldestText,
  oldestTone,
  BOOKKEEPING_NOTE,
} from './ageing';
import { named } from './bidi';
import { dayText, dayTimeText } from './calendar';
import { sentence } from './closing';
import { useArrears, useCalendar, useCustomer } from './data';
import { Amount, Dated, Figures, Words } from './Figures';
import { InvoiceDrawer } from './InvoiceDrawer';
import { moneySortKey } from './money';
import { PaymentDialog } from './PaymentDialog';
import { PromiseDialog, type PromiseTarget } from './PromiseDialog';
import { SettleDialog, type SettleTarget } from './ReceiptDialogs';
import { STATE_WORDS } from './records';
import { StateDialog } from './StateDialog';
import {
  dialled,
  EVERYBODY,
  holdsOnAccount,
  promiseWords,
  towersOf,
  workCsv,
  worked,
  type WorkChoice,
} from './worklist';
import styles from './isp.module.css';

export interface ArrearsProps {
  /** One customer's ageing, for their own page. */
  customerId?: string;
  /** Inside a customer's page the heading and the standing note are already there. */
  compact?: boolean;
}

export function Arrears({ customerId, compact = false }: ArrearsProps) {
  const arrears = useArrears(customerId);
  const calendar = useCalendar();

  if (arrears.isError) {
    return (
      <div className={compact ? undefined : styles.scrollPane}>
        <ErrorState
          size={compact ? 'compact' : 'page'}
          title="The arrears could not be read"
          error={arrears.error}
          onRetry={() => void arrears.refetch()}
        />
      </div>
    );
  }

  if (arrears.isPending) {
    return (
      <div className={compact ? undefined : styles.scrollPane}>
        <Skeleton shape="block" height={compact ? 120 : 260} />
      </div>
    );
  }

  const reports = byCurrency(arrears.data);
  // On a customer's own page their balance already says what is in their
  // favour; here it is the report's second half.
  const favour = compact ? [] : inFavour(arrears.data);

  if (reports.length === 0 && favour.length === 0) {
    const nothing = (
      <EmptyState
        icon={Banknote}
        size="compact"
        title="Nothing is owed"
        description="No issued invoice is short. This is a reading of the ledger at this moment, not a claim that nothing has been billed."
      />
    );
    return compact ? nothing : <div className={styles.scrollPane}>{nothing}</div>;
  }

  const body = (
    <>
      {!compact && (
        <p className={styles.note}>
          {BOOKKEEPING_NOTE}{' '}
          <span className={styles.quiet}>As of <Dated>{`${dayTimeText(arrears.data.as_of, calendar)}.`}</Dated></span>
        </p>
      )}
      {reports.length === 0 && (
        <p className={styles.note}>
          <Words>nothing is owed: no issued invoice is short</Words>
        </p>
      )}
      {!compact && arrears.data.customers.length > 0 && <ToRing arrears={arrears.data} />}
      <div className={styles.cards}>
        {reports.map((report) => (
          <CurrencyCard key={report.currency} report={report} compact={compact} />
        ))}
        {favour.map((report) => (
          <FavourCard key={report.currency} report={report} />
        ))}
      </div>
      {!compact && <p className={styles.quiet}>{sentence(arrears.data.note)}</p>}
    </>
  );

  return compact ? body : <div className={styles.scrollPane}>{body}</div>;
}

/** Everybody who owes, a row each: who to ring next, and what to do when they answer. */
function ToRing({ arrears }: { arrears: ArrearsData }) {
  const calendar = useCalendar();
  const [filter, setFilter] = useState(EVERYBODY);
  const [paying, setPaying] = useState<CustomerArrears | null>(null);
  const [promising, setPromising] = useState<PromiseTarget | null>(null);
  const [settling, setSettling] = useState<SettleTarget | null>(null);
  const [suspending, setSuspending] = useState<string | null>(null);
  const [openInvoice, setOpenInvoice] = useState<string | null>(null);
  // The row does not carry the whole record, and the dialog says what of it
  // stays as it is, so it is read when it is asked for.
  const suspended = useCustomer(suspending, 50);

  const everybody = arrears.customers;
  const rows = useMemo(() => worked(everybody, filter), [everybody, filter]);
  const towers = useMemo(() => towersOf(everybody), [everybody]);

  const columns: readonly TableColumn<CustomerArrears>[] = [
    {
      id: 'customer',
      header: 'Customer',
      required: true,
      width: 180,
      sortValue: (row) => row.customer_name.toLowerCase(),
      cell: (row) => (
        <span className={styles.wraps}>
          <Link to={`/isp/customer/${row.customer_id}`}>{row.customer_name}</Link>
          <span className={styles.rowSub}>
            {row.code !== '' && `${row.code} `}
            {row.state !== 'active' && (
              <Badge tone={STATE_WORDS[row.state].tone} variant="outline">
                {STATE_WORDS[row.state].label}
              </Badge>
            )}
          </span>
        </span>
      ),
    },
    {
      id: 'ring',
      header: 'Phone and address',
      cell: (row) => <Ring row={row} />,
    },
    {
      id: 'owed',
      header: 'Owed',
      width: 150,
      align: 'right',
      sortValue: (row) => moneySortKey(row.outstanding),
      cell: (row) => (
        <span className={styles.amount}>
          <Amount money={row.outstanding} />
          <span className={styles.rowSub}>{plural(row.invoices, 'invoice')}</span>
          <button
            type="button"
            className={styles.linkButton}
            aria-label={`Record a payment from ${row.customer_name}`}
            onClick={() => setPaying(row)}
          >
            Record a payment
          </button>
        </span>
      ),
    },
    {
      id: 'overdue',
      header: 'Overdue',
      width: 150,
      align: 'right',
      sortValue: (row) => row.oldest_days ?? -1,
      cell: (row) =>
        row.oldest_days === null ? (
          <Words>{oldestText(null)}</Words>
        ) : (
          <span className={styles.amount}>
            <Amount money={row.overdue} />
            <span className={styles.rowSub}>
              <Badge tone={oldestTone(row.oldest_days)} variant="outline">
                {oldestText(row.oldest_days)}
              </Badge>
            </span>
          </span>
        ),
    },
    {
      id: 'promise',
      header: 'Promised',
      width: 150,
      sortValue: (row) => row.promise?.day ?? '',
      cell: (row) => <PromiseCell row={row} onChange={() => setPromising(row)} />,
    },
    {
      id: 'held',
      header: 'We hold of theirs',
      width: 160,
      cell: (row) => (
        <span className={styles.wraps}>
          {row.on_account.length > 0 && (
            <span className={styles.paysLine}>
              <Figures totals={row.on_account} /> <span className={styles.words}>on account</span>
            </span>
          )}
          {holdsOnAccount(row) && (
            <button
              type="button"
              className={styles.linkButton}
              aria-label={`Set ${row.customer_name}’s money against their bills`}
              onClick={() => setSettling(row)}
            >
              Set against their bills
            </button>
          )}
          {row.deposits.length > 0 && (
            <span className={styles.paysLine}>
              <Figures totals={row.deposits} /> <span className={styles.words}>deposit</span>
            </span>
          )}
          {row.on_account.length === 0 && row.deposits.length === 0 && <Words>nothing</Words>}
        </span>
      ),
    },
  ];

  return (
    <Panel title="Who to ring" padding="none">
      <Toolbar className={styles.toolbar}>
        <SearchInput
          className={styles.search}
          aria-label="Find a customer who owes"
          placeholder="Name, number, phone or address"
          value={filter.search}
          onChange={(search) => setFilter({ ...filter, search })}
        />
        <Select
          className={styles.filter}
          aria-label="Who owes"
          value={filter.choice}
          onChange={(event) =>
            setFilter({ ...filter, choice: event.target.value as WorkChoice })
          }
          options={[
            { value: 'all', label: 'Everybody' },
            { value: 'overdue', label: 'Overdue' },
            { value: 'promised', label: 'Promised a day' },
          ]}
        />
        {(towers.length > 1 || filter.tower !== '') && (
          <Select
            className={styles.filter}
            aria-label="Tower"
            value={filter.tower}
            onChange={(event) => setFilter({ ...filter, tower: event.target.value })}
            options={[{ value: '', label: 'Every tower' }, ...towers]}
          />
        )}
        {arrears.by_currency.length > 1 && (
          <Select
            className={styles.filter}
            aria-label="Currency"
            value={filter.currency}
            onChange={(event) => setFilter({ ...filter, currency: event.target.value })}
            options={[
              { value: '', label: 'Every currency' },
              ...arrears.by_currency.map((one) => ({
                value: one.currency,
                label: `Owed in ${one.currency}`,
              })),
            ]}
          />
        )}
        <ToolbarSpacer />
        <span className={styles.count}>
          {rows.length === everybody.length
            ? plural(rows.length, 'row')
            : `${formatCount(rows.length)} of ${formatCount(everybody.length)} rows`}
        </span>
        <Button
          icon={FileDown}
          disabled={rows.length === 0 || calendar === null}
          onClick={() =>
            download(
              `arrears-${dayText(arrears.as_of, calendar)}.csv`,
              workCsv(rows),
              'text/csv;charset=utf-8',
            )
          }
        >
          Save as a file
        </Button>
      </Toolbar>
      <Table
        id="isp.arrears"
        aria-label="Who to ring"
        columns={columns}
        rows={rows}
        rowKey={(row) => `${row.customer_id} ${row.outstanding.currency}`}
        maxHeight={560}
        rowActions={(row) => [
          { label: 'Record a payment…', onSelect: () => setPaying(row) },
          {
            label: row.promise ? 'Change the promise…' : 'They named a day…',
            onSelect: () => setPromising(row),
          },
          ...(holdsOnAccount(row)
            ? [
                {
                  label: 'Set their money against their bills…',
                  onSelect: () => setSettling(row),
                },
              ]
            : []),
          ...(row.state === 'active'
            ? [{ label: 'Mark suspended…', onSelect: () => setSuspending(row.customer_id) }]
            : []),
        ]}
        empty={
          <EmptyState
            icon={Banknote}
            size="compact"
            title="Nobody like that owes anything"
            description="Everybody who owes is hidden by the choices above."
            action={<Button onClick={() => setFilter(EVERYBODY)}>Show everybody who owes</Button>}
          />
        }
      />

      <PaymentDialog
        open={paying !== null}
        onClose={() => setPaying(null)}
        customerId={paying?.customer_id}
        defaultCurrency={paying?.outstanding.currency}
      />
      <PromiseDialog target={promising} onClose={() => setPromising(null)} />
      <SettleDialog target={settling} onClose={() => setSettling(null)} />
      {suspending !== null && suspended.isError && (
        <ErrorState
          size="compact"
          title="Their account could not be read"
          error={suspended.error}
          onRetry={() => void suspended.refetch()}
        />
      )}
      <StateDialog
        change={
          suspending !== null && suspended.data
            ? { customer: suspended.data.customer, to: 'suspended' }
            : null
        }
        onClose={() => setSuspending(null)}
        onOpenInvoice={setOpenInvoice}
      />
      <InvoiceDrawer
        invoiceId={openInvoice}
        onClose={() => setOpenInvoice(null)}
        onOpenInvoice={setOpenInvoice}
      />
    </Panel>
  );
}

/** How to reach them: the number, ready to dial, and where they are. */
function Ring({ row }: { row: CustomerArrears }) {
  const dial = dialled(row.phone);
  const where = [named(row.address), row.tower ?? ''].filter((part) => part !== '').join(' · ');
  return (
    <span className={styles.wraps}>
      {row.phone === '' ? (
        <Words>no phone recorded</Words>
      ) : dial === null ? (
        <span dir="ltr">{row.phone}</span>
      ) : (
        <a href={dial} dir="ltr" className={styles.figure}>
          {row.phone}
        </a>
      )}
      <span className={styles.rowSub}>
        {where === '' ? <Words>no address recorded</Words> : where}
      </span>
    </span>
  );
}

function PromiseCell({ row, onChange }: { row: CustomerArrears; onChange: () => void }) {
  const words = row.promise && promiseWords(row.promise);
  return (
    <span className={styles.wraps}>
      <button
        type="button"
        className={styles.linkButton}
        aria-label={`${words ? 'Change' : 'Write down'} the day ${row.customer_name} named`}
        onClick={onChange}
      >
        {words ? <Dated>{words.label}</Dated> : 'write down a day'}
      </button>
      {row.promise && row.promise.note !== '' && (
        <span className={styles.rowSub}>{row.promise.note}</span>
      )}
    </span>
  );
}

function CurrencyCard({ report, compact }: { report: AgedReport; compact: boolean }) {
  const { report: aged } = report;
  // On a customer's own page the figures are already above this, and the
  // customer is themselves: what is left to say is how old it is, so the
  // bands that have an invoice in them are the whole card.
  const bands = compact ? aged.buckets.filter((bucket) => bucket.invoices > 0) : aged.buckets;
  return (
    <Panel title={`Owed in ${aged.currency}`} padding="none">
      <div className={styles.panelBody}>
        {!compact && (
          <div className={styles.stats}>
            <div className={styles.statGroup}>
              <span className={styles.statLabel}>Owed</span>
              <Amount money={aged.total} className={styles.statValue} />
              <span className={styles.quiet}>
                {plural(aged.invoices, 'invoice')} · {plural(aged.customers, 'customer')}
              </span>
            </div>
            <div className={styles.statGroup}>
              <span className={styles.statLabel}>Not yet due</span>
              <Amount money={aged.not_yet_due} className={styles.statValue} />
              <span className={styles.quiet}>owed, and nobody is late</span>
            </div>
            <div className={styles.statGroup}>
              <span className={styles.statLabel}>Overdue</span>
              <Amount money={aged.overdue} className={styles.statValue} />
              <span className={styles.quiet}>the due day is over</span>
            </div>
          </div>
        )}

        <ul className={styles.buckets}>
          {bands.map((bucket) => (
            <BucketRow key={bucket.label} bucket={bucket} totalMinor={aged.total.minor} />
          ))}
        </ul>
      </div>
    </Panel>
  );
}

/** What stands in customers' favour in one currency. Beside the debts, never off them. */
function FavourCard({ report }: { report: FavourReport }) {
  return (
    <Panel title={`In customers’ favour, in ${report.currency}`} padding="none">
      <div className={styles.panelBody}>
        <div className={styles.stats}>
          <div className={styles.statGroup}>
            <span className={styles.statLabel}>Settled beyond the total</span>
            <Amount money={report.total} className={styles.statValue} />
            <span className={styles.quiet}>
              paid or credited past what an invoice charged; not taken off anything owed
            </span>
          </div>
        </div>
        <table className={styles.lines}>
          <thead>
            <tr>
              <th>Customer</th>
              <th>In their favour</th>
            </tr>
          </thead>
          <tbody>
            {report.customers.map((row) => (
              <tr key={`${row.customer_id}-${row.overpaid.currency}`}>
                <td>
                  <Link to={`/isp/customer/${row.customer_id}`}>{row.customer_name}</Link>
                  <span className={styles.lineSubtitle}>
                    {plural(row.invoices, 'invoice')} ·{' '}
                    <Badge tone={STATE_WORDS[row.state].tone} variant="outline">
                      {STATE_WORDS[row.state].label}
                    </Badge>
                  </span>
                </td>
                <td>
                  <Amount money={row.overpaid} />
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </Panel>
  );
}

function BucketRow({ bucket, totalMinor }: { bucket: Bucket; totalMinor: number }) {
  // The bar is a proportion of this currency's own total, for the eye only:
  // the figure beside it is the amount, and no number is derived from this.
  const share = totalMinor === 0 ? 0 : (bucket.amount.minor / totalMinor) * 100;
  return (
    <li className={styles.bucket}>
      <span className={styles.bucketLabel} title={bucketMeaning(bucket)}>
        {bucket.label}
      </span>
      <ProgressBar
        kind="meter"
        value={share}
        tone={bucketTone(bucket)}
        size="sm"
        valueText={`${bucket.amount.text} ${bucket.amount.currency}`}
        aria-label={`${bucket.label}: ${bucket.amount.text} ${bucket.amount.currency}`}
      />
      <span className={styles.bucketCount}>
        <Amount money={bucket.amount} />
        <span className={styles.rowSub}>{plural(bucket.invoices, 'invoice')}</span>
      </span>
    </li>
  );
}
