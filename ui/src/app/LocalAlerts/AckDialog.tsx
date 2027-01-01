/**
 * The strip's own acknowledgement (`docs/dev/spec-local-alerts.md`, "What the
 * screen shows"): the alert, an optional note, Acknowledge and Cancel. It
 * calls the existing, audited `alerts.ack {id, note}`, which stops every
 * screen ringing for the alert. Escape and Cancel acknowledge nothing.
 *
 * Somebody else may answer, or the alert may resolve, while it is open. Then
 * there is nothing left to acknowledge, and doing so would replace the other
 * person's note with this one or with none: the dialog says what happened and
 * offers to close. It says the same, with who it was, when the engine refuses
 * the answer because another came first (`conflict`).
 *
 * The Alerts tab's row action acknowledges without a note and lives in a page
 * the shell does not import; this dialog is the strip's.
 */

import { useQueryClient } from '@tanstack/react-query';
import { CircleCheck } from 'lucide-react';
import { useId, useLayoutEffect, useRef, useState } from 'react';
import { create } from 'zustand';
import type { RpcError } from '@/api/client';
import { failedTitle } from '@/api/errors';
import { invalidateMethods, useRpc, useRpcMutation } from '@/api/hooks';
import type { Alert, AlertNoteParams } from '@/api/types/monitor';
import { Button } from '@/design/Button';
import { Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { Icon } from '@/design/Icon';
import { LabPill } from '@/design/StatusPill';
import { Textarea } from '@/design/Textarea';
import { toast } from '@/design/Toast';
import { formatDate, formatTime } from '@/lib/time';
import { useStrip, type Runtime } from './runtime';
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

/** "at 14:30", with its day when that is not today. */
function atWords(at: number): string {
  const day = formatDate(at);
  return `at ${formatTime(at).slice(0, 5)}${day === formatDate(Date.now()) ? '' : ` on ${day}`}`;
}

/**
 * What the engine's refusal says of the answer that came first, or null for
 * any other error. Its `details` are `{by, at, note}`; who it was and what
 * they wrote can be missing, and a refusal that does not say when is none.
 */
function firstAnswer(error: RpcError | null): string | null {
  if (error?.code !== 'conflict') return null;
  const { by, at, note } = (error.details ?? {}) as { by?: unknown; at?: unknown; note?: unknown };
  if (typeof at !== 'number') return null;
  const text = (value: unknown) => (typeof value === 'string' ? value.trim() : '');
  const said = text(note);
  return `${text(by) || 'Somebody'} acknowledged this alert ${atWords(at)}${said ? `: “${said}”` : ''}. Theirs stands, and yours was not recorded.`;
}

export function AckDialog({ runtime }: { runtime: Pick<Runtime, 'acknowledged' | 'readAgain'> }) {
  const queryClient = useQueryClient();
  const alert = useAckTarget((state) => state.alert);
  const [note, setNote] = useState('');
  const ack = useRpcMutation<Alert, AlertNoteParams>('alerts.ack', {
    successToast: 'Acknowledged',
    // A refusal is shown in the dialog, beside what it is about.
    errorToast: false,
  });
  const firing = useStrip((state) => alert !== null && state.firing.has(alert.id));
  const first = firstAnswer(ack.error);
  // This dialog's own answer reaches the screen as an event before the call returns.
  const answered = alert !== null && !ack.isPending && (!firing || first !== null);
  const now = useRpc<Alert>('alerts.get', { id: alert?.id }, { enabled: answered && first === null });
  const alertId = useId();
  const outcome = useRef<HTMLParagraphElement>(null);

  // The note's field goes, and with it the focus: what is typed next must not
  // land on the page below, nor on a button that has just appeared.
  useLayoutEffect(() => {
    if (answered) outcome.current?.focus();
  }, [answered]);

  const close = () => {
    useAckTarget.setState({ alert: null });
    setNote('');
    ack.reset();
  };

  const acknowledge = () => {
    if (!alert) return;
    const { id, title } = alert;
    const text = note.trim();
    // Not `mutate`'s own callbacks: they are not called once the dialog has
    // been closed, and the screen has to be told all the same. Nor after the
    // lists have been read again, which can take a while.
    ack.mutateAsync(text ? { id, note: text } : { id }).then(
      () => {
        runtime.acknowledged(id);
        if (useAckTarget.getState().alert?.id === id) close();
        void invalidateMethods(queryClient, ['alerts.']);
      },
      (error: RpcError) => {
        // It is not firing any more, and this screen has not heard of it.
        if (error.code === 'conflict') {
          runtime.readAgain();
          return;
        }
        // Closed meanwhile, the dialog has nowhere to say it, and whoever pressed
        // Acknowledge would go on believing that everybody knows they have it.
        if (useAckTarget.getState().alert?.id !== id) toast.error(failedTitle(`Not acknowledged: ${title}`, error), { description: error.message });
      },
    );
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
          <p className={styles.ackAlert} id={alertId}>
            <SeverityMark severity={alert.severity} />
            <span className={styles.ackTitle} dir="auto">
              {alert.title}
            </span>
            {alert.device && (
              <span className={styles.ackDevice} dir="auto">
                {alert.device}
              </span>
            )}
            {alert.lab && <LabPill />}
          </p>
          {answered ? (
            <p ref={outcome} className={styles.ackAnswered} role="status" tabIndex={-1}>
              <Icon icon={CircleCheck} size={16} />
              <span>{first ?? answeredWords(now.data)}</span>
            </p>
          ) : (
            <Field label="Note" hint="Optional. Kept with the alert and in the audit trail.">
              {/* The focus starts here, so this is where a screen reader hears which alert it is. */}
              <Textarea data-autofocus aria-describedby={alertId} value={note} rows={3} onChange={(event) => setNote(event.target.value)} />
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
