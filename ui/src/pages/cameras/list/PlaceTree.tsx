/** The places on the left: buildings, and under each its switches and boxes. */

import { Building2, CircleQuestionMark, EthernetPort, HardDrive, Layers, Router, Star, X } from 'lucide-react';
import { useMemo, useState } from 'react';
import type { CameraFacets, CarrierCount } from '@/api/types/cameras/list';
import { IconButton } from '@/design/Button';
import { Select } from '@/design/Select';
import { Tree, type TreeNode } from '@/design/Tree';
import { formatCount } from '@/lib/format';
import { carrierLabel, KEEP, LIST } from '../words/list';
import { forgetKept, useKept } from './chosen';
import type { Filter } from './filter';
import styles from './List.module.css';

const ALL = 'all';
const ICON = { switch: Router, box: EthernetPort, recorder: HardDrive } as const;

const placeId = (place: string) => `place ${place}`;
const carrierId = (carrier: CarrierCount) => `on ${carrier.device_id} ${carrier.building}`;

/** Buildings open by themselves as long as all of it fits beside the list. */
const OPEN_BELOW = 24;

export interface PlaceTreeProps {
  facets: CameraFacets | undefined;
  total: number;
  filter: Filter;
  onPick: (part: { place?: string; on?: string }) => void;
  onKept: (query: string) => void;
}

const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

export function PlaceTree({ facets, total, filter, onPick, onKept }: PlaceTreeProps) {
  const kept = useKept((state) => state.kept);
  const nodes = useMemo<TreeNode[]>(() => {
    const count = (value: number) => <span className={styles.treeCount}>{formatCount(value)}</span>;
    return [
      { id: ALL, label: LIST.all, icon: Layers, trailing: count(total) },
      ...(facets?.places ?? []).map((place) => ({
        id: placeId(place.value),
        label: place.value || LIST.notKnown,
        icon: place.value ? Building2 : CircleQuestionMark,
        trailing: count(place.count),
        children: (facets?.on ?? [])
          .filter((carrier) => same(carrier.building, place.value))
          .map((carrier) => ({
            id: carrierId(carrier),
            label: carrierLabel(carrier),
            icon: ICON[carrier.what],
            trailing: count(carrier.count),
          })),
      })),
    ];
  }, [facets, total]);

  const lines = nodes.reduce((sum, node) => sum + 1 + (node.children?.length ?? 0), 0);
  const [touched, setTouched] = useState<ReadonlySet<string> | null>(null);
  const expanded = touched ?? new Set(lines <= OPEN_BELOW ? nodes.map((node) => node.id) : []);

  const selected = (() => {
    if (filter.on) {
      const carrier = facets?.on.find(
        (one) => one.device_id === filter.on && (filter.place === undefined || same(one.building, filter.place)),
      );
      return carrier ? carrierId(carrier) : null;
    }
    if (filter.place === undefined) return Object.keys(filter).length === 0 ? ALL : null;
    const place = facets?.places.find((one) => same(one.value, filter.place ?? ''));
    return place ? placeId(place.value) : null;
  })();

  const pick = (id: string) => {
    if (id === ALL) onPick({});
    const place = facets?.places.find((one) => placeId(one.value) === id);
    if (place) onPick({ place: place.value });
    const carrier = facets?.on.find((one) => carrierId(one) === id);
    if (carrier) onPick({ on: carrier.device_id, place: carrier.building });
  };

  return (
    <div className={styles.side}>
      <Tree
        aria-label={LIST.tree}
        className={styles.tree}
        nodes={nodes}
        selected={selected}
        onSelect={pick}
        expanded={expanded}
        onExpandedChange={setTouched}
      />
      {kept.length > 0 && (
        <section className={styles.kept} aria-label={KEEP.section}>
          <h2 className={styles.keptTitle}>{KEEP.section}</h2>
          <ul>
            {kept.map((one) => (
              <li key={one.name}>
                <button type="button" className={styles.keptName} title={one.name} onClick={() => onKept(one.query)}>
                  <Star size={13} aria-hidden="true" />
                  <span className={styles.cut}>{one.name}</span>
                </button>
                <IconButton
                  icon={X}
                  size="sm"
                  aria-label={KEEP.forget(one.name)}
                  onClick={() => forgetKept(one.name)}
                />
              </li>
            ))}
          </ul>
        </section>
      )}
    </div>
  );
}

/** The same choice where there is no room for a tree. */
export function PlaceSelect({ facets, total, filter, onPick }: Omit<PlaceTreeProps, 'onKept'>) {
  const value = filter.on ? `on ${filter.on}` : filter.place !== undefined ? placeId(filter.place) : ALL;
  return (
    <Select
      size="sm"
      aria-label={LIST.narrowPlace}
      value={value}
      onChange={(event) => {
        const id = event.target.value;
        if (id === ALL) onPick({});
        else if (id.startsWith('on ')) onPick({ on: id.slice(3) });
        else onPick({ place: id.slice('place '.length) });
      }}
    >
      <option value={ALL}>{`${LIST.all} (${formatCount(total)})`}</option>
      {(facets?.places ?? []).map((place) => (
        <optgroup key={place.value} label={place.value || LIST.notKnown}>
          <option value={placeId(place.value)}>{`${place.value || LIST.notKnown} (${formatCount(place.count)})`}</option>
          {(facets?.on ?? [])
            .filter((carrier) => same(carrier.building, place.value))
            .map((carrier) => (
              <option key={carrierId(carrier)} value={`on ${carrier.device_id}`}>
                {`${carrierLabel(carrier)} (${formatCount(carrier.count)})`}
              </option>
            ))}
        </optgroup>
      ))}
    </Select>
  );
}
