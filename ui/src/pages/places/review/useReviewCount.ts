/** How many findings wait in Review; nothing while this build cannot say. */

import { useHasMethod, useRpc } from '@/api/hooks';
import type { ReviewSummary } from '@/api/types/places/review';

export function useReviewCount(): number | undefined {
  const isThere = useHasMethod('review.summary') === true;
  const summary = useRpc<ReviewSummary>('review.summary', {}, {
    enabled: isThere,
    invalidateOn: ['review.changed', 'places.changed'],
  });
  return summary.data?.findings;
}
