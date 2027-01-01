/**
 * The parts of the list and of one camera (see `registry.ts`). Apart from it,
 * because the parts themselves use what the registry declares.
 */

import type { BarButton, CameraColumn, FirstStep, OneTab } from './registry';

const byOrder = (a: { order: number }, b: { order: number }) => a.order - b.order;

export const COLUMNS: readonly CameraColumn[] = Object.values(
  import.meta.glob<CameraColumn[]>('../*/columns.tsx', { eager: true, import: 'columns' }),
)
  .flat()
  .sort(byOrder);

export const BAR: readonly BarButton[] = Object.values(
  import.meta.glob<BarButton[]>('../*/bar.tsx', { eager: true, import: 'buttons' }),
)
  .flat()
  .sort(byOrder);

export const ONE_TABS: readonly OneTab[] = Object.values(
  import.meta.glob<OneTab>('../one/*/tab.tsx', { eager: true, import: 'tab' }),
).sort(byOrder);

export const STEPS: readonly FirstStep[] = Object.values(
  import.meta.glob<FirstStep>('../first/*/step.tsx', { eager: true, import: 'step' }),
).sort(byOrder);
