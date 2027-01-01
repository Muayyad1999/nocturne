/**
 * Cameras. `/cameras` is the list, `/cameras/c/:id` one camera,
 * `/cameras/first` the first steps; further tabs come with their folders.
 */

import { Cctv } from 'lucide-react';
import { lazy, Suspense } from 'react';
import { Route, Routes } from 'react-router';
import { useRpc } from '@/api/hooks';
import { Page } from '@/app/Page';
import { PageFallback } from '@/app/PageFallback';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Frame } from './frame/Frame';
import { present, TABS } from './frame/registry';
import { LIST } from './words/list';

const One = lazy(() => import('./one'));
const First = lazy(() => import('./first'));
const SCREENS = new Map(TABS.map((tab) => [tab.id, lazy(tab.load)]));

export default function CamerasPage() {
  const methods = useRpc<string[]>('app.methods');
  if (methods.isPending) return <PageFallback />;
  if (methods.isError) {
    return (
      <Page>
        <ErrorState title={LIST.loadFailed} error={methods.error} onRetry={() => void methods.refetch()} />
      </Page>
    );
  }
  if (!methods.data.includes('cameras.list')) {
    return (
      <Page>
        <EmptyState icon={Cctv} title={LIST.absent} description={LIST.absentWhy} />
      </Page>
    );
  }
  const tabs = present(TABS, methods.data);
  return (
    <Suspense fallback={<PageFallback />}>
      <Routes>
        {tabs.map((tab) => {
          const Screen = SCREENS.get(tab.id);
          const element = Screen && (
            <Frame tabs={tabs} current={tab.id}>
              <Screen />
            </Frame>
          );
          return tab.path === '' ? (
            <Route key={tab.id} index element={element} />
          ) : (
            <Route key={tab.id} path={`${tab.path}/*`} element={element} />
          );
        })}
        <Route path="c/:id/:tab?" element={<One />} />
        <Route path="first" element={<First />} />
        <Route path="*" element={<NoSuchPage />} />
      </Routes>
    </Suspense>
  );
}

const NoSuchPage = lazy(() => import('@/pages/not-found'));
