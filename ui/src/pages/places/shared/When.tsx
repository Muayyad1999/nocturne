import { Tooltip } from '@/design/Tooltip';
import { formatTimestamp } from '@/lib/time';
import { dayOf, lately, momentOf } from './days';

/** A moment in words, with the exact one behind it. */
export function When({ at, how = 'moment' }: { at: number; how?: 'moment' | 'day' | 'lately' }) {
  const text = how === 'day' ? dayOf(at) : how === 'lately' ? lately(at) : momentOf(at);
  return (
    <Tooltip content={formatTimestamp(at)} describe={false}>
      <time dateTime={new Date(at).toISOString()}>{text}</time>
    </Tooltip>
  );
}
