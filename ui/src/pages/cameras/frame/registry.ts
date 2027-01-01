/**
 * What the page of cameras is made of. Each delivery fills folders of its own
 * and nobody edits a list somebody else has open: tabs, columns, buttons of a
 * selection, tabs of one camera and first steps are found here.
 *
 *   `<folder>/tab.ts`      exports `tab`      a page of Cameras
 *   `<folder>/columns.tsx` exports `columns`  columns of the list
 *   `<folder>/bar.tsx`     exports `buttons`  what a selection can do
 *   `one/<folder>/tab.tsx` exports `tab`      a page of one camera
 *   `first/<folder>/step.tsx` exports `step`  a line of the first steps
 */

import type { ComponentType } from 'react';
import type { CameraRow } from '@/api/types/cameras/list';
import type { CameraOne } from '@/api/types/cameras/one';
import type { LucideIcon } from '@/design/Icon';
import type { TableColumn } from '@/design/Table';

interface Placed {
  id: string;
  /** Where it stands among the others; tens, so that something fits between. */
  order: number;
  /** A method it needs: without it, it is not there at all. */
  requires?: string;
}

export interface CamerasTab extends Placed {
  label: string;
  /** Under `/cameras/`; empty for the list. */
  path: string;
  load: () => Promise<{ default: ComponentType }>;
}

export interface CameraColumn extends TableColumn<CameraRow>, Pick<Placed, 'order' | 'requires'> {
  /** What an export writes into the cell, with the word for what is not known. */
  text: (row: CameraRow) => string;
}

export interface BarDialogProps {
  rows: readonly CameraRow[];
  onClose: () => void;
}

export interface BarButton extends Placed {
  label: string;
  icon: LucideIcon;
  Dialog: ComponentType<BarDialogProps>;
}

export interface OneTab extends Placed {
  label: string;
  Body: ComponentType<{ one: CameraOne }>;
}

export interface FirstStep extends Placed {
  title: string;
  /** `onAdd` opens the dialog that adds cameras; the page owns it. */
  Body: ComponentType<{ onAdd: () => void }>;
}

function ordered<T extends Pick<Placed, 'order'>>(found: readonly T[]): readonly T[] {
  return [...found].sort((a, b) => a.order - b.order);
}

/** Those the build answers. While nobody knows yet, those that need nothing. */
export function present<T extends Pick<Placed, 'requires'>>(
  parts: readonly T[],
  methods: readonly string[] | undefined,
): T[] {
  return parts.filter((part) => !part.requires || (methods?.includes(part.requires) ?? false));
}

export const TABS = ordered(
  Object.values(import.meta.glob<CamerasTab>('../*/tab.ts', { eager: true, import: 'tab' })),
);
