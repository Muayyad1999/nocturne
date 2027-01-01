/** What is made when it is written: the new places with their kinds, and how many of everything else. */

import type { PlaceKind } from '@/api/types/places/door';
import type { NewPlace, PlacesReading } from '@/api/types/places/read';
import { Icon } from '@/design/Icon';
import { Select } from '@/design/Select';
import { plural } from '@/lib/format';
import { PLACE_KIND_ORDER, PLACE_KINDS } from '../shared/kinds';
import { listed } from '../shared/text';
import { Name } from '../shared/Way';
import { makesText } from './words';
import styles from './paste.module.css';

/** So many new places are shown; a campus with more is looked at as rows. */
const SHOWN = 60;

export function Makes({
  reading,
  disabled,
  onKind,
}: {
  reading: PlacesReading;
  disabled: boolean;
  onKind: (key: string, kind: PlaceKind) => void;
}) {
  const makes = makesText(reading);
  const { places } = reading.will_make;
  const sites = (reading.sites ?? []).filter((site) => site.fill && site.devices > 0);
  const touches = reading.touches ?? [];
  if (makes.length === 0 && sites.length === 0 && touches.length === 0) return null;
  return (
    <section className={styles.makes} aria-label="What it makes">
      {makes.length > 0 && <p>It makes {listed(makes, 8)}.</p>}
      {places.length > 0 && (
        // Somebody has to look where a kind was guessed; where the list says it, the rows are what counts.
        <details key={reading.id} open={places.some((place) => place.guessed)}>
          <summary>{plural(places.length, 'new place')}, and what each of them is</summary>
          <ul className={styles.tree} aria-label="New places">
            {places.slice(0, SHOWN).map((place) => (
              <NewOne key={place.key} place={place} disabled={disabled} onKind={onKind} />
            ))}
            {places.length > SHOWN && <li className={styles.quiet}>and {plural(places.length - SHOWN, 'more place', 'more places')}</li>}
          </ul>
        </details>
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

function NewOne({ place, disabled, onKind }: { place: NewPlace; disabled: boolean; onKind: (key: string, kind: PlaceKind) => void }) {
  return (
    <li style={{ paddingInlineStart: `calc(${place.depth} * var(--sp-16))` }}>
      <Icon icon={PLACE_KINDS[place.kind].icon} size={14} />
      <span className={styles.newName}>
        <Name>{place.name}</Name>
      </span>
      {place.path && !place.parent && (
        <span className={styles.quiet} dir="auto">
          in {place.path}
        </span>
      )}
      <span className={styles.newKind}>
        <Select
          size="sm"
          aria-label={`${place.name} is`}
          disabled={disabled}
          value={place.kind}
          options={PLACE_KIND_ORDER.map((kind) => ({ value: kind, label: PLACE_KINDS[kind].label }))}
          onChange={(event) => onKind(place.key, event.target.value as PlaceKind)}
        />
      </span>
      <span className={styles.quiet}>{plural(place.rows, 'row')}</span>
    </li>
  );
}
