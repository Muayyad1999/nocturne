/**
 * What is left to settle once plans have their last day: the days that are on
 * no bill, and the days a bill charged for that will never come.
 *
 * Both used to be left for somebody to remember. A plan ended on the 20th
 * kept its twenty days out of the next billing run, and a month paid ahead
 * stayed paid. So they stand here the moment the plan has ended, each with
 * the button that settles it: the final bill, and a credit note for exactly
 * what was charged beyond the last day. Neither is done without being asked
 * for, and neither amount is worked out here — the engine sends both.
 */

import { FileText, ReceiptText } from 'lucide-react';
import { useState } from 'react';
import type { Beyond, Closing, CreditNote, Customer } from '@/api/types/isp';
import { Button } from '@/design/Button';
import { plural } from '@/lib/format';
import { invoiceName, stretchText } from './billing-rows';
import { finalBill, neverBilled, notBilledHere } from './closing';
import { CreditDialog, type CreditSuggestion } from './CreditDialogs';
import { DraftDialog } from './DraftDialog';
import type { DraftStart } from './drafting';
import { formatMoney } from './money';
import styles from './isp.module.css';

export interface SettleProps {
  customer: Pick<Customer, 'id' | 'currency'>;
  /** The plans that ended. */
  closings: readonly Closing[];
  /** Another plan of theirs goes on, and has bills of its own. */
  othersGoOn: boolean;
  onOpenInvoice: (id: string) => void;
}

export function Settle({ customer, closings, othersGoOn, onOpenInvoice }: SettleProps) {
  const [drafting, setDrafting] = useState<DraftStart | null>(null);
  const [crediting, setCrediting] = useState<(CreditSuggestion & { days: string }) | null>(null);
  /**
   * The notes written from here, by the days they are for: each is offered
   * once. Not by the invoice: the month that was paid ahead has two plans on
   * it, and the note for the one is no money back for the other.
   */
  const [credited, setCredited] = useState<Record<string, CreditNote>>({});
  const bill = finalBill(closings, othersGoOn);

  const daysOf = (closing: Closing, beyond: Beyond) =>
    `${closing.subscription_id} ${beyond.invoice.id} ${beyond.first_day}`;
  const suggest = (closing: Closing, beyond: Beyond) =>
    setCrediting({
      days: daysOf(closing, beyond),
      invoiceId: beyond.invoice.id,
      amount: beyond.amount.text,
      reason: `${closing.tariff_name} ended on ${closing.last_day ?? 'its first day'}; ${stretchText(beyond)} had been charged already.`,
    });

  return (
    <div className={styles.form}>
      {closings.map((closing) => {
        const unseen = neverBilled(closing);
        return (
          <section key={closing.subscription_id} className={styles.card}>
            <h3 className={styles.cardTitle}>
              <span>{closing.tariff_name}</span>
              <span className={styles.quiet}>
                {closing.last_day === null
                  ? 'never had a day'
                  : `last day ${closing.last_day}`}
              </span>
            </h3>
            {closing.unbilled && (
              <p className={styles.note}>
                {stretchText(closing.unbilled)} is on no bill yet, {plural(closing.unbilled.days, 'day')}.
              </p>
            )}
            {closing.beyond.map((beyond) => {
              const note = credited[daysOf(closing, beyond)];
              const draft = beyond.invoice.state === 'draft';
              return (
                <div key={`${beyond.invoice.id} ${beyond.first_day}`} className={styles.form}>
                  <p className={styles.note}>
                    {draft ? 'A draft' : `Invoice ${invoiceName(beyond.invoice)}`} charges{' '}
                    {stretchText(beyond)} as well, {plural(beyond.days, 'day')} after the last one:{' '}
                    <span className={styles.amount}>{formatMoney(beyond.amount)}</span>.
                    {draft && ' It is not issued, so it can be voided and drafted again.'}
                  </p>
                  <div className={styles.inlineGroup}>
                    <Button size="sm" onClick={() => onOpenInvoice(beyond.invoice.id)}>
                      Open {draft ? 'the draft' : invoiceName(beyond.invoice)}
                    </Button>
                    {!draft &&
                      (note ? (
                        <span className={styles.quiet}>credited with {note.number}</span>
                      ) : (
                        <Button
                          size="sm"
                          icon={ReceiptText}
                          onClick={() => suggest(closing, beyond)}
                        >
                          Credit {formatMoney(beyond.amount)}…
                        </Button>
                      ))}
                  </div>
                </div>
              );
            })}
            {unseen && (
              <>
                <p className={styles.note}>{notBilledHere(unseen)}</p>
                <div className={styles.inlineGroup}>
                  <Button
                    size="sm"
                    icon={FileText}
                    onClick={() =>
                      setDrafting({
                        firstDay: unseen.first_day,
                        lastDay: unseen.last_day,
                        ...(othersGoOn ? { plan: closing.subscription_id } : {}),
                      })
                    }
                  >
                    They were not: draft a bill…
                  </Button>
                </div>
              </>
            )}
            {!closing.unbilled && closing.beyond.length === 0 && !unseen && (
              <p className={styles.note}>
                {closing.last_day === null
                  ? 'It was taken back before it began, so there is nothing to bill.'
                  : 'It is billed to its last day, so nothing is left to settle.'}
              </p>
            )}
          </section>
        );
      })}

      {bill && (
        <div className={styles.inlineGroup}>
          <Button variant="primary" icon={FileText} autoFocus onClick={() => setDrafting(bill)}>
            Draft the final bill…
          </Button>
          <span className={styles.quiet}>
            For {stretchText({ first_day: bill.firstDay, last_day: bill.lastDay })}. You see it
            before it is made.
          </span>
        </div>
      )}

      <DraftDialog
        open={drafting !== null}
        onClose={() => setDrafting(null)}
        customerId={customer.id}
        start={drafting}
        onOpenInvoice={onOpenInvoice}
      />
      <CreditDialog
        open={crediting !== null}
        onClose={() => setCrediting(null)}
        customerId={customer.id}
        currency={customer.currency}
        suggest={crediting}
        onIssued={(credit) => {
          // Somebody may have picked another invoice in the dialog: that
          // note is for something else.
          if (crediting && credit.invoice_id === crediting.invoiceId) {
            setCredited((known) => ({ ...known, [crediting.days]: credit }));
          }
        }}
      />
    </div>
  );
}
