/** The tree with what belongs to it: find, new, and the two trays below. */

import { Plus } from 'lucide-react';
import { useDeferredValue, useEffect, useMemo, useRef, useState } from 'react';
import { NavLink, useNavigate } from 'react-router';
import type { Ref } from '@/api/types/places/door';
import type { PlaceList } from '@/api/types/places/tree';
import { Button } from '@/design/Button';
import { SearchInput } from '@/design/SearchInput';
import { formatCount, plural } from '@/lib/format';
import { choiceOfPlace, findPlaces } from '../pick/match';
import { canTake, placeMenu } from '../place/placeMenu';
import { askPlace, topMost, usePlaceActions } from '../place/usePlaceActions';
import { useDoor } from '../door/useDoor';
import { useVerbs, type Verb } from '../keys/verbs';
import type { Dragged } from '../shared/drag';
import { placePath } from '../shared/doors';
import type { Placed, Places } from '../shared/places';
import { apart } from '../shared/text';
import { useMine } from '../shared/usePlaces';
import { NewPlace, RenamePlace } from '../tree/NameField';
import { openTo, treeLines } from '../tree/lines';
import { type Drop, Tree, type TreeHandle } from '../tree/Tree';
import styles from './TreePane.module.css';
import { toggle, usePlacesView } from './usePlacesView';

const NONE: ReadonlySet<Ref> = new Set();

export interface TreePaneProps {
  places: Places;
  list: PlaceList;
  opened: Placed | undefined;
}

