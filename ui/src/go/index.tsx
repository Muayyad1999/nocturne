/**
 * `/go/…`: Nocturne in one hand, before a cabinet. No rail, no hover, nothing
 * to drag; the same engine, the same records, the same Undo.
 */

import { lazy, Suspense, type ComponentType } from 'react';
import { Navigate, useParams } from 'react-router';
import { PageFallback } from '@/app/PageFallback';
import { Questions } from '@/pages/places/door/Questions';
import { useGoDocument } from './frame/GoFrame';
import { GO_PAGES } from './pages';

const BODIES: ReadonlyMap<string, ComponentType> = new Map(GO_PAGES.map((page) => [page.path, lazy(page.load)]));

export default function GoScreen() {
  const { '*': rest = '' } = useParams();
  const Body = BODIES.get(rest.split('/')[0] ?? '');
  useGoDocument();
  if (!Body) return <Navigate to="/go/find" replace />;
  return (
    <>
      <Suspense fallback={<PageFallback />}>
        <Body />
      </Suspense>
      <Questions />
    </>
  );
}
