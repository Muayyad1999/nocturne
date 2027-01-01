/**
 * Places: which building, floor and closet everything is in.
 *
 * The address is `places/…`. Its first part names a page (`pages.ts`); the
 * tree with one place beside it is everything else.
 */

import { lazy, Suspense, useEffect, type ComponentType } from 'react';
import { useParams } from 'react-router';
import { useNavBadge } from '@/app/navBadges';
import { PageFallback } from '@/app/PageFallback';
import { Browse } from './browse/Browse';
import { Questions } from './door/Questions';
import { useDoor } from './door/useDoor';
import { Letters } from './keys/Letters';
import { PAGES } from './pages';
import { PlaceQuestions } from './place/PlaceQuestions';
import { useReviewCount } from './review/useReviewCount';
import { useFade } from './shared/Known';
import { useSettings } from './shared/useSettings';

const BODIES: ReadonlyMap<string, ComponentType> = new Map(PAGES.map((page) => [page.path, lazy(page.load)]));

export default function PlacesScreen() {
  const { '*': rest = '' } = useParams();
  const parts = rest.split('/').filter((part) => part !== '');
  const Body = BODIES.get(parts[0] ?? '');
  const door = useDoor();
  const settings = useSettings();
  useEffect(() => {
    if (settings) useFade.setState({ days: settings.fade_after_days });
  }, [settings]);
  const findings = useReviewCount() ?? 0;
  useNavBadge('places', findings > 0 ? { count: findings, label: 'findings to review' } : null);
  return (
    <>
      {Body ? (
        <Suspense fallback={<PageFallback />}>
          <Body />
        </Suspense>
      ) : (
        <Browse parts={parts} />
      )}
      <Letters door={door} />
      <PlaceQuestions />
      <Questions />
    </>
  );
}
