/** What can be done with a place, the same wherever its menu is opened. */

import { ArrowRightLeft, Copy, FolderInput, Hand, Lock, LockOpen, PencilLine, Plus, Star, StarOff, Trash } from 'lucide-react';
import type { MenuEntry } from '@/design/Menu';
import { isUnder, type Placed } from '../shared/places';
import { apart } from '../shared/text';
import { askPlace, topMost, type PlaceActions } from './usePlaceActions';

export interface PlaceMenuWays {
  actions: PlaceActions;
  isStar: (placed: Placed) => boolean;
  star: (placed: Placed) => void;
  /** Opens a field for a new place in it. */
  onNew: (placed: Placed) => void;
  /** Opens its name. */
  onRename: (placed: Placed) => void;
}

/** `places`: the one the menu was opened on, or all that are selected with it. */
export function placeMenu(places: readonly Placed[], ways: PlaceMenuWays): MenuEntry[] {
  const [placed] = places;
  if (!placed) return [];
  const { actions } = ways;
  const tops = topMost(places);
  const isLab = places.some((one) => one.row.lab_id !== undefined);
  const many: MenuEntry[] = [
    { label: 'Move to…', icon: FolderInput, shortcut: 'm', onSelect: () => askPlace({ ask: 'move', places: tops }) },
    { label: 'Copy as lines', icon: Copy, shortcut: 'y', onSelect: () => void actions.copy(places) },
    { type: 'separator' },
    { label: `Close these ${tops.length}`, icon: Lock, onSelect: () => void actions.close(tops, true) },
    { label: `Remove these ${tops.length}…`, icon: Trash, tone: 'danger', onSelect: () => void actions.remove(tops) },
  ];
  if (places.length > 1) return many;
  const isClosed = placed.row.closed !== undefined;
  const isStar = ways.isStar(placed);
  return [
    ...(placed.closed
      ? []
      : ([
          { label: 'New place in it…', icon: Plus, shortcut: 'n', onSelect: () => ways.onNew(placed) },
          { label: 'Rename', icon: PencilLine, shortcut: 'e', onSelect: () => ways.onRename(placed) },
          {
            label: 'Move to…',
            icon: FolderInput,
            shortcut: 'm',
            onSelect: () => askPlace({ ask: 'move', places: [placed] }),
          },
        ] satisfies MenuEntry[])),
    {
      label: isStar ? 'Take the star away' : 'Give it a star',
      icon: isStar ? StarOff : Star,
      onSelect: () => ways.star(placed),
    },
    { label: 'Copy the way to it', icon: Copy, shortcut: 'y', onSelect: () => void actions.copy([placed]) },
    { type: 'separator' },
    ...(placed.closed
      ? []
      : ([
          {
            label: 'Do not touch…',
            icon: Hand,
            onSelect: () => askPlace({ ask: 'keep_off', ref: placed.row.ref, name: placed.row.name }),
          },
          ...(isLab
            ? []
            : [
                {
                  label: 'It is the same as…',
                  icon: ArrowRightLeft,
                  onSelect: () => askPlace({ ask: 'merge', place: placed }),
                },
              ]),
        ] satisfies MenuEntry[])),
    // Closed because of what it is in, it is opened there.
    ...(placed.closed && !isClosed
      ? []
      : ([
          {
            label: isClosed ? 'Open it again' : `Close ${apart(placed.row.name)}`,
            icon: isClosed ? LockOpen : Lock,
            onSelect: () => void actions.close([placed], !isClosed),
          },
        ] satisfies MenuEntry[])),
    { label: 'Remove…', icon: Trash, tone: 'danger', onSelect: () => void actions.remove([placed]) },
  ];
}

/** Whether `to` can take all of these: nothing goes into itself. */
export const canTake = (to: Placed, places: readonly Placed[]) =>
  !to.closed && !places.some((placed) => isUnder(to, placed));
