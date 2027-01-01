import type { PlacesPage } from '../pages';

export const page: PlacesPage = {
  path: 'review',
  load: async () => ({ default: (await import('./ReviewPage')).ReviewPage }),
  tab: { label: 'Review', order: 50 },
  requires: 'review.list',
};
