/** One customer's deposits, as lines, each with how it ended. */

import { useState } from 'react';
import type { Deposit } from '@/api/types/isp';
import { Badge } from '@/design/Badge';
import { Button } from '@/design/Button';
import { cx } from '@/lib/cx';
import { named } from './bidi';
import { dayText, type Offset } from './calendar';
import { DEPOSIT_WORDS, depositSteps, endText, STEP_WORDS, undoneText } from './deposit-words';
import { DepositDialog, type DepositStep } from './DepositDialogs';
import { Amount, Words } from './Figures';
import styles from './isp.module.css';

export function DepositList({
  deposits,
  calendar,
}: {
  deposits: readonly Deposit[];
  calendar: Offset;
}) {
  const [doing, setDoing] = useState<{ step: DepositStep; deposit: Deposit } | null>(null);
  if (deposits.length === 0) {
    return (
      <p className={styles.note}>
        <Words>no money of theirs was left here for anything</Words>
      </p>
    );
  }
  return (
    <>
      <table className={cx(styles.lines, styles.stacked)}>
        <thead>
          <tr>
            <th>Deposit</th>
            <th>Amount</th>
            <th aria-label="Actions" />
          </tr>
        </thead>
        <tbody>
          {deposits.map((deposit) => {
            const words = DEPOSIT_WORDS[deposit.state];
            return (
              <tr key={deposit.id}>
                <td>
                  <span className={styles.lineDescription}>
                    <span className={styles.amount}>{deposit.number}</span>
                    {deposit.held_for !== '' && ` · for: ${named(deposit.held_for)}`}
                  </span>
                  <span className={styles.lineSubtitle}>
                    {[
                      `left ${dayText(deposit.at, calendar)}, ${deposit.method}`,
                      deposit.taken_by === '' ? '' : `taken by ${named(deposit.taken_by)}`,
                      deposit.reference,
                      deposit.note,
                    ]
                      .filter((part) => part !== '')
                      .join(' · ')}
                  </span>
                  {deposit.state !== 'held' && (
                    <span className={styles.lineSubtitle}>
                      {words.label.toLowerCase()} {endText(deposit, calendar)}
                    </span>
                  )}
                  {undoneText(deposit, calendar).map((line) => (
                    <span key={line} className={styles.lineSubtitle}>
                      {line}
                    </span>
                  ))}
                </td>
                <td>
                  <Amount money={deposit.amount} muted={deposit.state !== 'held'} />
                  <span className={styles.lineSubtitle}>
                    <Badge tone={words.tone} variant="outline">
                      {words.label}
                    </Badge>
                  </span>
                </td>
                <td>
                  <span className={styles.rowButtons}>
                    {depositSteps(deposit).map((step) => (
                      <Button
                        key={step}
                        size="sm"
                        aria-label={`${STEP_WORDS[step].replace('…', '')}: ${deposit.number}`}
                        onClick={() => setDoing({ step, deposit })}
                      >
                        {STEP_WORDS[step]}
                      </Button>
                    ))}
                  </span>
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
      <DepositDialog
        step={doing?.step ?? null}
        deposit={doing?.deposit ?? null}
        onClose={() => setDoing(null)}
      />
    </>
  );
}
