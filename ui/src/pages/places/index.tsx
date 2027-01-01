/**
 * Places: which building, floor and closet everything is in.
 *
 * The address is `places/…`. Its first part names a page (`pages.ts`); the
 * tree with one place beside it is everything else.
 */

import { lazy, Suspense, type ComponentType } from 'react';
import { useParams } from 'react-router';
import { PageFallback } from '@/app/PageFallback';
import { Browse } from './browse/Browse';
import { Questions } from './door/Questions';
import { useDoor } from './door/useDoor';
import { Letters } from './keys/Letters';
import { PAGES } from './pages';
import { PlaceQuestions } from './place/PlaceQuestions';

const BODIES: ReadonlyMap<string, ComponentType> = new Map(PAGES.map((page) => [page.path, lazy(page.load)]));

export default function PlacesScreen() {
  const { '*': rest = '' } = useParams();
  const parts = rest.split('/').filter((part) => part !== '');
  const Body = BODIES.get(parts[0] ?? '');
  const door = useDoor();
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
