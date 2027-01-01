/**
 * *Place* as a field of somebody else's form: what it shows, and the writing
 * once the device is there. A place is a record of its own, so it is written
 * after the device and has its own Undo.
 */

import { type ReactNode, useState } from 'react';
import { useHasMethod } from '@/api/hooks';
import type { OfRow } from '@/api/types/places/tree';
import { Field } from '@/design/Field';
import { useDoor } from '../door/useDoor';
import { type Choice, choiceText, sameChoice } from '../pick/choice';
import { PlacePicker } from '../pick/PlacePicker';
import { apart } from '../shared/text';
import { useMine, usePlaces } from '../shared/usePlaces';
import { refOfDevice, useWhere } from './useWhere';
import type { Located } from './Where';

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

export function usePlaceField({ device, hint }: { device?: Located | null; hint?: string } = {}): PlaceField {
  const offered = useHasMethod('places.apply') === true && !device?.lab;
  const where = useWhere(offered && device ? [device.id] : []);
  const was = written(device ? where.rows?.get(device.id) : undefined);
  // `undefined`: nobody touched it, and what is written shows.
  const [touched, setTouched] = useState<{ choice: Choice | null; name: string } | undefined>(undefined);
  const chosen = touched?.choice;
  const door = useDoor();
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
      />
    ) : null,
    async put(devices) {
      if (chosen === undefined || devices.length === 0 || (device && !isChanged)) return true;
      const things = devices.map((one) => ({ ref: refOfDevice(one.id), name: one.name }));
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
}: {
  value: Choice | null;
  onChange: (choice: Choice | null, name: string) => void;
  disabled: boolean;
  hint?: string;
}) {
  const { places, query } = usePlaces();
  const { mine } = useMine();
  return (
    <Field
      label="Place"
      hint={hint ?? 'Type a building and a closet. One that is not there yet is made.'}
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
