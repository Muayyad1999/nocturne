/**
 * Keeping a selection by name: as the filter that gave it, or, where it was
 * picked by hand, as a tag, because nothing else would find these again.
 */

import { useState } from 'react';
import type { CameraRow } from '@/api/types/cameras/list';
import { Button } from '@/design/Button';
import { Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { toast } from '@/design/Toast';
import { useSaving } from '../frame/data';
import { ADD } from '../words/add';
import { KEEP, TAG } from '../words/list';
import { keep } from './chosen';

export interface KeepDialogProps {
  /** Those that were picked; empty keeps what is shown. */
  rows: readonly CameraRow[];
  search: URLSearchParams;
  onClose: () => void;
}

export function KeepDialog({ rows, search, onClose }: KeepDialogProps) {
  const [name, setName] = useState('');
  const [error, setError] = useState<string>();
  const { save, saving } = useSaving();

  const run = async () => {
    const wanted = name.trim();
    if (!wanted) {
      setError(KEEP.noName);
      return;
    }
    if (rows.length > 0) {
      const missing = rows.filter((row) => !row.tags.some((tag) => tag.toLowerCase() === wanted.toLowerCase()));
      const saved = await save(
        missing.map((row) => ({ device_id: row.device_id, rev: row.rev, set: { tags: [...row.tags, wanted] } })),
        {
          title: TAG.step(missing.length),
          names: new Map(rows.map((row) => [row.device_id, row.name])),
          onRefused: (refused) => setError(refused.message),
        },
      );
      if (!saved) return;
      keep(wanted, new URLSearchParams({ tag: wanted }).toString());
    } else {
      keep(wanted, search.toString());
    }
    toast.success(KEEP.kept(wanted));
    onClose();
  };

  return (
    <Dialog
      open
      size="sm"
      onClose={onClose}
      title={KEEP.title}
      description={rows.length > 0 ? KEEP.ofSelection(rows.length) : KEEP.ofFilter}
      footer={
        <>
          <Button onClick={onClose}>{ADD.cancel}</Button>
          <Button variant="primary" loading={saving} onClick={() => void run()}>
            {KEEP.run}
          </Button>
        </>
      }
    >
      <form
        onSubmit={(event) => {
          event.preventDefault();
          void run();
        }}
      >
        <Field label={KEEP.name} error={error}>
          <Input
            data-autofocus
            value={name}
            onChange={(event) => {
              setName(event.target.value);
              setError(undefined);
            }}
          />
        </Field>
      </form>
    </Dialog>
  );
}
