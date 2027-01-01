/**
 * One letter, one verb: `P` puts something somewhere, `E` edits, on every
 * page of Places alike.
 *
 * They are not commands of the shell (`registerCommand`): those run while
 * somebody types as soon as they have a modifier, and `mod+Z` in a field is
 * of the text in it. And they can be switched off as a whole, for whoever
 * speaks to the computer instead of typing.
 */

import { useEffect, useLayoutEffect, useRef, type RefObject } from 'react';
import { create } from 'zustand';
import { allowsGlobalShortcuts, isEditableTarget, matchesShortcut } from '@/lib/keyboard';

export interface Verb {
  /** As `lib/keyboard` writes it, without a modifier: `p`, `/`, `[`. */
  key: string;
  /** What it does, as on its button: "Place…". */
  label: string;
  run: () => void;
}

export interface VerbSet {
  id: number;
  verbs: readonly Verb[];
  /** The part of the page they are about. */
  part?: RefObject<HTMLElement | null> | undefined;
  /** What a letter is about while the focus is in none of the parts: the highest. */
  rank: number;
}

interface Letters {
  /** What the parts of the page on screen can do. */
  sets: readonly VerbSet[];
  on: boolean;
  help: boolean;
  /** Where the focus was when the list of keys was asked for. */
  askedFrom: Element | null;
}

export const useLetters = create<Letters>(() => ({ sets: [], on: true, help: false, askedFrom: null }));

export const letters = {
  switch: (on: boolean) => useLetters.setState({ on }),
  help: (help: boolean) => useLetters.setState(help ? { help, askedFrom: document.activeElement } : { help }),
};

let nextId = 1;

/**
 * The verbs of a part of the page, for as long as it is on screen. Two parts
 * may each have an `E`: the one the focus is in is meant, and with the focus in
 * neither the one with the higher `rank` (a list before the tree beside it).
 */
export function useVerbs(
  verbs: readonly Verb[],
  { part, rank = 0 }: { part?: RefObject<HTMLElement | null>; rank?: number } = {},
): void {
  const latest = useRef(verbs);
  useLayoutEffect(() => {
    latest.current = verbs;
  });
  const text = verbs.map((verb) => `${verb.key} ${verb.label}`).join('\n');
  useEffect(() => {
    const id = nextId++;
    // What runs is looked up when the key is pressed: it knows what is chosen
    // then, and the list changes only when a verb comes or goes.
    const steady = latest.current.map(
      (verb): Verb => ({ ...verb, run: () => latest.current.find((one) => one.key === verb.key)?.run() }),
    );
    useLetters.setState((state) => ({ sets: [...state.sets, { id, verbs: steady, part, rank }] }));
    return () => useLetters.setState((state) => ({ sets: state.sets.filter((set) => set.id !== id) }));
  }, [text, part, rank]);
}

/** The parts in the order a letter asks them. */
export function inOrder(sets: readonly VerbSet[], target: EventTarget | null): VerbSet[] {
  const isIn = (set: VerbSet) => target instanceof Node && set.part?.current?.contains(target) === true;
  return [...sets].sort((a, b) => Number(isIn(b)) - Number(isIn(a)) || b.rank - a.rank || b.id - a.id);
}

/** Whether a key pressed there is somebody else's: a field, a menu, a dialog. */
function isTaken(event: KeyboardEvent): boolean {
  if (event.defaultPrevented || event.isComposing) return true;
  const { target } = event;
  if (isEditableTarget(target) || !allowsGlobalShortcuts(target)) return true;
  if (document.getElementById('root')?.inert) return true;
  return target instanceof Element && target.closest('[role="menu"], [role="listbox"], [role="dialog"]') !== null;
}

/** The verb a key stands for now. */
export function verbFor(event: KeyboardEvent, { sets, on }: Pick<Letters, 'sets' | 'on'>): Verb | undefined {
  if (!on || isTaken(event)) return undefined;
  for (const { verbs } of inOrder(sets, event.target)) {
    const verb = verbs.find((one) => matchesShortcut(event, one.key));
    if (verb) return verb;
  }
  return undefined;
}

export interface Ways {
  undo: () => void;
  redo: () => void;
}

/** Listens for as long as a page of Places is on screen. */
export function useLetterKeys({ undo, redo }: Ways): void {
  const latest = useRef({ undo, redo });
  useLayoutEffect(() => {
    latest.current = { undo, redo };
  });
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (isTaken(event)) return;
      // Modifiers cannot be switched off, and nothing is said by mistake.
      const way = matchesShortcut(event, 'mod+z')
        ? latest.current.undo
        : matchesShortcut(event, 'mod+shift+z') || matchesShortcut(event, 'mod+y')
          ? latest.current.redo
          : undefined;
      if (way) {
        event.preventDefault();
        if (!event.repeat) way();
        return;
      }
      const state = useLetters.getState();
      const verb =
        verbFor(event, state) ??
        (state.on && matchesShortcut(event, '?') ? { run: () => letters.help(true) } : undefined);
      if (!verb) return;
      event.preventDefault();
      // A letter held down does it once.
      if (!event.repeat) verb.run();
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);
}
