import { Copy as CopyIcon } from 'lucide-react';
import { Icon } from '@/design/Icon';
import { toast } from '@/design/Toast';
import { copyText } from '@/lib/clipboard';
import { cx } from '@/lib/cx';
import { LIST } from '../words/list';
import styles from './frame.module.css';

/** Copies and says so. */
export async function copyAndSay(what: string, value: string): Promise<void> {
  if (await copyText(value)) toast.success(LIST.copied(what));
  else toast.error(LIST.notCopied);
}

export interface CopyProps {
  /** What it is, for the message and for a screen reader. */
  what: string;
  value: string;
  /** Text a person reads and no figure: in the font of the page. */
  prose?: boolean;
  className?: string;
}

/** A value that is copied by one click on it. */
export function Copy({ what, value, prose = false, className }: CopyProps) {
  return (
    <button
      type="button"
      className={cx(styles.copy, !prose && 'mono', className)}
      aria-label={LIST.copy(what, value)}
      title={value}
      onClick={() => void copyAndSay(what, value)}
      // A double click opens the row; two quick copies are not that.
      onDoubleClick={(event) => event.stopPropagation()}
    >
      <span className={styles.copyText}>{value}</span>
      <Icon icon={CopyIcon} size={12} className={styles.copyIcon} />
    </button>
  );
}
