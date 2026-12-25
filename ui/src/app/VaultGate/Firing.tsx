/**
 * What is ringing behind the question. The dialog lies over everything, and
 * the hour somebody comes to unlock the vault is often the hour something
 * broke: it says so, and lets them go there first.
 */

import { BellRing } from 'lucide-react';
import { useNavigate } from 'react-router';
import { useRpc } from '@/api/hooks';
import type { Alert } from '@/api/types/monitor';
import { Button } from '@/design/Button';
import { Icon } from '@/design/Icon';
import { plural } from '@/lib/format';
import { useNow } from '@/lib/useNow';
import styles from './VaultGate.module.css';

/** As many as are asked for; with this many, how many more there are is not known. */
const LIMIT = 100;

/** The alerts somebody should hear about: serious, not taken on, not put off. */
export function ringing(alerts: readonly Alert[], now: number): Alert[] {
  return alerts.filter(
    (alert) =>
      alert.state === 'firing' &&
      (alert.severity === 'critical' || alert.severity === 'high') &&
      !alert.muted_by_maintenance &&
      (alert.snoozed_until ?? 0) <= now,
  );
}

/** The one to name: the worst, and of those the newest (`alerts.list` is newest first). */
export function foremost(alerts: readonly Alert[]): Alert | undefined {
  return alerts.find((alert) => alert.severity === 'critical') ?? alerts[0];
}

export function Firing({ onShow }: { onShow: () => void }) {
  const navigate = useNavigate();
  const now = useNow(15_000);
  const query = useRpc<Alert[]>(
    'alerts.list',
    { state: 'firing', severity: 'high', limit: LIMIT },
    { invalidateOn: ['alerts.changed'] },
  );
  const rows = ringing(query.data ?? [], now);
  const first = foremost(rows);
  if (!first) return null;

  const others = rows.length - 1;
  return (
    <div className={styles.firing} role="alert">
      <Icon icon={BellRing} size={16} className={styles.firingIcon} />
      <p className={styles.firingText}>
        <strong>{first.severity === 'critical' ? 'Critical alert:' : 'Alert:'}</strong> {first.title}
        {first.device && !first.title.includes(first.device) ? `, ${first.device}` : ''}
        {others > 0 &&
          `, and ${rows.length >= LIMIT ? 'at least ' : ''}${plural(others, 'more alert', 'more alerts')}`}
      </p>
      <Button
        size="sm"
        onClick={() => {
          onShow();
          void navigate('/monitoring/alerts');
        }}
      >
        Show
      </Button>
    </div>
  );
}
