/** The list on a narrow window or a phone: one card a camera. */

import type { ReactNode } from 'react';
import { Link } from 'react-router';
import type { CameraRow } from '@/api/types/cameras/list';
import { Checkbox } from '@/design/Checkbox';
import { Skeleton } from '@/design/Skeleton';
import type { TableGroups } from '@/design/Table';
import { LIST } from '../words/list';
import { PlaceCell } from '../frame/Place';
import { StateText } from './columns';
import styles from './List.module.css';

export interface CardsProps {
  rows: readonly CameraRow[];
  groups: TableGroups<CameraRow> | undefined;
  loading: boolean;
  selected: ReadonlySet<string>;
  onSelect: (selected: ReadonlySet<string>) => void;
  empty: ReactNode;
}

export function Cards({ rows, groups, loading, selected, onSelect, empty }: CardsProps) {
  if (loading) {
    return (
      <div className={styles.cards} aria-busy="true">
        {[0, 1, 2, 3].map((card) => (
          <Skeleton key={card} height={76} shape="block" />
        ))}
      </div>
    );
  }
  if (rows.length === 0) return <div className={styles.cards}>{empty}</div>;

  const sections: { key: string; rows: CameraRow[] }[] = groups
    ? groups.order.map((key) => ({ key, rows: rows.filter((row) => groups.of(row) === key) }))
    : [{ key: '', rows: [...rows] }];

  const toggle = (id: string) => {
    const next = new Set(selected);
    if (!next.delete(id)) next.add(id);
    onSelect(next);
  };

  return (
    <div className={styles.cards}>
      {sections.map((section) => (
        <section key={section.key} aria-label={groups?.label(section.key) ?? LIST.table}>
          {groups && <h2 className={styles.cardsTitle}>{groups.heading(section.key, section.rows)}</h2>}
          <ul>
            {section.rows.map((row) => (
              <li key={row.device_id} className={styles.card}>
                <Checkbox
                  aria-label={row.name}
                  checked={selected.has(row.device_id)}
                  onChange={() => toggle(row.device_id)}
                />
                <div className={styles.cardBody}>
                  <Link to={`/cameras/c/${row.device_id}`} className={styles.cardName}>
                    {row.number !== undefined && <span className={styles.cardNumber}>{row.number}</span>}
                    <span className={styles.cut} dir="auto">
                      {row.name}
                    </span>
                  </Link>
                  <StateText row={row} />
                  <PlaceCell whole of={row.name} where={row.where} />
                </div>
              </li>
            ))}
          </ul>
        </section>
      ))}
    </div>
  );
}
