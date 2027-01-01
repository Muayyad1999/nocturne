/** The way to a pasted list from any page of Places; nothing where this build cannot read one. */

import { ClipboardPaste } from 'lucide-react';
import { useNavigate } from 'react-router';
import { useHasMethod } from '@/api/hooks';
import type { Ref } from '@/api/types/places/door';
import { Button } from '@/design/Button';
import { useWaiting } from './Waiting';
import { waitingText } from './words';
import styles from './paste.module.css';

export const pastePath = (into?: Ref) => `/places/paste${into ? `?in=${encodeURIComponent(into)}` : ''}`;

export function PasteButton({ into, size }: { into?: Ref; size?: 'sm' | 'md' }) {
  const navigate = useNavigate();
  const canRead = useHasMethod('places.read') === true;
  if (!canRead) return null;
  return (
    <Button size={size ?? 'sm'} icon={ClipboardPaste} onClick={() => void navigate(pastePath(into))}>
      Paste a list
    </Button>
  );
}

/** "Your list of 14:05, 4 rows wait for an answer" [Go on], for whoever left one behind. */
export function ListThatWaits() {
  const navigate = useNavigate();
  const { lists } = useWaiting();
  const [first] = lists;
  if (!first) return null;
  return (
    <div className={styles.notice} role="status">
      <span>
        {waitingText(first)}
        {lists.length > 1 ? `, and ${lists.length - 1} more` : ''}
      </span>
      <Button
        size="sm"
        onClick={() => void navigate(lists.length > 1 ? '/places/paste' : `/places/paste?list=${encodeURIComponent(first.id)}`)}
      >
        Go on
      </Button>
    </div>
  );
}
