/** A box for what has to be read first: the tone is in the edge, the icon and the words, never in the colour alone. */

import { Info, TriangleAlert } from 'lucide-react';
import type { ReactNode } from 'react';
import styles from './radio.module.css';

export interface NoticeProps {
  tone: 'idle' | 'warn' | 'crit';
  children: ReactNode;
  testId?: string;
}

export function Notice({ tone, children, testId }: NoticeProps) {
  return (
    <div className={styles.notice} data-tone={tone} data-testid={testId}>
      {tone === 'idle' ? <Info size={14} aria-hidden /> : <TriangleAlert size={14} aria-hidden />}
      <div className={styles.noticeText}>{children}</div>
    </div>
  );
}
