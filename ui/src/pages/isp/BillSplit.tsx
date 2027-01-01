/**
 * Which bills money pays, and how much of each: seen before it is written.
 *
 * Every bill of theirs that is not paid is here, the longest due first, which
 * is the order money goes to them in. A tick is a bill it may pay. With none
 * ticked the money stands on account, and that is a choice somebody made and
 * not what a form happened to begin with: 75,000 dinars for three months once
 * ended up there unseen, with all three bills still open.
 *
 * The figures are the engine's, for exactly the payment on screen. While they
 * are being worked out the column is empty rather than out of date.
 */

import type { Money, SplitRow } from '@/api/types/isp';
import { Checkbox } from '@/design/Checkbox';
import { oldestText } from './ageing';
import { invoicePeriod } from './billing-rows';
import { dayText } from './calendar';
import { Amount, Words } from './Figures';
import { isZero } from './money';
import { chosenBills, type Chosen } from './receipts';
import styles from './isp.module.css';

export interface BillSplitProps {
  /** Their unpaid bills, the longest due first. */
  bills: readonly SplitRow[];
  /** The same with what this money does to each; null while that is not known. */
  split: readonly SplitRow[] | null;
  chosen: Chosen;
  onToggle: (invoiceId: string) => void;
  /** What no bill takes. */
  left: Money | null;
}

export function BillSplit({ bills, split, chosen, onToggle, left }: BillSplitProps) {
  const ticked = new Set(chosenBills(chosen, bills).map((row) => row.invoice_id));
  const worked = new Map((split ?? []).map((row) => [row.invoice_id, row]));
  return (
    <div className={styles.form}>
      <div className={styles.scroll} tabIndex={0} role="region" aria-label="Their unpaid bills">
        <table className={styles.lines}>
          <thead>
            <tr>
              <th>Bill</th>
              <th>Owed</th>
              <th>This pays</th>
            </tr>
          </thead>
          <tbody>
            {bills.map((row) => {
              const now = worked.get(row.invoice_id);
              return (
                <tr key={row.invoice_id}>
                  <td>
                    <Checkbox
                      checked={ticked.has(row.invoice_id)}
                      onChange={() => onToggle(row.invoice_id)}
                    >
                      <span className={styles.amount}>{row.number ?? 'no number'}</span>
                      <span className={styles.lineSubtitle}>
                        {invoicePeriod(row)}
                      </span>
                      <span className={styles.lineSubtitle}>
                        {row.days_overdue !== null
                          ? oldestText(row.days_overdue)
                          : row.due_at === null
                            ? 'no due day'
                            : `due ${dayText(row.due_at, row.utc_offset_minutes)}`}
                      </span>
                    </Checkbox>
                  </td>
                  <td className={styles.right}>
                    <Amount money={row.outstanding} />
                  </td>
                  <td>
                    {!ticked.has(row.invoice_id) ? (
                      <Words>not this one</Words>
                    ) : now === undefined ? (
                      <Words>…</Words>
                    ) : isZero(now.settles) ? (
                      <Words>nothing left for it</Words>
                    ) : (
                      <>
                        <Amount money={now.settles} />
                        <span className={styles.lineSubtitle}>
                          {isZero(now.leaves) ? (
                            'paid in full'
                          ) : (
                            <>
                              leaves <Amount money={now.leaves} />
                            </>
                          )}
                        </span>
                      </>
                    )}
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
      {left !== null && !isZero(left) && (
        <p className={styles.note}>
          <Amount money={left} />{' '}
          {ticked.size === 0
            ? 'stands on account: no bill is paid by it. Tick the bills it is for.'
            : 'is more than these bills come to, and stands on account.'}
        </p>
      )}
    </div>
  );
}
