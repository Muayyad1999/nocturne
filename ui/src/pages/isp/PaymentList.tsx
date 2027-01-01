/**
 * One customer's receipts, as lines: what came in, when and how, which bills
 * each one pays and what is left of it on account.
 *
 * Void ones are here too, with their reason, and so is a bill a receipt was
 * taken off again: somebody checking a balance asks about exactly those.
 */

import type { Payment } from '@/api/types/isp';
import { Badge } from '@/design/Badge';
import { Button } from '@/design/Button';
import { cx } from '@/lib/cx';
import { named } from './bidi';
import { dayText, type Offset } from './calendar';
import { Words } from './Figures';
import { formatMoney } from './money';
import { ReceiptPays } from './ReceiptPays';
import { receiptActions, receiptState } from './receipts';
import styles from './isp.module.css';

export interface PaymentListProps {
  payments: readonly Payment[];
  calendar: Offset;
  onOpenInvoice: (invoiceId: string) => void;
  onSettle: (payment: Payment) => void;
  onTakeBack: (payment: Payment) => void;
  onVoid: (payment: Payment) => void;
}

export function PaymentList({
  payments,
  calendar,
  onOpenInvoice,
  onSettle,
  onTakeBack,
  onVoid,
}: PaymentListProps) {
  if (payments.length === 0) {
    return (
      <p className={styles.note}>
        <Words>nothing has been received from them yet</Words>
      </p>
    );
  }
  return (
    <table className={cx(styles.lines, styles.stacked)}>
      <thead>
        <tr>
          <th>Received</th>
          <th>Pays</th>
          <th aria-label="Actions" />
        </tr>
      </thead>
      <tbody>
        {payments.map((payment) => {
          const actions = receiptActions(payment);
          const words = receiptState(payment);
          const name = payment.number ?? formatMoney(payment.amount);
          return (
            <tr key={payment.id}>
              <td>
                <span className={styles.lineDescription}>
                  <span className={styles.amount}>{formatMoney(payment.amount)}</span> by{' '}
                  {payment.method}
                  {words.label !== 'Recorded' && (
                    <>
                      {' '}
                      <Badge tone={words.tone} variant="outline">
                        {words.label}
                      </Badge>
                    </>
                  )}
                </span>
                <span className={styles.lineSubtitle}>
                  {[
                    payment.number,
                    dayText(payment.at, calendar),
                    payment.reference,
                    payment.taken_by === '' ? '' : `taken by ${named(payment.taken_by)}`,
                    payment.note,
                  ]
                    .filter(Boolean)
                    .join(' · ')}
                </span>
                {payment.state === 'void' && (
                  <span className={styles.lineSubtitle}>
                    void since {dayText(payment.voided_at, calendar)}: {payment.void_reason}
                  </span>
                )}
                {payment.settles
                  .filter((one) => one.state === 'taken_back')
                  .map((one) => (
                    <span key={one.id} className={styles.lineSubtitle}>
                      taken off {one.invoice_number ?? 'a bill'} on{' '}
                      {dayText(one.taken_back_at, calendar)}: {one.reason}
                    </span>
                  ))}
              </td>
              <td className={styles.left}>
                <ReceiptPays payment={payment} onOpenInvoice={onOpenInvoice} />
              </td>
              <td>
                <span className={styles.rowButtons}>
                  {actions.settle && (
                    <Button
                      size="sm"
                      aria-label={`Set ${name} against a bill`}
                      onClick={() => onSettle(payment)}
                    >
                      Set against a bill…
                    </Button>
                  )}
                  {actions.takeBack && (
                    <Button
                      size="sm"
                      aria-label={`Take ${name} off a bill`}
                      onClick={() => onTakeBack(payment)}
                    >
                      Take off…
                    </Button>
                  )}
                  {actions.void && (
                    <Button
                      size="sm"
                      aria-label={`Void ${name}`}
                      onClick={() => onVoid(payment)}
                    >
                      Void…
                    </Button>
                  )}
                </span>
              </td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}
