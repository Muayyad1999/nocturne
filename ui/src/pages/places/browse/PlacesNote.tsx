/** What is missing from the picture, said on top of it: nothing is left out in silence. */

import type { RpcError } from '@/api/errors';
import type { PlaceList } from '@/api/types/places/tree';
import { Icon } from '@/design/Icon';
import { TriangleAlert } from 'lucide-react';
import { plural } from '@/lib/format';
import { momentOf } from '../shared/days';
import { listed } from '../shared/text';
import styles from './PlacesNote.module.css';

export interface PlacesNoteProps {
  list: PlaceList;
  /** The last reading failed; what stands here is older. */
  error: RpcError | null;
  at: number;
}

export function PlacesNote({ list, error, at }: PlacesNoteProps) {
  const unreadable = list.unreadable ?? [];
  const places = list.left_out?.find((one) => one.what === 'places');
  const notes = [
    error && `As of ${momentOf(at)}: the places could not be read again (${error.message}).`,
    unreadable.length > 0 &&
      `${plural(unreadable.length, 'record')} cannot be read by this version and ${unreadable.length === 1 ? 'is' : 'are'} left as ${unreadable.length === 1 ? 'it is' : 'they are'}: ${listed(unreadable.map((one) => `${one.ref} (${one.why})`))}.`,
    places &&
      `${places.count === undefined ? 'Some places are' : plural(places.count, 'place')} not shown: you may not see ${places.count === 1 ? 'it' : 'them'}.`,
  ].filter((note) => typeof note === 'string');
  if (notes.length === 0) return null;
  return (
    <div className={styles.notes} role="status">
      {notes.map((note) => (
        <p key={note}>
          <Icon icon={TriangleAlert} size={14} /> {note}
        </p>
      ))}
    </div>
  );
}