export function TreePane({ places, list, opened }: TreePaneProps) {
  const navigate = useNavigate();
  const actions = usePlaceActions();
  const door = useDoor();
  const { mine, star } = useMine();
  const { toggled } = usePlacesView();
  const [text, setText] = useState('');
  const [picked, setPicked] = useState<ReadonlySet<Ref>>(NONE);
  const [current, setCurrent] = useState<Placed | null>();
  const [editing, setEditing] = useState<Ref | null>(null);
  const [making, setMaking] = useState<{ under: Ref | null } | null>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const treeRef = useRef<TreeHandle>(null);
  const paneRef = useRef<HTMLDivElement>(null);

  const q = useDeferredValue(text.trim());
  const found = useMemo(() => (q === '' ? undefined : findPlaces(places.all, q)), [places, q]);
  const lines = useMemo(
    () => treeLines({ places, toggled, found: found && new Set(found) }),
    [places, toggled, found],
  );
  const favourites = useMemo(() => new Set(mine?.favourites), [mine]);
  // What somebody else removed is not selected any more.
  const selected = useMemo(() => new Set([...picked].filter((ref) => places.byRef.has(ref))), [picked, places]);

  // Opened from somewhere else, the tree shows where that is; once, so that
  // it can be shut again under the eyes of whoever reads the page.
  const openedRef = opened?.row.ref;
  const shownFor = useRef<Ref>(undefined);
  useEffect(() => {
    if (!opened || shownFor.current === openedRef) return;
    shownFor.current = openedRef;
    toggle(openTo(opened));
  }, [opened, openedRef]);

  const open = (placed: Placed) => void navigate(placePath(placed.row.id));
  /** What a letter is about; nothing while the row it is meant for is awaited. */
  const here = current === null ? undefined : (current ?? opened);
  /** What a verb is about: all that is selected if the current one is among them, else that one. */
  const about = (at: Placed | undefined): Placed[] => {
    if (at && !selected.has(at.row.ref)) return [at];
    return places.all.filter((one) => selected.has(one.row.ref));
  };

  const startNew = (under: Placed | null) => {
    // Nothing is made in what is closed; the closed place itself is opened first.
    const into = under?.closed ? null : under;
    setText('');
    setEditing(null);
    if (into) toggle({ ...openTo(into), [into.row.ref]: true });
    setMaking({ under: into?.row.ref ?? null });
  };
  const startRename = (placed: Placed) => {
    setMaking(null);
    toggle(openTo(placed));
    setEditing(placed.row.ref);
  };
  const backToTree = (at?: Ref) => treeRef.current?.focus(at);
  const leaveField = (at?: Ref) => treeRef.current?.focusIfFree(at);

  const menu = (placed: Placed) =>
    placeMenu(about(placed), {
      actions,
      isStar: (one) => favourites.has(one.row.ref),
      star: (one) => star(one.row.ref),
      onNew: startNew,
      onRename: startRename,
    });

  const verbs: Verb[] = [
    { key: '/', label: 'Find a place', run: () => searchRef.current?.focus() },
    { key: 'n', label: 'New place', run: () => current !== null && startNew(here ?? null) },
    {
      key: 'e',
      label: 'Rename',
      run: () => {
        if (here && !here.closed) startRename(here);
      },
    },
    {
      key: 'm',
      label: 'Move to…',
      run: () => {
        const moved = topMost(about(here)).filter((placed) => !placed.closed);
        if (moved.length > 0) askPlace({ ask: 'move', places: moved });
      },
    },
    { key: 'y', label: 'Copy the way to it', run: () => void (about(here).length > 0 && actions.copy(about(here))) },
  ];
  useVerbs(verbs, { part: paneRef });

  const nudge = (placed: Placed, way: 'up' | 'down' | 'in' | 'out') => {
    // As they stand in the tree: what is closed or of a lab stands elsewhere.
    const siblings = (placed.parent?.children ?? places.top).filter(
      (one) => one.closed === placed.closed && one.row.lab_id === placed.row.lab_id,
    );
    const at = siblings.indexOf(placed);
    if (way === 'up') {
      const before = siblings[at - 1];
      if (before) void actions.move([placed], placed.parent ?? null, before);
    } else if (way === 'down') {
      const next = siblings[at + 1];
      // There is only "before": behind the next one is the one below it in front of this.
      if (next) void actions.move([next], placed.parent ?? null, placed);
    } else if (way === 'in') {
      const into = siblings[at - 1];
      if (into && !into.closed) {
        toggle({ [into.row.ref]: true });
        void actions.move([placed], into);
      }
    } else if (placed.parent) void actions.move([placed], placed.parent.parent ?? null, placed.parent);
  };

  const drop = (dragged: Dragged, { over, how }: Drop) => {
    if (dragged.what === 'things') {
      void door.put(dragged.items, choiceOfPlace(over), over.row.name);
      return;
    }
    const moved = topMost(places.all.filter((placed) => dragged.items.some((item) => item.ref === placed.row.ref)));
    const into = how === 'into' ? over : (over.parent ?? null);
    if (moved.length === 0 || (into && !canTake(into, moved))) return;
    if (how === 'into') {
      toggle({ [over.row.ref]: true });
      void actions.move(moved, over);
      return;
    }
    const siblings = (into ? into.children : places.top).filter((placed) => !moved.includes(placed));
    const before = how === 'before' ? over : siblings[siblings.indexOf(over) + 1];
    if (before) void actions.move(moved, into, before);
    else {
      // Behind the last one: that one goes in front of them, then they are in
      // the same row in the order one dropped them.
      void door.apply(
        {
          ops: [
            ...moved.map((placed) => ({ op: 'place.move' as const, ref: placed.row.ref, to: into?.row.ref ?? null })),
            ...siblings.map((placed) => ({
              op: 'place.move' as const,
              ref: placed.row.ref,
              to: into?.row.ref ?? null,
              before: moved[0]?.row.ref ?? '',
            })),
          ],
        },
        { title: `Move ${apart(moved[0]?.row.name ?? '')} behind ${apart(over.row.name)}` },
      );
    }
  };

  const editingPlace = editing === null ? undefined : places.byRef.get(editing);
  const under = making?.under ? places.byRef.get(making.under) : undefined;
  const field = making && (
    <NewPlace
      key={making.under ?? ''}
      under={under ?? null}
      onClose={() => {
        setMaking(null);
        leaveField();
      }}
      onMade={([first]) => {
        setMaking(null);
        leaveField(first);
      }}
    />
  );

  const count = places.all.length;
  return (
    <section ref={paneRef} className={styles.pane} aria-label="All places">
      <div className={styles.head}>
        <SearchInput
          ref={searchRef}
          size="sm"
          className={styles.search}
          aria-label="Find a place"
          placeholder="Find a place"
          value={text}
          onChange={setText}
          onKeyDown={(event) => {
            const first = found?.[0];
            if (event.key === 'Enter' && first) open(first);
            else if (event.key === 'ArrowDown') backToTree();
            else return;
            event.preventDefault();
          }}
        />
        <Button size="sm" icon={Plus} title="New place at the top (N makes one in the place that is open)" onClick={() => startNew(null)}>
          New
        </Button>
      </div>
      {found && (
        <p className={styles.found} role="status">
          {found.length === 0 ? `No place is called “${q}”, nor was one.` : plural(found.length, 'place')}
        </p>
      )}
      <div className={styles.tree}>
        {count === 0 && making === null ? (
          <p className={styles.found}>No places yet.</p>
        ) : (
          <Tree
            ref={treeRef}
            lines={lines}
            opened={opened}
            onOpen={open}
            onToggle={(key, isOpen) => toggle({ [key]: isOpen })}
            selected={selected}
            onSelect={setPicked}
            favourites={favourites}
            onCurrent={setCurrent}
            menu={menu}
            onRename={startRename}
            onNudge={nudge}
            onDrop={drop}
            editing={
              editingPlace && {
                ref: editingPlace.row.ref,
                field: (
                  <RenamePlace
                    placed={editingPlace}
                    onClose={() => {
                      setEditing(null);
                      leaveField();
                    }}
                  />
                ),
              }
            }
            making={making ? { under: under?.row.ref ?? null, field } : undefined}
          />
        )}
      </div>
      <nav className={styles.trays} aria-label="Things without a place">
        <NavLink to="/places/without" className={styles.tray} data-some={list.without_place > 0 || undefined}>
          Without a place <span className={styles.count}>{formatCount(list.without_place)}</span>
        </NavLink>
        {list.nowhere > 0 && (
          <NavLink to="/places/nowhere" className={styles.tray}>
            No place needed <span className={styles.count}>{formatCount(list.nowhere)}</span>
          </NavLink>
        )}
      </nav>
    </section>
  );
}

