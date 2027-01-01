/** `/places/history`: everything that was written, by everybody. */

import { usePageHeader } from '@/app/Header';
import { Page } from '@/app/Page';
import { SectionNav } from '../SectionNav';
import { usePlaces } from '../shared/usePlaces';
import { Steps } from './Steps';

export function HistoryPage() {
  const { places } = usePlaces();
  usePageHeader({ title: 'History', breadcrumbs: [{ label: 'Places', to: '/places' }] });
  return (
    <>
      <SectionNav />
      <Page>
        <Steps places={places} />
      </Page>
    </>
  );
}
