/**
 * What a receipt pays: every bill it stands against with how much of it and at
 * which rate, and what is left of it on account. The same words in the list of
 * payments and on the customer's own page.
 */

import type { Payment } from '@/api/types/isp';
import { useCurrencies } from './data';
import { Amount, Words } from './Figures';
import { isZero, rateText } from './money';
import { standing } from './receipts';
import styles from './isp.module.css';

/** More bills than this on one receipt are counted and not listed. */
const LISTED = 6;

export function ReceiptPays({
  payment,
  onOpenInvoice,
}: {
  payment: Payment;
  onOpenInvoice: (invoiceId: string) => void;
}) {
  const currencies = useCurrencies().data ?? [];
  const stands = standing(payment);
  if (payment.state === 'void') return <Words>nothing: it is void</Words>;
  const left = !isZero(payment.on_account);
  // One rate for all of it, when it was set against them at once.
  const rates = [
    ...new Set(
      stands.flatMap((one) => (one.conversion ? [rateText(one.conversion, currencies)] : [])),
    ),
  ];
  return (
    <span className={styles.wraps}>
      {stands.slice(0, LISTED).map((one) => (
        <span key={one.id} className={styles.paysLine}>
          <Amount money={one.settled} /> of{' '}
          <button
            type="button"
            className={styles.linkButton}
            onClick={() => onOpenInvoice(one.invoice_id)}
          >
            {one.invoice_number ?? 'a bill'}
          </button>
        </span>
      ))}
      {stands.length > LISTED && (
        <span className={styles.rowSub}>
          and {stands.length - LISTED} more, up to {stands.at(-1)?.invoice_number ?? 'a bill'}
        </span>
      )}
      {left && (
        <span className={styles.paysLine} title="Real money, not against a bill yet.">
          <Amount money={payment.on_account} /> <span className={styles.words}>on account</span>
        </span>
      )}
      {rates.map((rate) => (
        <span key={rate} className={styles.rowSub}>
          at <span className={styles.day}>{rate}</span>
        </span>
      ))}
      {stands.some((one) => !one.settled_exact) && (
        <span className={styles.rowSub}>rounded by the conversion</span>
      )}
    </span>
  );
}
