import type { OneTab } from '../../frame/registry';
import { ONE } from '../../words/one';
import { About } from './About';

export const tab: OneTab = { id: 'about', label: ONE.about, order: 50, Body: About };
