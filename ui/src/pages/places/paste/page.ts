import { ClipboardPaste } from 'lucide-react';
import type { PlacesPage } from '../pages';

export const page: PlacesPage = {
  path: 'paste',
  load: async () => ({ default: (await import('./PastePage')).PastePage }),
  requires: 'places.read',
  start: {
    label: 'Paste a list',
    hint: 'The spreadsheet you have: switches, cameras, buildings, cables. You see what becomes of every row before anything is written; a minute or two.',
    icon: ClipboardPaste,
    order: 2,
  },
};
