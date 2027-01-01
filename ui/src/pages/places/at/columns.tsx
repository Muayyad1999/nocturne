/** The columns *Place* and *Hangs on* of the device list. */

import { useMemo } from 'react';
import type { TableColumn } from '@/design/Table';
import { Tooltip } from '@/design/Tooltip';
import { EMPTY } from '@/lib/format';
import { compareNatural } from '@/lib/net';
import { NOWHERE_WORDS } from '../pick/choice';
import { knownText } from '../shared/Known';
import { GAP } from '../shared/places';
import { Way } from '../shared/Way';
import styles from './at.module.css';
import { useWhere } from './useWhere';
import { OnWhat } from './Where';
import { onText, shortWay, whereText } from './words';

interface Row {
  id: string;
}

/** What has no place stands at the end, whichever way it is sorted first. */
function byText(one: string, other: string): number {
  if (one === '' || other === '') return Number(one === '') - Number(other === '');
  return compareNatural(one, other);
}

/** None where this build has no places. */
export function usePlaceColumns<T extends Row>(devices: readonly T[]): TableColumn<T>[] {
  // In one order whatever the list was sorted by, so that it is one question.
  const ids = useMemo(() => devices.map((device) => device.id).sort(), [devices]);
  const { offered, rows, error } = useWhere(ids);

  return useMemo(() => {
    if (!offered) return [];
    // Not read and not written are different things: the second is a dash.
    const unread = (
      <span className={styles.muted} title={error ? `Could not be read: ${error.message}` : 'Being read'}>
        {error ? 'not read' : '…'}
      </span>
    );
    return [
      {
        id: 'place',
        header: 'Place',
        width: 190,
        compare: (a, b) => byText(whereText(rows?.get(a.id)), whereText(rows?.get(b.id))),
        cell: (device) => {
          const row = rows?.get(device.id);
          // Also of a device that has just come, while the rows are those of before.
          if (!row) return unread;
          if (row.nowhere) return <span className={styles.muted}>{NOWHERE_WORDS[row.nowhere]}</span>;
          if (!row.place) return EMPTY;
          const whole = [row.place.path.map((part) => part.name).join(GAP), row.at].filter(Boolean).join(', ');
          return (
            <Tooltip content={`${whole}. ${knownText(row.place.basis)}`}>
              <span className={styles.cell}>
                <span className={styles.text}>
                  <Way names={shortWay(row)} />
                </span>
              </span>
            </Tooltip>
          );
        },
      },
      {
        id: 'hangs_on',
        header: 'Hangs on',
        width: 170,
        compare: (a, b) => {
          const [one, other] = [rows?.get(a.id)?.on, rows?.get(b.id)?.on];
          return byText(one ? onText(one) : '', other ? onText(other) : '');
        },
        cell: (device) => {
          const row = rows?.get(device.id);
          if (!row) return unread;
          const { on } = row;
          return on ? (
            <span className={styles.cell}>
              <OnWhat on={on} />
            </span>
          ) : (
            EMPTY
          );
        },
      },
    ];
  }, [offered, rows, error]);
}
