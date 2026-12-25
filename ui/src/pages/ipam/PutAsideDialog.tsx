/**
 * "I know about it": a conflict is put aside until a day, with a name and a
 * reason.
 *
 * It does not go away and nothing about it is decided. That is why this is not
 * a button in the row: what somebody reads in three weeks is who said so, and
 * why, so both are asked for while they are known.
 */

import { useEffect, useState } from 'react';
import type { Conflict, DismissConflictParams } from '@/api/types/ipam';
import type { RpcError } from '@/api/errors';
import { Button } from '@/design/Button';
import { Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { RadioGroup } from '@/design/RadioGroup';
import { Textarea } from '@/design/Textarea';
import { useAuthor } from '@/pages/ops/author';
import styles from './Dialogs.module.css';
import { ASIDE_CHOICES } from './put-aside';

export interface PutAsideDialogProps {
  /** The one it is about; null keeps the dialog closed. */
  conflict: Conflict | null;
  saving: boolean;
  error: RpcError | null;
  onClose: () => void;
  onPutAside: (params: DismissConflictParams) => void;
}

const FIRST_CHOICE = ASIDE_CHOICES[0]?.value ?? '';

export function PutAsideDialog({
  conflict,
  saving,
  error,
  onClose,
  onPutAside,
}: PutAsideDialogProps) {
  const [choice, setChoice] = useState(FIRST_CHOICE);
  const [note, setNote] = useState('');
  const [author, setAuthor] = useAuthor();

  const id = conflict?.id ?? null;
  useEffect(() => {
    if (id === null) return;
    setChoice(FIRST_CHOICE);
    setNote('');
  }, [id]);

  const submit = () => {
    if (!conflict) return;
    const days = ASIDE_CHOICES.find((candidate) => candidate.value === choice)?.days ?? null;
    onPutAside({
      id: conflict.id,
      ...(days === null ? {} : { days }),
      ...(note.trim() === '' ? {} : { note: note.trim() }),
      ...(author.trim() === '' ? {} : { by: author.trim() }),
    });
  };

  return (
    <Dialog
      open={conflict !== null}
      onClose={onClose}
      size="md"
      title={`Put ${conflict?.subject ?? 'it'} aside`}
      description="Nobody hears of it until then, and it stays in the list of those put aside. If somebody else turns up on the address, it is back at once."
      footer={
        <>
          <Button variant="secondary" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" loading={saving} onClick={submit}>
            Put it aside
          </Button>
        </>
      }
    >
      <div className={styles.form}>
        {conflict && <p className={styles.note}>{conflict.detail}</p>}
        <Field label="For how long">
          <RadioGroup
            orientation="horizontal"
            options={ASIDE_CHOICES}
            value={choice}
            onChange={setChoice}
          />
        </Field>
        <Field label="Why" hint="Whoever finds it in the list reads this.">
          <Textarea
            rows={2}
            value={note}
            onChange={(event) => setNote(event.target.value)}
            placeholder="Two print servers during the move, until Friday"
          />
        </Field>
        <Field label="Your name">
          <Input value={author} onChange={(event) => setAuthor(event.target.value)} />
        </Field>
        {error && <p className={styles.error}>{error.message}</p>}
      </div>
    </Dialog>
  );
}
