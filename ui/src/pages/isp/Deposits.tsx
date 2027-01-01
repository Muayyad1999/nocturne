/**
 * The deposits: customers' money in our drawer, and what became of each.
 *
 * It opens on the ones that are held, because that is the question: whose
 * money is here, for what, and what does it come to. The sum at the foot is
 * the engine's, over every deposit that is held and not over the rows on
 * screen.
 */

import { Vault } from 'lucide-react';
import { useMemo, useState } from 'react';
import { Link } from 'react-router';
import type { Deposit, DepositState } from '@/api/types/isp';
import { Badge } from '@/design/Badge';
import { Button } from '@/design/Button';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Select } from '@/design/Select';
import { Table, type TableColumn } from '@/design/Table';
import { Toolbar, ToolbarSpacer } from '@/design/Toolbar';
import { formatCount } from '@/lib/format';
import { dayText } from './calendar';
import { useCalendar, useCustomerNamer, useDeposits, usePaymentTotals } from './data';
import { DepositDialog, TakeDepositDialog, type DepositStep } from './DepositDialogs';
import { DEPOSIT_WORDS, depositSteps, endText, STEP_WORDS, undoneText } from './deposit-words';
import { Amount, Figures, Words } from './Figures';
import { moneySortKey } from './money';
import { cursorAfter, cursorParam, usePages } from './paging';
import styles from './isp.module.css';

const PAGE = 50;

export function Deposits() {
  const calendar = useCalendar();
  const nameOf = useCustomerNamer();
  const pages = usePages(PAGE);
  const [state, setState] = useState<'' | DepositState>('held');
  const [taking, setTaking] = useState(false);
  const [doing, setDoing] = useState<{ step: DepositStep; deposit: Deposit } | null>(null);

  const params = useMemo(
    () => ({
      ...(state === '' ? {} : { state }),
      limit: PAGE,
      ...cursorParam(pages.walked),
    }),
    [state, pages.walked],
  );
  const deposits = useDeposits(params);
  const totals = usePaymentTotals({});
  const rows = deposits.data ?? [];
  const after = cursorAfter(rows, PAGE);

  const columns: readonly TableColumn<Deposit>[] = [
    {
      id: 'at',
      header: 'When',
      required: true,
      width: 130,
      sortValue: (row) => row.at,
      cell: (row) => (
        <span className={styles.amount}>
          {dayText(row.at, calendar)}
          <span className={styles.rowSub}>{row.number}</span>
        </span>
      ),
    },
    {
      id: 'customer',
      header: 'Customer',
      width: 180,
      sortValue: (row) => nameOf(row.customer_id).toLowerCase(),
      cell: (row) => (
        <Link className={styles.wraps} to={`/isp/customer/${row.customer_id}`}>
          {nameOf(row.customer_id)}
        </Link>
      ),
    },
    {
      id: 'amount',
      header: 'Amount',
      width: 130,
      align: 'right',
      sortValue: (row) => moneySortKey(row.amount),
      cell: (row) => <Amount money={row.amount} muted={row.state !== 'held'} />,
    },
    {
      id: 'for',
      header: 'Held for',
      width: 170,
      sortValue: (row) => row.held_for,
      cell: (row) => (
        <span className={styles.wraps}>
          {row.held_for === '' ? <Words>nobody wrote it down</Words> : row.held_for}
          {row.note !== '' && <span className={styles.rowSub}>{row.note}</span>}
        </span>
      ),
    },
    {
      id: 'method',
      header: 'How',
      width: 130,
      sortValue: (row) => row.method,
      cell: (row) => (
        <span className={styles.wraps}>
          {row.method}
          {row.taken_by !== '' && <span className={styles.rowSub}>by {row.taken_by}</span>}
        </span>
      ),
    },
    {
      id: 'state',
      header: 'State',
      sortValue: (row) => row.state,
      cell: (row) => (
        <span className={styles.wraps}>
          <Badge tone={DEPOSIT_WORDS[row.state].tone} variant="outline">
            {DEPOSIT_WORDS[row.state].label}
          </Badge>
          {row.state !== 'held' && (
            <span className={styles.rowSub}>{endText(row, calendar)}</span>
          )}
          {undoneText(row, calendar).map((line) => (
            <span key={line} className={styles.rowSub}>
              {line}
            </span>
          ))}
        </span>
      ),
    },
  ];

  if (deposits.isError) {
    return (
      <div className={styles.scrollPane}>
        <ErrorState
          title="The deposits could not be read"
          error={deposits.error}
          onRetry={() => void deposits.refetch()}
        />
      </div>
    );
  }

  return (
    <div className={styles.pane}>
      <Toolbar className={styles.toolbar}>
        <Select
          className={styles.filter}
          aria-label="Which deposits"
          value={state}
          onChange={(event) => {
            setState(event.target.value as '' | DepositState);
            pages.reset();
          }}
          options={[
            { value: 'held', label: 'Held now' },
            { value: 'given_back', label: 'Given back' },
            { value: 'kept', label: 'Kept' },
            { value: 'void', label: 'Void' },
            { value: '', label: 'All of them' },
          ]}
        />
        <ToolbarSpacer />
        <Button variant="primary" icon={Vault} onClick={() => setTaking(true)}>
          Take a deposit…
        </Button>
      </Toolbar>

      <div className={styles.tableWrap}>
        <Table
          id="isp.deposits"
          aria-label="Deposits"
          columns={columns}
          rows={rows}
          rowKey={(row) => row.id}
          loading={deposits.isPending}
          fill
          defaultSort={{ columnId: 'at', direction: 'desc' }}
          rowActions={(row) =>
            depositSteps(row).map((step) => ({
              label: STEP_WORDS[step],
              ...(step === 'void' ? { tone: 'danger' as const } : {}),
              onSelect: () => setDoing({ step, deposit: row }),
            }))
          }
          empty={
            <EmptyState
              icon={Vault}
              size="compact"
              title={state === 'held' ? 'No deposit is held' : 'No deposit like that'}
              description="A deposit is money a customer leaves here for something of ours they took home, like a router. It is theirs until it is given back or kept."
              action={
                <Button variant="primary" icon={Vault} onClick={() => setTaking(true)}>
                  Take a deposit…
                </Button>
              }
            />
          }
        />
        <div className={styles.sums} role="group" aria-label="What they come to">
          <span className={styles.sum}>
            <span className={styles.statLabel}>Held now</span>
            {totals.isError ? (
              <Words>the sum could not be read</Words>
            ) : totals.data ? (
              <Figures totals={totals.data.deposits_held} layout="inline" />
            ) : (
              <Words>adding up…</Words>
            )}
            <span className={styles.count}>customers’ money, in no sum of payments</span>
          </span>
        </div>
        <div className={styles.paging}>
          <span className={styles.count}>
            {rows.length === 0
              ? 'nothing on this page'
              : `${formatCount(pages.first)}–${formatCount(pages.first - 1 + rows.length)}`}
          </span>
          <ToolbarSpacer />
          <Button
            size="sm"
            disabled={!pages.hasPrevious || deposits.isFetching}
            onClick={pages.previous}
          >
            Previous
          </Button>
          <Button
            size="sm"
            disabled={after === null || deposits.isFetching}
            onClick={() => {
              if (after !== null) pages.next(after);
            }}
          >
            Next
          </Button>
        </div>
      </div>

      <TakeDepositDialog open={taking} onClose={() => setTaking(false)} />
      <DepositDialog
        step={doing?.step ?? null}
        deposit={doing?.deposit ?? null}
        onClose={() => setDoing(null)}
      />
    </div>
  );
}
