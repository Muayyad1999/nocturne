import type { GoPage } from '../pages';

export const page: GoPage = { path: 'p', load: () => import('./GoPlace'), requires: 'places.get' };
