/**
 * Who is writing this down.
 *
 * Nocturne has no user directory and the core's audit trail has nowhere to put
 * an actor (see `crates/nocturne-ops/NOTES.md`), so every incident method
 * takes an `author` as free text instead. Asking for it on every note would be
 * absurd at three in the morning, so this browser remembers what was typed
 * last and every write sends it.
 *
 * It is remembered, not authenticated: the field is editable wherever it is
 * used and the timeline shows exactly what was sent, so nothing here pretends
 * to be an identity.
 *
 * Two places on one page can ask for it (the shift log and the notes of a
 * handover), and a second window can: they all show the same name, and typing
 * it in one of them is typing it in all.
 */

import { useSyncExternalStore } from 'react';
import { readStored, storageKey, writeStored } from '@/lib/storage';

const KEY = storageKey('ops.author');

/** What was typed here, for a browser that keeps nothing. */
let typed = '';

const watchers = new Set<() => void>();

function isString(value: unknown): value is string {
  return typeof value === 'string';
}

export function storedAuthor(): string {
  return readStored(KEY, isString) ?? typed;
}

export function rememberAuthor(name: string): void {
  typed = name;
  writeStored(KEY, name);
  for (const watcher of watchers) watcher();
}

function watch(watcher: () => void): () => void {
  watchers.add(watcher);
  // Another window of this browser: `storage` fires everywhere but where the
  // name was typed.
  window.addEventListener('storage', watcher);
  return () => {
    watchers.delete(watcher);
    window.removeEventListener('storage', watcher);
  };
}

/** The remembered name, and a setter that remembers the new one. */
export function useAuthor(): [string, (name: string) => void] {
  return [useSyncExternalStore(watch, storedAuthor), rememberAuthor];
}
