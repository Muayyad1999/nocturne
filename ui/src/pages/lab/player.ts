/**
 * Stepping through the recorded packets and playing them, one event after the
 * other. It moves over what the list shows, so a filter is also what is played.
 */

import { useEffect, useEffectEvent } from 'react';
import { useStore } from 'zustand';
import type { PacketEvent } from '@/api/types/lab';
import { allowsGlobalShortcuts, isEditableTarget } from '@/lib/keyboard';
import { STEP_MS, stepFrom, type PacketFilter } from './packets';
import type { RecorderStore } from './recorder';

export interface Player {
  first: () => void;
  back: () => void;
  forward: () => void;
  last: () => void;
  toggle: () => void;
}

/** Whether more of what the list shows may still come. */
function moreMayCome(store: RecorderStore, filter: PacketFilter): boolean {
  const { state, recording } = store.getState();
  if (state.name !== 'on' && state.name !== 'starting') return false;
  if (filter.pdu !== null) return false;
  return filter.trace === null || !recording.ends.has(filter.trace);
}

export function usePlayer(
  store: RecorderStore,
  list: readonly PacketEvent[],
  filter: PacketFilter,
  /** The keys work only while the packets are on the screen. */
  on: boolean,
): Player {
  const playing = useStore(store, (recorder) => recorder.playing);
  const speed = useStore(store, (recorder) => recorder.speed);

  const show = (event: PacketEvent | undefined, more: { playing?: boolean } = { playing: false }) => {
    if (event) store.setState({ current: event, ...more });
  };
  const at = () => store.getState().current?.seq ?? null;

  const player: Player = {
    first: () => show(list[0]),
    back: () => show(stepFrom(list, at(), -1)),
    forward: () => show(stepFrom(list, at(), 1)),
    last: () => show(list.at(-1)),
    toggle: () => {
      if (store.getState().playing) {
        store.setState({ playing: false });
        return;
      }
      // At the end of something that is over, playing means seeing it again.
      const ended = stepFrom(list, at(), 1) === undefined && !moreMayCome(store, filter);
      store.setState({ playing: true, ...(ended ? { current: null } : {}) });
    },
  };

  const beat = useEffectEvent(() => {
    const next = stepFrom(list, at(), 1);
    if (next) show(next, {});
    else if (!moreMayCome(store, filter)) store.setState({ playing: false });
  });
  useEffect(() => {
    if (!on || !playing) return;
    beat();
    const timer = window.setInterval(() => beat(), STEP_MS / speed);
    return () => window.clearInterval(timer);
  }, [on, playing, speed]);

  const onKey = useEffectEvent((event: KeyboardEvent) => {
    if (event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return;
    const press =
      event.key === 'ArrowLeft'
        ? player.back
        : event.key === 'ArrowRight'
          ? player.forward
          : event.key === ' '
            ? player.toggle
            : null;
    if (!press || !isOurs(event)) return;
    event.preventDefault();
    event.stopPropagation();
    press();
  });
  useEffect(() => {
    if (!on) return;
    // Before the canvas gets them: it moves its view with the arrows, and
    // while packets are followed left and right are theirs.
    const listener = (event: KeyboardEvent) => onKey(event);
    window.addEventListener('keydown', listener, true);
    return () => window.removeEventListener('keydown', listener, true);
  }, [on]);

  return player;
}

/** What the arrows and Space mean to the things that have a use for them. */
const ARROWS_ARE_THEIRS =
  'input, [role="tablist"], [role="radiogroup"], [role="separator"], [role="slider"], [role="menu"], [role="dialog"]';
const SPACE_IS_THEIRS = `${ARROWS_ARE_THEIRS}, button, a, summary, [role="button"]`;

function isOurs(event: KeyboardEvent): boolean {
  const { target } = event;
  if (isEditableTarget(target) || !allowsGlobalShortcuts(target)) return false;
  // A dialog or a drawer over the lab has the keys, wherever the focus is.
  if (document.querySelector('[role="dialog"], [role="alertdialog"]')) return false;
  return !(
    target instanceof Element && target.closest(event.key === ' ' ? SPACE_IS_THEIRS : ARROWS_ARE_THEIRS)
  );
}
