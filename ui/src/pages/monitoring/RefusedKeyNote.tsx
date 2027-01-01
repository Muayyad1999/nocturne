/**
 * Beside an alert about a device whose SSH host key is refused: that it is,
 * and the way to judge it. It may be what the alert is about, or all that is
 * the matter with a device that is "down", and the question about it may have
 * been put aside hours ago. An alert about an address several devices share is
 * filed under none of them, and names the address as where it is.
 */

import { useHasMethod } from '@/api/hooks';
import { lookAtHostKey, titleOf, useRefusedHostKeys } from '@/app/HostKeyDialog';
import { Button } from '@/design/Button';
import styles from './Monitoring.module.css';

export function RefusedKeyNote({ deviceId, where }: { deviceId: string | null | undefined; where?: string | null }) {
  const judges = useHasMethod('hostkeys.refused') === true;
  const refused = useRefusedHostKeys(judges && Boolean(deviceId || where));
  const key = refused.data?.find(
    ({ host, port, devices }) => `${host}:${port}` === where || devices.some(({ id }) => id === deviceId),
  );
  if (!key) return null;
  return (
    <div className={styles.waits} role="status">
      <p className={styles.hint}>{`${titleOf(key)}. Nocturne does not connect to it until somebody has judged that.`}</p>
      <Button size="sm" onClick={() => lookAtHostKey(key)}>
        Look at the key…
      </Button>
    </div>
  );
}
