/**
 * The devices whose configuration has no say in an answer, because nobody has
 * it.
 *
 * Two kinds that must not look alike. A router whose configuration was never
 * stored may well hold an address that looks free, and one press stores it. An
 * end host has no configuration to store; it is named, quietly, because a list
 * of warnings nobody can do anything about hides the one that matters.
 */

import { Camera } from 'lucide-react';
import { Link } from 'react-router';
import { useHasMethod } from '@/api/hooks';
import type { NotRead as Unread } from '@/api/types/ipam';
import { Button } from '@/design/Button';
import { formatCount } from '@/lib/format';
import { useBackup } from '@/pages/config/data';
import { devicePath } from './HolderCard';
import styles from './NotRead.module.css';
import { groupByReason, type ReasonGroup } from './reread';

/** How many are named before the rest is a number. */
const NAMED = 6;

export interface NotReadProps {
  rows: readonly Unread[];
  /** What it means for the answer above it, up to the list. */
  title: string;
}

export function NotRead({ rows, title }: NotReadProps) {
  const waiting = rows.filter((row) => row.can_be_stored);
  const never = rows.filter((row) => !row.can_be_stored);
  return (
    <>
      {waiting.length > 0 && (
        <div className={styles.waiting}>
          <p>{title}</p>
          <Reasons groups={groupByReason(waiting)} />
          <StoreThem deviceIds={waiting.map((row) => row.device_id)} />
        </div>
      )}
      {never.length > 0 && (
        <div className={styles.never}>
          <p>Nothing can be known from the configuration of</p>
          <Reasons groups={groupByReason(never)} />
        </div>
      )}
    </>
  );
}

function Reasons({ groups }: { groups: readonly ReasonGroup[] }) {
  return (
    <ul>
      {groups.map(({ reason, devices }) => (
        <li key={reason}>
          {devices.slice(0, NAMED).map(({ id, name }, index) => (
            <span key={id}>
              {index > 0 && ', '}
              <Link to={devicePath(id)}>{name}</Link>
            </span>
          ))}
          {devices.length > NAMED && ` and ${formatCount(devices.length - NAMED)} more`}: {reason}
        </li>
      ))}
    </ul>
  );
}

/**
 * Reads the configurations and stores them, which changes nothing on the
 * devices. Another feature does it: without that one there is no button, and
 * what is said above is still true.
 */
function StoreThem({ deviceIds }: { deviceIds: readonly string[] }) {
  const canBackUp = useHasMethod('config.backup') === true;
  const backup = useBackup();
  if (!canBackUp) return null;
  return (
    <Button
      size="sm"
      variant="secondary"
      icon={Camera}
      loading={backup.starting || backup.running}
      onClick={() => backup.start(deviceIds)}
    >
      {deviceIds.length === 1 ? 'Store its configuration' : 'Store their configurations'}
    </Button>
  );
}
