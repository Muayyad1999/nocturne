/**
 * For how long it is kept who had an address.
 *
 * Two numbers, and it stands where somebody has just read that an answer is
 * not kept. What is struck off already does not come back, and the form says
 * so before somebody raises a number to get at last month.
 */

import { useEffect, useState } from 'react';
import { Button } from '@/design/Button';
import { Dialog } from '@/design/Dialog';
import { ErrorState } from '@/design/ErrorState';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Skeleton } from '@/design/Skeleton';
import { useIpamSettings, useSaveIpamSettings } from './data';
import styles from './Dialogs.module.css';

/** Ten years: longer than anybody asks, and short enough to be no slip. */
const MOST = 3650;

export interface KeepDialogProps {
  open: boolean;
  onClose: () => void;
}

export function KeepDialog({ open, onClose }: KeepDialogProps) {
  const settings = useIpamSettings(open);
  const save = useSaveIpamSettings();
  const [everybody, setEverybody] = useState<string | null>(null);
  const [changing, setChanging] = useState<string | null>(null);
  useEffect(() => {
    if (open) return;
    setEverybody(null);
    setChanging(null);
  }, [open]);

  const all = everybody ?? String(settings.data?.keep_holders_days ?? '');
  const some = changing ?? String(settings.data?.keep_private_days ?? '');
  const wrong = (text: string) => {
    const days = Number(text);
    return text.trim() !== '' && Number.isInteger(days) && days >= 1 && days <= MOST
      ? undefined
      : `A number of days from 1 to ${MOST}.`;
  };
  const ready =
    settings.data !== undefined && wrong(all) === undefined && wrong(some) === undefined;

  const submit = () => {
    save.mutate(
      {
        section: 'ipam',
        value: { keep_holders_days: Number(all), keep_private_days: Number(some) },
      },
      { onSuccess: onClose },
    );
  };

  return (
    <Dialog
      open={open}
      onClose={onClose}
      size="md"
      title="How long it is kept who had an address"
      description="For every address of the network. Who is struck off already does not come back."
      footer={
        <>
          <Button variant="secondary" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" loading={save.isPending} disabled={!ready} onClick={submit}>
            Save
          </Button>
        </>
      }
    >
      {settings.isError ? (
        <ErrorState
          title="The settings could not be read"
          error={settings.error}
          onRetry={() => void settings.refetch()}
          size="compact"
        />
      ) : settings.data === undefined ? (
        <Skeleton shape="block" height={96} />
      ) : (
        <div className={styles.form}>
          <Field label="Everybody, in days" error={wrong(all)}>
            <Input
              mono
              type="number"
              min={1}
              max={MOST}
              value={all}
              onChange={(event) => setEverybody(event.target.value)}
            />
          </Field>
          <Field
            label="Made-up MACs that were there for less than a day, in days"
            hint="Phones make up a new one as they please, and a guest network has thousands of them a day."
            error={wrong(some)}
          >
            <Input
              mono
              type="number"
              min={1}
              max={MOST}
              value={some}
              onChange={(event) => setChanging(event.target.value)}
            />
          </Field>
          {save.error && <p className={styles.error}>{save.error.message}</p>}
        </div>
      )}
    </Dialog>
  );
}
