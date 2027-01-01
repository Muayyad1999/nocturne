import { ListChecks } from 'lucide-react';
import type { PlacesPage } from '../pages';

export const page: PlacesPage = {
  path: 'set',
  load: async () => ({ default: (await import('./SetBuildings')).SetBuildings }),
  start: {
    label: 'Set buildings',
    hint: 'One row a switch: type a building, press Enter, and the next row is offered the same one. Forty switches take about a minute.',
    icon: ListChecks,
    order: 1,
  },
};
