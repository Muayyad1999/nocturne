import { Search } from 'lucide-react';
import type { GoPage } from '../pages';

export const page: GoPage = {
  path: 'find',
  load: () => import('./Find'),
  bar: { label: 'Find', icon: Search, order: 20 },
};
