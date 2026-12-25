/**
 * The strip's own acknowledgement (`docs/dev/spec-local-alerts.md`, "What the
 * screen shows"): the alert, an optional note, Acknowledge and Cancel. It
 * calls the existing, audited `alerts.ack {id, note}`, which stops every
 * screen ringing for the alert. Escape and Cancel acknowledge nothing.
 *
 * Somebody else may answer, or the alert may resolve, while it is open. Then
 * there is nothing left to acknowledge, and doing so would replace the other
 * person's note with this one or with none: the dialog says what happened and
 * offers to close.
 *
 * The Alerts tab's row action acknowledges without a note and lives in a page
 * the shell does not import; this dialog is the strip's.
 */

import { CircleCheck } from 'lucide-react';
import { useState } from 'react';
import { create } from 'zustand';
import { useRpc, useRpcMutation } from '@/api/hooks';
import type { Alert, AlertNoteParams } from '@/api/types/monitor';
import { Button } from '@/design/Button';
import { Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { Icon } from '@/design/Icon';
import { LabPill } from '@/design/StatusPill';
import { Textarea } from '@/design/Textarea';
import { useStrip } from './runtime';
import { SeverityMark } from './SeverityMark';
import styles from './Strip.module.css';

/** The alert the dialog asks about, or null while it is closed. */
export const useAckTarget = create<{ alert: Alert | null }>(() => ({ alert: null }));

/** Opens the dialog for `alert`; nothing is sent until the person answers. */
export function askToAcknowledge(alert: Alert): void {
  useAckTarget.setState({ alert });
}

/** What became of an alert that no longer waits for an answer; `now` while the engine has not said. */
function answeredWords(now: Alert | undefined): string {
  if (now?.state === 'acknowledged') {
    const note = now.ack_note?.trim();
    return `Somebody has just acknowledged this alert${note ? `: “${note}”` : ''}. There is nothing more to do here.`;
  }
  if (now?.state === 'resolved') return 'This alert has just resolved, so there is nothing to acknowledge.';
  return 'This alert has just been acknowledged or has resolved, so there is nothing to acknowledge.';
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
  const firing = useStrip((state) => alert !== null && state.firing.has(alert.id));
  // This dialog's own answer reaches the screen as an event before the call returns.
  const answered = alert !== null && !firing && !ack.isPending && !ack.isSuccess;
  const now = useRpc<Alert>('alerts.get', { id: alert?.id }, { enabled: answered });

  const close = () => {
    useAckTarget.setState({ alert: null });
    setNote('');
    ack.reset();
  };

  const acknowledge = () => {
    if (!alert || answered) return;
    const text = note.trim();
    ack.mutate(text ? { id: alert.id, note: text } : { id: alert.id }, { onSuccess: close });
  };

  return (
    <Dialog
      open={alert !== null}
      onClose={close}
      size="sm"
      title={answered ? 'Already answered' : 'Acknowledge this alert?'}
      description={
        answered
          ? undefined
          : 'Every screen stops ringing for it, and everybody can see that somebody has it. It stays open until it resolves.'
      }
      footer={
        answered ? (
          <Button variant="primary" onClick={close}>
            Close
          </Button>
        ) : (
          <>
            <Button onClick={close}>Cancel</Button>
            <Button variant="primary" loading={ack.isPending} onClick={acknowledge}>
              Acknowledge
            </Button>
          </>
        )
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
          {answered ? (
            <p className={styles.ackAnswered} role="status">
              <Icon icon={CircleCheck} size={16} />
              {answeredWords(now.data)}
            </p>
          ) : (
            <Field label="Note" hint="Optional. Kept with the alert and in the audit trail.">
              <Textarea data-autofocus value={note} rows={3} onChange={(event) => setNote(event.target.value)} />
            </Field>
          )}
          {ack.error && !answered && (
            <p className={styles.ackError} role="alert">
              {ack.error.message}
            </p>
          )}
        </div>
      )}
    </Dialog>
  );
}
