/**
 * A MAC that answers for many addresses of a block.
 *
 * It counts as the holder of none of them, so no conflict will ever name it.
 * That is right for a firewall, and hides somebody who pretends to be
 * everybody. Nobody can tell the two apart from a table, but whoever runs the
 * network knows whether their firewall is plugged in there.
 */

import { Link } from 'react-router';
import type { OneForMany as One } from '@/api/types/ipam';
import { formatCount } from '@/lib/format';
import { devicePath } from './HolderCard';
import { makerText, portWords } from './history';
import styles from './OneForMany.module.css';

export function OneForMany({ rows, inLab }: { rows: readonly One[]; inLab: boolean }) {
  if (rows.length === 0) return null;
  return (
    <div className={styles.note} role="note">
      <ul>
        {rows.map((row) => (
          <li key={row.who.mac}>
            <Line row={row} inLab={inLab} />
          </li>
        ))}
      </ul>
      <p className={styles.quiet}>
        A router or a firewall does that for the hosts behind it. If it is neither, somebody
        pretends to be them. It is not counted as a second holder of any.
      </p>
    </div>
  );
}

function Line({ row, inLab }: { row: One; inLab: boolean }) {
  const { who, addresses, here } = row;
  const words = who.port ? portWords(who.port) : null;
  const table = who.seen_by[0]?.device;
  return (
    <>
      One MAC answers for {formatCount(addresses)} addresses
      {table !== undefined && ` in the table of ${table}`}
      {here < addresses && `, ${formatCount(here)} of them in this block`}:{' '}
      <span className={styles.mono}>{who.mac}</span> (
      {who.name === null ? (
        makerText(who, inLab)
      ) : who.device_id ? (
        <Link to={devicePath(who.device_id)}>{who.name}</Link>
      ) : (
        who.name
      )}
      )
      {who.port && words ? (
        <>
          , {words.before} <Link to={devicePath(who.port.device_id)}>{who.port.device}</Link>{' '}
          <span className={styles.mono}>{words.after}</span>
        </>
      ) : (
        who.port_unknown && `. Where it is plugged in: ${who.port_unknown}`
      )}
    </>
  );
}
