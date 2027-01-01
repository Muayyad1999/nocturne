/** The tab *History* of a place: what was done to it, and in it. */

import type { PlaceTabProps } from '../place/tabs';
import { Steps } from './Steps';

export function PlaceHistory({ placed, places }: PlaceTabProps) {
  return <Steps placed={placed} places={places} />;
}
