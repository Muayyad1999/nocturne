import type { PlaceTab } from '../place/tabs';

export const tab: PlaceTab = {
  id: 'things',
  label: 'Things',
  order: 20,
  load: async () => ({ default: (await import('./Things')).Things }),
  count: (placed) => placed.row.devices,
};
