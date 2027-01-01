/** What is open in the tree, kept in this browser: everybody has their own corner of a campus. */

import { create } from 'zustand';
import { readStored, storageKey, writeStored } from '@/lib/storage';

const KEY = storageKey('places.tree');

const isToggles = (value: unknown): value is Record<string, boolean> =>
  typeof value === 'object' && value !== null && Object.values(value).every((one) => typeof one === 'boolean');

interface View {
  toggled: Readonly<Record<string, boolean>>;
}

export const usePlacesView = create<View>(() => ({ toggled: readStored(KEY, isToggles) ?? {} }));

export function toggle(change: Readonly<Record<string, boolean>>): void {
  const toggled = { ...usePlacesView.getState().toggled, ...change };
  usePlacesView.setState({ toggled });
  writeStored(KEY, toggled);
}
