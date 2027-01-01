/**
 * *Place* as a field of somebody else's form: what it shows, and the writing
 * once the device is there. A place is a record of its own, so it is written
 * after the device and has its own Undo.
 */

import { type ReactNode, useRef, useState } from 'react';
import { useHasMethod } from '@/api/hooks';
import type { Op } from '@/api/types/places/door';
import type { OfRow } from '@/api/types/places/tree';
import { Field } from '@/design/Field';
import { plural } from '@/lib/format';
import { useDoor } from '../door/useDoor';
import { type Choice, choiceText, NewPlaces, sameChoice } from '../pick/choice';
import { PlacePicker } from '../pick/PlacePicker';
import { apart } from '../shared/text';
import { useMine, usePlaces } from '../shared/usePlaces';
import { refOfDevice, useWhere } from './useWhere';
import type { Located } from './Where';
import { afterwards, beforehand, joins, useCanJoin, useWritten, writtenOf } from './written';

export interface PlaceField {
  /** Nothing where this build has no places, or for a device of a lab. */
  field: ReactNode;
  /** Something is chosen that is not written. */
  isChanged: boolean;
  /** Writes it. `false`: it is not written, which was said; the form stays. */
  put: (devices: readonly Located[]) => Promise<boolean>;
  reset: () => void;
}

const written = (row: OfRow | undefined): Choice | null =>
  row?.place ? { is: 'place', ref: row.place.ref } : row?.nowhere ? { is: 'nowhere', nowhere: row.nowhere } : null;

export interface PlaceFieldOptions {
  /** The one that is edited; missing where devices are added. */
  device?: Located | null;
  /** What those that are added will be called: some may be written down already. */
  names?: readonly string[];
  hint?: string;
}

export function usePlaceField({ device, names = [], hint }: PlaceFieldOptions = {}): PlaceField {
  const offered = useHasMethod('places.apply') === true && !device?.lab;
  const where = useWhere(offered && device ? [device.id] : []);
  const was = written(device ? where.rows?.get(device.id) : undefined);
  // `undefined`: nobody touched it, and what is written shows.
  const [touched, setTouched] = useState<{ choice: Choice | null; name: string } | undefined>(undefined);
  const chosen = touched?.choice;
  const door = useDoor();
  // Also when it is there and only its place was refused: that is tried again.
  const isAdded = useRef(!device).current;
  const canJoin = useCanJoin() && isAdded;
  const { places } = usePlaces({ enabled: offered });
  const already = useWritten(device ? [] : names, places);
  const value = chosen === undefined ? was : chosen;
  const isChanged = chosen !== undefined && !sameChoice(chosen, was);

  return {
    isChanged,
    reset: () => setTouched(undefined),
    field: offered ? (
      <ChoosePlace
        value={value}
        onChange={(choice, name) => setTouched({ choice, name })}
        // Until it is read nobody knows what would be replaced.
        disabled={device != null && !where.rows?.has(device.id)}
        hint={where.error && device ? `What is written could not be read: ${where.error.message}` : hint}
        already={beforehand(already, names.length === 1)}
      />
    ) : null,
    async put(devices) {
      if (devices.length === 0) return true;
      const things = devices.map((one) => ({ ref: refOfDevice(one.id), name: one.name }));
      const ids = new Set(devices.map((one) => one.id));
      const found = canJoin ? await writtenOf((one) => ids.has(one.id), places) : null;
      if (found && found.size > 0) {
        const made = new NewPlaces();
        const to = !chosen ? null : chosen.is === 'nowhere' ? { nowhere: chosen.nowhere } : { place: made.said(chosen) };
        const puts = to ? devices.map((one): Op => ({ op: 'gear.put', ref: found.get(one.id)?.ref ?? refOfDevice(one.id), ...to })) : [];
        const what = devices.length === 1 ? apart(devices[0]?.name ?? '') : plural(devices.length, 'device');
        const outcome = await door.apply(
          { ops: [...joins(found), ...made.ops, ...puts] },
          {
            title: to ? `${what} to ${touched?.name ?? ''}` : `${what}: written down already`,
            done: afterwards(found.size),
            ...(to ? { more: () => `${what} ${devices.length === 1 ? 'is' : 'are'} in ${touched?.name ?? ''}.` } : {}),
          },
        );
        if (outcome.is !== 'done') return false;
        setTouched(undefined);
        return true;
      }
      if (chosen === undefined || (device && !isChanged)) return true;
      if (chosen !== null) {
        const outcome = await door.put(things, chosen, touched?.name ?? '');
        if (outcome.is !== 'done') return false;
      } else if (device) {
        const name = apart(things[0]?.name ?? '');
        const outcome = await door.apply(
          // "It needs no place" is a field of its own, and stays where only the place is emptied.
          { ops: things.map(({ ref }) => ({ op: 'gear.save', ref, ...(was?.is === 'nowhere' ? { nowhere: null } : { place: null }) })) },
          { title: `${name}: place taken away`, done: `${name} has no place now` },
        );
        if (outcome.is !== 'done') return false;
      }
      setTouched(undefined);
      return true;
    },
  };
}

function ChoosePlace({
  value,
  onChange,
  disabled,
  hint,
  already,
}: {
  value: Choice | null;
  onChange: (choice: Choice | null, name: string) => void;
  disabled: boolean;
  hint?: string;
  /** What is written of them already, in a sentence; empty: nothing. */
  already: string;
}) {
  const { places, query } = usePlaces();
  const { mine } = useMine();
  return (
    <Field
      label="Place"
      hint={[already, hint ?? 'Type a building and a closet. One that is not there yet is made.'].filter(Boolean).join(' ')}
      {...(query.error ? { error: `The places could not be read: ${query.error.message}` } : {})}
    >
      <PlacePicker
        places={places}
        value={query.isPending ? null : value}
        onChange={(choice) => onChange(choice, choice ? choiceText(choice, places, 'last') : '')}
        recent={mine?.recent}
        favourites={mine?.favourites}
        disabled={disabled || query.isPending || query.isError}
        clearable
      />
    </Field>
  );
}
