/** What is made when it is written: the new places by what they are, and how many of everything else. */

import { type ReactNode, useRef, useState } from 'react';
import type { PlaceKind } from '@/api/types/places/door';
import type { NewPlace, PlacesReading } from '@/api/types/places/read';
import { Button } from '@/design/Button';
import { Icon } from '@/design/Icon';
import { Select } from '@/design/Select';
import { plural } from '@/lib/format';
import { PLACE_KIND_ORDER, PLACE_KINDS } from '../shared/kinds';
import { listed } from '../shared/text';
import { Name } from '../shared/Way';
import { groupsOf, makesText, type NewPlaces } from './words';
import styles from './paste.module.css';

/** So many of a group are shown each by itself; a campus with more is looked at as rows. */
const SHOWN = 60;

export interface MakesProps {
  reading: PlacesReading;
  disabled: boolean;
  /** What new places are, by their `key`: one of them, or a whole group. */
  onKinds: (kinds: Record<string, PlaceKind>) => void;
}

export function Makes({ reading, disabled, onKinds }: MakesProps) {
  // What each was when it was first seen: a place of which somebody says that
  // it is a closet stays in its line, and does not go from under the pointer.
  const first = useRef(new Map<string, PlaceKind>());
  const { places } = reading.will_make;
  for (const { key, kind } of places) if (!first.current.has(key)) first.current.set(key, kind);

  const makes = makesText(reading);
  const sites = (reading.sites ?? []).filter((site) => site.fill && site.devices > 0);
  const touches = reading.touches ?? [];
  if (makes.length === 0 && sites.length === 0 && touches.length === 0) return null;
  return (
    <section className={styles.makes} aria-label="What it makes">
      {makes.length > 0 && <p>It makes {listed(makes, 8)}.</p>}
      {places.length > 0 && (
        <ul className={styles.tree} aria-label="New places">
          {groupsOf(places, first.current).map((group) => {
            const [only, ...others] = group.places;
            if (!only) return null;
            return others.length === 0 ? (
              <NewOne key={group.kind} place={only} disabled={disabled} onKinds={onKinds} />
            ) : (
              <Group key={group.kind} group={group} disabled={disabled} onKinds={onKinds} />
            );
          })}
        </ul>
      )}
      {sites.length > 0 && (
        <p className={styles.quiet}>
          Site is filled where it is empty: {listed(sites.map((site) => `${site.text} for ${plural(site.devices, 'device')}`))}.
        </p>
      )}
      {touches.map((text) => (
        <p key={text} className={styles.quiet}>
          {text}
        </p>
      ))}
    </section>
  );
}

function Kind({
  label,
  value,
  disabled,
  onChange,
}: {
  label: string;
  /** Missing: they are not all of one kind. */
  value: PlaceKind | undefined;
  disabled: boolean;
  onChange: (kind: PlaceKind) => void;
}) {
  return (
    <span className={styles.newKind}>
      <Select
        size="sm"
        aria-label={label}
        disabled={disabled}
        value={value ?? ''}
        options={[
          ...(value === undefined ? [{ value: '', label: 'different' }] : []),
          ...PLACE_KIND_ORDER.map((kind) => ({ value: kind, label: PLACE_KINDS[kind].label })),
        ]}
        onChange={(event) => event.target.value !== '' && onChange(event.target.value as PlaceKind)}
      />
    </span>
  );
}

function Line({ icon, children, end }: { icon: PlaceKind; children: ReactNode; end: ReactNode }) {
  return (
    <div className={styles.newLine}>
      <Icon icon={PLACE_KINDS[icon].icon} size={14} />
      <span className={styles.newName}>{children}</span>
      {end}
    </div>
  );
}

function NewOne({ place, disabled, onKinds }: { place: NewPlace } & Omit<MakesProps, 'reading'>) {
  return (
    <li>
      <Line
        icon={place.kind}
        end={
          <>
            <Kind label={`${place.name} is`} value={place.kind} disabled={disabled} onChange={(kind) => onKinds({ [place.key]: kind })} />
            <span className={styles.quiet}>{plural(place.rows, 'row')}</span>
          </>
        }
      >
        <Name>{place.name}</Name>
        {place.path && (
          <span className={styles.quiet}>
            {' '}
            in <bdi>{place.path}</bdi>
          </span>
        )}
      </Line>
    </li>
  );
}

/** "18 rooms in Building B and Building C: Attic 1, Attic 2 and 16 more", one menu for all of them. */
function Group({ group, disabled, onKinds }: { group: NewPlaces } & Omit<MakesProps, 'reading'>) {
  const [isOpen, setOpen] = useState(false);
  const { places, now, within } = group;
  const what = now === undefined ? plural(places.length, 'place') : plural(places.length, PLACE_KINDS[now].label, PLACE_KINDS[now].many);
  return (
    <li>
      <Line
        icon={now ?? group.kind}
        end={
          <>
            <Kind
              label={`All ${places.length} are`}
              value={now}
              disabled={disabled}
              onChange={(kind) => onKinds(Object.fromEntries(places.map((place) => [place.key, kind])))}
            />
            <Button size="sm" variant="ghost" aria-expanded={isOpen} onClick={() => setOpen(!isOpen)}>
              {isOpen ? 'Only the sum' : 'Each of them'}
            </Button>
          </>
        }
      >
        {what}
        {within.length > 0 && ` in ${listed(within, 2)}`}: <bdi>{listed(places.map((place) => place.name), 4)}</bdi>
      </Line>
      {isOpen && (
        <ul className={styles.each} aria-label={`The ${what}`}>
          {places.slice(0, SHOWN).map((place) => (
            <NewOne key={place.key} place={place} disabled={disabled} onKinds={onKinds} />
          ))}
          {places.length > SHOWN && (
            <li className={styles.quiet}>and {plural(places.length - SHOWN, 'more place', 'more places')}, in the rows below</li>
          )}
        </ul>
      )}
    </li>
  );
}
