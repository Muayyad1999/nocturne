/**
 * A copied node beside the device it was made from, opened from the
 * inspector: what it took, what it does not have, and the three tables.
 */

import type { LabView } from '@/api/types/lab';
import { Drawer } from '@/design/Drawer';
import { TimeAgo } from '@/design/TimeAgo';
import { Comparison } from './Comparison';
import styles from './CompareDrawer.module.css';
import { linesWords } from './twin';

export interface CompareDrawerProps {
  open: boolean;
  onClose: () => void;
  lab: LabView;
  node: string | null;
}

export function CompareDrawer({ open, onClose, lab, node }: CompareDrawerProps) {
  const copy = node === null ? undefined : lab.copies[node];
  if (!open || node === null || !copy) return null;

  return (
    <Drawer
      open
      onClose={onClose}
      size="lg"
      title={`${node} beside ${copy.device}`}
      description="What each of the two showed when it was last read."
    >
      <p className={styles.taken}>
        The copy was made <TimeAgo at={copy.made_at} />. It took {linesWords(copy)} of the configuration
        {copy.missing.length === 0 ? '.' : ', and does not have:'}
      </p>
      {copy.missing.length > 0 && (
        <ul className={styles.missing}>
          {copy.missing.map((line) => (
            <li key={line}>{line}</li>
          ))}
        </ul>
      )}
      <Comparison labId={lab.id} node={node} />
    </Drawer>
  );
}
