/**
 * What is offered under a bill that cannot be paid in cash.
 *
 * Part of a month in dinars comes to 27 097 IQD, and there is no smaller note
 * than 250. The customer pays 27 000 or 27 250, and what is over or short
 * stands in the books for ever, unless somebody works out the difference and
 * writes a line for it by hand. A bill can be rounded to what there are notes
 * for, but that is a setting, and nobody opens the settings while a customer
 * is waiting. So it is offered here, where the sum that cannot be paid is
 * seen: for every bill from now on, which is the setting, or for the one
 * draft that is open.
 *
 * It is an offer and not a fault: nothing is rounded until somebody presses.
 */

import type { Invoice, Money } from '@/api/types/isp';
import { Button } from '@/design/Button';
import { toast } from '@/design/Toast';
import { SETTINGS_SECTION, useAddLine, useIspSettings, useSaveIspSettings } from './data';
import { formatMoney } from './money';
import { minorText, notPaidInNotes, notPaidText } from './records';
import { Refused } from './Refused';
import styles from './isp.module.css';

export interface RoundOfferProps {
  /** What the bills it stands under come to: one, or those of a run. */
  totals: readonly Money[];
  /**
   * The draft it stands under, when there is one already: that one can be
   * rounded too. Whether it is comes from here and is not left to whoever
   * shows this, because a press is answered after the draft has been read
   * again, and an offer that had gone by then would never say what it did.
   */
  draft?: Pick<Invoice, 'id' | 'rounding'>;
  /** For a preview nothing reads again by itself. */
  onRounded?: () => void;
}

export function RoundOffer({ totals, draft, onRounded }: RoundOfferProps) {
  const settings = useIspSettings().data;
  const save = useSaveIspSettings();
  const add = useAddLine();
  const bills = notPaidInNotes(totals);
  if (bills === null || settings === undefined) return null;

  const { currency, note } = bills;
  const row = { code: currency, digits: bills.digits };
  // Switched on already: what is written from now on is rounded, and only a
  // draft from before, or one whose rounding was taken off, still can be.
  const step = settings.bill_rounding[currency] ?? 0;
  if (draft === undefined ? step > 0 : draft.rounding !== null) return null;

  const roundDraft = (id: string, to: number, title: string) =>
    add.mutate(
      { invoice_id: id, round_to: to },
      {
        onSuccess: (invoice) =>
          toast.success(title, { description: `This one comes to ${formatMoney(invoice.total)}.` }),
      },
    );
  const roundAll = () =>
    save.mutate(
      { section: SETTINGS_SECTION, value: { bill_rounding: { [currency]: note } } },
      {
        onSuccess: () => {
          const title = `Bills in ${currency} are rounded to the nearest ${minorText(row, note)} from now on`;
          if (draft === undefined) toast.success(title);
          else roundDraft(draft.id, note, title);
          onRounded?.();
        },
      },
    );

  return (
    <div className={styles.offer} role="group" aria-label="Rounding">
      <p className={styles.note}>{notPaidText(bills)}</p>
      <div className={styles.inlineGroup}>
        {step === 0 && (
          <Button size="sm" loading={save.isPending} disabled={add.isPending} onClick={roundAll}>
            Round bills to {minorText(row, note)}
          </Button>
        )}
        {draft !== undefined && (
          <Button
            size="sm"
            variant={step === 0 ? 'ghost' : 'secondary'}
            loading={add.isPending}
            disabled={save.isPending}
            onClick={() => roundDraft(draft.id, step > 0 ? step : note, 'This draft is rounded')}
          >
            {step === 0 ? 'Only this one' : `Round this one to ${minorText(row, step)}`}
          </Button>
        )}
      </div>
      {step === 0 && (
        <p className={styles.quiet}>
          Every bill in {currency} written from then on gets a line that rounds it. It is a setting:
          ISP → Settings switches it off again.
        </p>
      )}
      <Refused error={save.error ?? add.error} />
    </div>
  );
}
