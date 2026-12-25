/**
 * The strip's own acknowledgement (`docs/dev/spec-local-alerts.md`, "What the
 * screen shows"): the alert, an optional note, Acknowledge and Cancel. It
 * calls the existing, audited `alerts.ack {id, note}`, which stops every
 * screen ringing for the alert. Escape and Cancel acknowledge nothing.
 *
 * The Alerts tab's row action acknowledges without a note and lives in a page
 * the shell does not import; this dialog is the strip's.
 */

import { useState } from 'react';
import { create } from 'zustand';
import { useRpcMutation } from '@/api/hooks';
import type { Alert, AlertNoteParams } from '@/api/types/monitor';
import { Button } from '@/design/Button';
import { Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { LabPill } from '@/design/StatusPill';
import { Textarea } from '@/design/Textarea';
import { SeverityMark } from './SeverityMark';
import styles from './Strip.module.css';

/** The alert the dialog asks about, or null while it is closed. */
export const useAckTarget = create<{ alert: Alert | null }>(() => ({ alert: null }));

/** Opens the dialog for `alert`; nothing is sent until the person answers. */
export function askToAcknowledge(alert: Alert): void {
  useAckTarget.setState({ alert });
}

export function AckDialog() {
  const alert = useAckTarget((state) => state.alert);
  const [note, setNote] = useState('');
  const ack = useRpcMutation<Alert, AlertNoteParams>('alerts.ack', {
    invalidates: ['alerts.'],
    successToast: 'Acknowledged',
    // A refusal is shown in the dialog, beside what it is about.
    errorToast: false,
  });

  const close = () => {
    useAckTarget.setState({ alert: null });
    setNote('');
    ack.reset();
  };

  const acknowledge = () => {
    if (!alert) return;
    const text = note.trim();
    ack.mutate(text ? { id: alert.id, note: text } : { id: alert.id }, { onSuccess: close });
  };

  return (
    <Dialog
      open={alert !== null}
      onClose={close}
      size="sm"
      title="Acknowledge this alert?"
      description="Every screen stops ringing for it, and everybody can see that somebody has it. It stays open until it resolves."
      footer={
        <>
          <Button onClick={close}>Cancel</Button>
          <Button variant="primary" loading={ack.isPending} onClick={acknowledge}>
            Acknowledge
          </Button>
        </>
      }
    >
      {alert && (
        <div className={styles.ackBody}>
          <p className={styles.ackAlert}>
            <SeverityMark severity={alert.severity} />
            <span className={styles.ackTitle}>{alert.title}</span>
            {alert.device && <span className={styles.ackDevice}>{alert.device}</span>}
            {alert.lab && <LabPill />}
          </p>
          <Field label="Note" hint="Optional. Kept with the alert and in the audit trail.">
            <Textarea data-autofocus value={note} rows={3} onChange={(event) => setNote(event.target.value)} />
          </Field>
          {ack.error && (
            <p className={styles.ackError} role="alert">
              {ack.error.message}
            </p>
          )}
        </div>
      )}
    </Dialog>
  );
}
