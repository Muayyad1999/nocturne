/**
 * Point-to-point radio links: Monitoring → Radio links, and one link's page
 * (`?link=<id>`). Everything here comes from `nocturne-radio`
 * (`docs/dev/spec-radio.md`), which this build may not have.
 */

import { RadioTower } from 'lucide-react';
import { useHasMethod } from '@/api/hooks';
import { EmptyState } from '@/design/EmptyState';
import { Skeleton } from '@/design/Skeleton';
import { LinksTab } from './LinksTab';

export { useLinkName } from './data';
export { RadioLinkPage } from './LinkPage';

export function RadioTab() {
  const installed = useHasMethod('radio.status');
  if (installed === undefined) return <Skeleton shape="block" height={320} />;
  if (!installed) {
    return (
      <EmptyState
        icon={RadioTower}
        title="Radio links are not in this build"
        description="This copy of Nocturne was assembled without them. The radios themselves are still in Devices, with everything else that is read from them."
      />
    );
  }
  return <LinksTab />;
}
