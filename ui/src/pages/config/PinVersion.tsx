/**
 * Keeping a version, and why.
 *
 * A pinned version is never deleted, so a list fills with pins, and a pin that
 * says nothing is one nobody dares to take off. The one line asked for here is
 * shown beside the version and stands in the audit trail.
 */

import { useState, type FormEvent } from 'react';
import type { ConfigVersion } from '@/api/types/config';
import { Button } from '@/design/Button';
import { Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { usePin } from './data';

/** One line beside a version, not a document. */
const LONGEST = 200;

export function PinVersion({ version, onClose }: { version: ConfigVersion; onClose: () => void }) {
  const [why, setWhy] = useState('');
  const pin = usePin();
  const reason = why.trim();

  const onSubmit = (event: FormEvent) => {
    event.preventDefault();
    if (reason === '' || pin.isPending) return;
    // Left open when it is refused: the words are not to be typed twice.
    pin.mutate({ version_id: version.id, reason }, { onSuccess: onClose });
  };

  return (
    <Dialog
      open
      onClose={onClose}
      dismissible={!pin.isPending}
      size="sm"
      title={`Pin version ${version.number}`}
      description="A pinned version stays, however old it gets and whoever tidies up."
      footer={
        <>
          <Button onClick={onClose} disabled={pin.isPending}>
            Cancel
          </Button>
          <Button variant="primary" type="submit" form="pin-version" loading={pin.isPending} disabled={reason === ''}>
            Pin it
          </Button>
        </>
      }
    >
      <form id="pin-version" onSubmit={onSubmit}>
        <Field label="Why it is kept" hint="Shown beside the version, for whoever wonders later.">
          <Input
            data-autofocus
            value={why}
            onChange={(event) => setWhy(event.target.value)}
            maxLength={LONGEST}
            placeholder="Before the core swap"
          />
        </Field>
      </form>
    </Dialog>
  );
}
