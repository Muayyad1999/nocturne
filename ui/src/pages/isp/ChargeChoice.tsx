/**
 * The single charges of the price list, a press each: an installation, a
 * visit, a router.
 *
 * Only the ones in the currency asked for are offered. A charge in another one
 * is not converted and not shown greyed out either: the list would be half
 * refusals at whoever bills two currencies, and the same charge is usually in
 * it twice, once in each.
 */

import type { PricedCharge } from '@/api/types/isp';
import { Button } from '@/design/Button';
import { named } from './bidi';
import { useCharges } from './data';
import { formatMoney } from './money';
import styles from './isp.module.css';

export function ChargeChoice({
  currency,
  label,
  onChoose,
}: {
  currency: string;
  /** What choosing one means, where the dialog is not about that alone. */
  label?: string;
  onChoose: (charge: PricedCharge) => void;
}) {
  const charges = useCharges();
  const offered = (charges.data ?? []).filter((one) => one.price.currency === currency);
  if (charges.isError) {
    return <p className={styles.quiet}>The price list could not be read: write it by hand.</p>;
  }
  if (offered.length === 0) return null;
  return (
    <div className={styles.inlineGroup} role="group" aria-label={label ?? 'From the price list'}>
      {label !== undefined && <span className={styles.statLabel}>{label}</span>}
      {offered.map((charge) => (
        <Button
          key={charge.id}
          size="sm"
          onClick={() => onChoose(charge)}
        >
          {named(charge.name)} · {formatMoney(charge.price)}
        </Button>
      ))}
    </div>
  );
}
