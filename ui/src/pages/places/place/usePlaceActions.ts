/**
 * What can be done to places, wherever they are shown: in the tree, on their
 * page, in a menu, by a letter. Each is one step with its Undo.
 */

import { useMemo } from 'react';
import { create } from 'zustand';
import { rpc } from '@/api/client';
import type { Op, PlaceKind, Ref } from '@/api/types/places/door';
import type { PlacePage } from '@/api/types/places/tree';
import { toast } from '@/design/Toast';
import { copyText } from '@/lib/clipboard';
import { useDoor, type Words } from '../door/useDoor';
import type { Outcome } from '../door/write';
import { PLACE_KINDS } from '../shared/kinds';
import { type Placed, wayTo } from '../shared/places';
import { apart, listed } from '../shared/text';

/** The dialogs a place can ask for; one is open at a time. */
export type PlaceQuestion =
  | { ask: 'move'; places: readonly Placed[] }
  | { ask: 'merge'; place: Placed }
  | { ask: 'keep_off'; ref: Ref; name: string };

export const usePlaceQuestion = create<{ question: PlaceQuestion | null }>(() => ({ question: null }));
export const askPlace = (question: PlaceQuestion | null) => usePlaceQuestion.setState({ question });

/** The number of the step a place was last written in, as it is now. */
export async function revOf(ref: Ref): Promise<number | undefined> {
  try {
    return (await rpc<PlacePage>('places.get', { ref })).record?.rev;
  } catch {
    // Without it the step is still kept and can be taken back; it only does
    // not notice that somebody was faster.
    return undefined;
  }
}

/** What is still to be done where it is written only by *Try again* in the message. */
type Late = NonNullable<Words['late']>;

export interface PlaceActions {
  /** `rev` as it was when the name was opened. */
  rename: (placed: Placed, name: string, rev?: number, late?: Late) => Promise<Outcome>;
  /** Makes places of these names in one step; answers with what was made. */
  make: (under: Placed | null, names: readonly string[], kind: PlaceKind, late?: Late) => Promise<Outcome>;
  /** `null` is the top; `before` a sibling it goes in front of. */
  move: (places: readonly Placed[], to: Placed | null, before?: Placed) => Promise<Outcome>;
  close: (places: readonly Placed[], closed: boolean) => Promise<Outcome>;
  remove: (places: readonly Placed[]) => Promise<Outcome>;
  copy: (places: readonly Placed[]) => Promise<void>;
}

const namesOf = (places: readonly Placed[]) => listed(places.map((placed) => placed.row.name));

export function usePlaceActions(): PlaceActions {
  const door = useDoor();
  return useMemo<PlaceActions>(() => {
    const into = (to: Placed | null) => (to ? `into ${apart(to.row.name)}` : 'to the top');
    return {
      rename: (placed, name, rev, late) =>
        door.apply(
          { ops: [{ op: 'place.save', ref: placed.row.ref, name, ...(rev === undefined ? {} : { rev }) }] },
          {
            title: `Rename ${apart(placed.row.name)} to ${apart(name)}`,
            done: `It is called ${apart(name)} now`,
            more: () => `${apart(placed.row.name)} still finds it.`,
            ...(late ? { late } : {}),
          },
        ),
      make: (under, names, kind, late) => {
        const what = names.length === 1 ? apart(names[0] ?? '') : `${names.length} ${PLACE_KINDS[kind].many}`;
        return door.apply(
          {
            ops: names.map(
              (name, at): Op => ({
                op: 'place.save',
                tmp: `new${at + 1}`,
                name,
                kind,
                ...(under ? { parent: under.row.ref } : {}),
              }),
            ),
          },
          {
            title: `Make ${what}${under ? ` in ${apart(under.row.name)}` : ''}`,
            done: `${what} ${names.length === 1 ? 'is' : 'are'} there${under ? `, in ${apart(under.row.name)}` : ''}`,
            ...(late ? { late } : {}),
          },
        );
      },
      move: (places, to, before) =>
        door.apply(
          {
            ops: places.map(
              (placed): Op => ({
                op: 'place.move',
                ref: placed.row.ref,
                to: to?.row.ref ?? null,
                ...(before ? { before: before.row.ref } : {}),
              }),
            ),
          },
          {
            title: `Move ${namesOf(places)} ${before ? `before ${apart(before.row.name)}` : into(to)}`,
          },
        ),
      close: (places, closed) =>
        door.apply(
          { ops: places.map((placed): Op => ({ op: 'place.save', ref: placed.row.ref, closed })) },
          closed
            ? {
                title: `Close ${namesOf(places)}`,
                done: `${namesOf(places)} ${places.length === 1 ? 'is' : 'are'} closed`,
                more: () => `${places.length === 1 ? 'It stands' : 'They stand'} under Closed, with ${places.length === 1 ? 'its' : 'their'} history.`,
              }
            : { title: `Open ${namesOf(places)} again`, done: `${namesOf(places)} ${places.length === 1 ? 'is' : 'are'} open again` },
        ),
      remove: (places) =>
        door.apply(
          { ops: places.map((placed): Op => ({ op: 'place.remove', ref: placed.row.ref })) },
          { title: `Remove ${namesOf(places)}`, forGood: true },
        ),
      copy: async (places) => {
        const text = places.map(wayTo).join('\n');
        if (await copyText(text)) {
          toast.success('Copied', { description: places.length === 1 ? text : `${places.length} places` });
        }
      },
    };
  }, [door]);
}

/** Places in the order of the tree without those that go along with another one. */
export function topMost(places: readonly Placed[]): Placed[] {
  const all = new Set(places);
  return places.filter((placed) => {
    for (let at = placed.parent; at; at = at.parent) if (all.has(at)) return false;
    return true;
  });
}

