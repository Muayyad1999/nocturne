import type { PlaceTab } from '../place/tabs';

export const tab: PlaceTab = {
  id: 'now',
  label: 'Now',
  order: 10,
  load: async () => ({ default: (await import('./Now')).Now }),
};
