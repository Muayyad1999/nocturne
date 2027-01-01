import type { CamerasTab } from '../frame/registry';
import { LIST } from '../words/list';

export const tab: CamerasTab = {
  id: 'list',
  label: LIST.tab,
  path: '',
  order: 20,
  requires: 'cameras.list',
  load: () => import('./index'),
};
