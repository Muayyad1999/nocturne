/**
 * The rate money was taken at, when it is not in the currency of the bills.
 *
 * There is no rate feed and there never will be, so whoever takes the payment
 * enters the rate they were given, and it is stored **on that payment** and
 * never looked up again: a receipt from March still reconciles in November
 * because the figure is not recomputed. It is typed as it was quoted, so much
 * of the second currency for one of the first (`1 USD = 1 480 IQD`), and the
 * direction can be turned round. The rate typed earlier today is there
 * already, and says so.
 */

import { ArrowLeftRight } from 'lucide-react';
import { Button } from '@/design/Button';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import type { RateDraft } from './receipts';
import styles from './isp.module.css';

export interface RateFieldProps {
  rate: RateDraft;
  /** The currency of the bills, and that of the money. */
  bills: string;
  money: string;
  onChange: (text: string) => void;
  onTurn: () => void;
}

export function RateField({ rate, bills, money, onChange, onTurn }: RateFieldProps) {
  const { from, to, text, result } = rate;
  return (
    <Field
      label="Rate it was taken at"
      required
      error={result?.ok === false ? result.error : undefined}
      hint={
        <>
          {result?.ok ? (
            <span className={styles.day}>{result.rate.text}. </span>
          ) : (
            `How many ${to} for 1 ${from}, as it was quoted to you. `
          )}
          {rate.fromToday ? 'It is the rate typed earlier today. ' : ''}
          The bills are in {bills} and this money is in {money}, so the rate is kept with it and
          never looked up again.
        </>
      }
    >
      <div className={styles.rateRow}>
        <Input
          mono
          inputMode="decimal"
          autoComplete="off"
          value={text}
          placeholder={to === 'IQD' ? '1480' : '1.08'}
          leading={<span className={styles.day}>1 {from} =</span>}
          trailing={to}
          invalid={result?.ok === false}
          onChange={(event) => onChange(event.target.value)}
        />
        <Button
          size="sm"
          icon={ArrowLeftRight}
          aria-label={`Type it as 1 ${to} in ${from}`}
          title={`Type it as 1 ${to} in ${from}`}
          onClick={onTurn}
        />
      </div>
    </Field>
  );
}
