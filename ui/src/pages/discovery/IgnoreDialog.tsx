/**
 * Putting addresses on the ignore list, with a note for whoever wonders later.
 *
 * Ignoring is not deleting and sends nothing anywhere: the address is simply
 * never offered as new again, by this scan or any later one, until someone
 * takes it off the list. The dialog says exactly that, and which addresses.
 */

import { Ban } from 'lucide-react';
import { useEffect, useState } from 'react';
import { Button } from '@/design/Button';
import { Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { plural } from '@/lib/format';
import { useIgnore } from './data';
import { wasRefused } from './requests';
import styles from './Dialogs.module.css';

export interface IgnoreDialogProps {
  open: boolean;
  addresses: readonly string[];
  onClose: () => void;
  onIgnored: (addresses: string[]) => void;
}

/** How many addresses the dialog lists before it says how many more there are. */
const SHOWN = 12;

export function IgnoreDialog({ open, addresses, onClose, onIgnored }: IgnoreDialogProps) {
  const [note, setNote] = useState('');
  const ignore = useIgnore();
  const key = addresses.join(',');
  useEffect(() => {
    setNote('');
    ignore.reset();
  }, [key]);

  const run = () => {
    if (addresses.length === 0) return;
    const trimmed = note.trim();
    ignore.mutate(
      { addresses: [...addresses], ...(trimmed ? { note: trimmed } : {}) },
      { onSuccess: (result) => onIgnored(result.ignored) },
    );
  };

  const shown = addresses.slice(0, SHOWN);
  const more = addresses.length - shown.length;

  return (
    <Dialog
      open={open}
      onClose={onClose}
      size="sm"
      title={`Ignore ${plural(addresses.length, 'address', 'addresses')}?`}
      description="No scan will offer them as new again, now or later. Nothing is sent to them, and you can stop ignoring them from the Ignore list."
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" icon={Ban} loading={ignore.isPending} onClick={run}>
            {`Ignore ${plural(addresses.length, 'address', 'addresses')}`}
          </Button>
        </>
      }
    >
      <div className={styles.form}>
        <ul className={styles.addresses} aria-label="Addresses to ignore">
          {shown.map((address) => (
            <li key={address} className={styles.mono}>
              {address}
            </li>
          ))}
          {more > 0 && <li className={styles.quiet}>and {plural(more, 'more address', 'more addresses')}</li>}
        </ul>
        <Field label="Note" hint="Optional: why, for whoever reads the list later.">
          <Input
            value={note}
            maxLength={500}
            placeholder="A printer; not ours to manage"
            onChange={(event) => setNote(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'Enter') {
                event.preventDefault();
                run();
              }
            }}
          />
        </Field>
        {ignore.error && (
          <p className={styles.error} role="alert">
            {wasRefused(ignore.error)
              ? `Nothing was ignored: ${ignore.error.message}`
              : `${ignore.error.message} No answer says whether they are ignored; the Ignore list shows whether they are.`}
          </p>
        )}
      </div>
    </Dialog>
  );
}
