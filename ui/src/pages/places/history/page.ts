import type { PlacesPage } from '../pages';

export const page: PlacesPage = {
  path: 'history',
  load: async () => ({ default: (await import('./HistoryPage')).HistoryPage }),
  tab: { label: 'History', order: 90 },
};
