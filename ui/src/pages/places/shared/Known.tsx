/**
 * The four marks of knowledge: an eye for what was read, a pen for what
 * somebody wrote, a chain for what follows from something else, a tilde for
 * what is assumed. The same beside every value of these pages, each with its
 * word, who and when behind it.
 */

import { Eye, Link2, PenLine } from 'lucide-react';
import { create } from 'zustand';
import type { Basis, How } from '@/api/types/places/door';
import { Icon } from '@/design/Icon';
import { Tooltip } from '@/design/Tooltip';
import { apart } from './text';
import { momentOf } from './days';
import styles from './Known.module.css';

export const MARKS = {
  seen: 'read',
  written: 'written',
  follows: 'follows',
  assumed: 'assumed',
} as const;

const HOW: Record<How, string> = {
  typed: '',
  import: 'from a list',
  taken: 'taken over from what was seen',
  test: 'by a port test',
  photo: 'from a photo',
  ticket: 'with a ticket',
  pattern: 'by a pattern',
};

/** One sentence: "Written by Sara, 3 Dec 2026, 14:02". */
export function knownText(basis: Basis): string {
  switch (basis.mark) {
    case 'seen':
      return `Read from ${apart(basis.by)}, ${momentOf(basis.at)}${basis.current ? '' : '. That was the last time it was seen so'}`;
    case 'written': {
      const how = HOW[basis.how];
      const checked = basis.checked ? `. Looked at by ${apart(basis.checked.by)}, ${momentOf(basis.checked.at)}` : '';
      return `Written by ${apart(basis.by)}, ${momentOf(basis.at)}${how ? `, ${how}` : ''}${checked}`;
    }
    case 'follows':
      return `Follows: ${basis.because}`;
    case 'assumed':
      return `Assumed: ${basis.because}`;
  }
}

/** After how long without anybody looking the pen fades; the settings say it. */
export const useFade = create<{ days: number }>(() => ({ days: 365 }));

const DAY_MS = 86_400_000;

/** What was read or looked at so long ago that it may be otherwise by now. */
export function isOld(basis: Basis, days: number, now: number = Date.now()): boolean {
  if (basis.mark === 'seen') return !basis.current;
  if (basis.mark !== 'written') return false;
  return now - Math.max(basis.at, basis.checked?.at ?? 0) > days * DAY_MS;
}

export function Known({ basis }: { basis: Basis }) {
  const { days } = useFade();
  const old = isOld(basis, days);
  const text = `${knownText(basis)}${old && basis.mark === 'written' ? '. Nobody has looked since' : ''}`;
  const icon = basis.mark === 'seen' ? Eye : basis.mark === 'written' ? PenLine : basis.mark === 'follows' ? Link2 : null;
  return (
    <Tooltip content={text} describe={false}>
      <span role="img" aria-label={text} className={styles.mark} data-old={old || undefined}>
        {icon ? <Icon icon={icon} size={12} /> : <span aria-hidden="true">~</span>}
      </span>
    </Tooltip>
  );
}
