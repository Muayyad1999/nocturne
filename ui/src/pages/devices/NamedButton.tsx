/**
 * A button that says the name of a login or of a device. Such a name is as
 * long as somebody made it, and a button does not wrap: what does not fit is
 * cut at the end instead of pushing the form out of its frame. The button is
 * still called by the whole name, for whoever has the screen read out.
 */

import { Button, type ButtonProps } from '@/design/Button';
import { cx } from '@/lib/cx';
import styles from './NamedButton.module.css';

export function NamedButton({ className, children, ...rest }: ButtonProps) {
  return (
    <Button {...rest} className={cx(styles.button, className)}>
      <span className={styles.label}>{children}</span>
    </Button>
  );
}
