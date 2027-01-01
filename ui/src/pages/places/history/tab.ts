import type { PlaceTab } from '../place/tabs';

export const tab: PlaceTab = {
  id: 'history',
  label: 'History',
  order: 90,
  load: async () => ({ default: (await import('./PlaceHistory')).PlaceHistory }),
};
