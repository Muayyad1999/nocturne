import type { PlaceTab } from '../place/tabs';

export const tab: PlaceTab = {
  id: 'about',
  label: 'About',
  order: 100,
  load: async () => ({ default: (await import('./About')).About }),
};
