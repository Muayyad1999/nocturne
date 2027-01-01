/**
 * The band at the top of every page while a locked vault is carried on
 * without: what does not happen because of it, and the way back in. Without
 * it a page would look as on any other day, with devices that cannot be
 * reached and alerts nobody is told about.
 */

import { Lock } from 'lucide-react';
import { Button } from '@/design/Button';
import { Icon } from '@/design/Icon';
import { openVaultGate, useGate, useStandstill } from './gate';
import styles from './VaultGate.module.css';

/**
 * There behind the question as well: its button opens the question, and is
 * where the focus goes back to when that is closed again.
 */
export function VaultBand() {
  return useGate() ? <Band /> : null;
}

function Band() {
  const standstill = useStandstill();
  return (
    <div className={styles.band} role="status">
      <Icon icon={Lock} size={14} className={styles.bandIcon} />
      <p className={styles.bandText}>
        <strong>The vault is locked</strong>
        <span className={styles.bandWhat}>: {standstill}.</span>
      </p>
      <Button size="sm" onClick={openVaultGate}>
        Unlock…
      </Button>
    </div>
  );
}
