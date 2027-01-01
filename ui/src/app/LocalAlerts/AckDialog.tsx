/**
 * The strip's own acknowledgement (`docs/dev/spec-local-alerts.md`, "What the
 * screen shows"): the alert, an optional note, who is writing it, Acknowledge
 * and Cancel. It calls the existing, audited `alerts.ack`, which stops every
 * screen ringing for the alert. Escape and Cancel acknowledge nothing.
 *
 * Somebody else may answer while it is open, or a moment before this answer
 * reaches the engine, which then refuses it (`conflict`). Either way the
 * dialog says who it was, when and with what note, keeps what was typed here,
 * and asks: put it on top, or close. Once the alert has resolved there is
 * nothing to acknowledge, and it only offers to close.
 *
 * The Alerts tab's row action acknowledges without a note and lives in a page
 * the shell does not import; this dialog is the strip's.
 */

import { useQueryClient } from '@tanstack/react-query';
import { CircleCheck } from 'lucide-react';
import { useId, useLayoutEffect, useRef, useState } from 'react';
import { create } from 'zustand';
import type { RpcError } from '@/api/client';
import { invalidateMethods, useRpc, useRpcMutation } from '@/api/hooks';
import type { Alert, AlertAckParams, AlertAckStands } from '@/api/types/monitor';
import { Button } from '@/design/Button';
import { Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { Icon } from '@/design/Icon';
import { Input } from '@/design/Input';
import { LabPill } from '@/design/StatusPill';
import { Textarea } from '@/design/Textarea';
import { toast } from '@/design/Toast';
import { storedAuthor, useAuthor } from '@/pages/ops/author';
import { acknowledgementOf, AUTHOR_MAX, NOTE_MAX, Stands, standsFirst } from './answered';
import { useStrip, type Runtime } from './runtime';
import { SeverityMark } from './SeverityMark';
import styles from './Strip.module.css';

/** The alert the dialog asks about, or null while it is closed. */
export const useAckTarget = create<{ alert: Alert | null }>(() => ({ alert: null }));

/** Opens the dialog for `alert`; nothing is sent until the person answers. */
export function askToAcknowledge(alert: Alert): void {
  useAckTarget.setState({ alert });
}

/** A press so soon after what happened was said was aimed at what stood there before, and answers nothing. */
const UNREAD_MS = 500;

/** What became of an alert that no longer waits for an answer, where it is not known whose it has; `now` while the engine has not said. */
function answeredWords(now: Alert | undefined): string {
  if (now?.state === 'resolved') return 'This alert has just resolved, so there is nothing to acknowledge.';
  return 'This alert has just been acknowledged or has resolved, so there is nothing to acknowledge.';
}

export function AckDialog({ runtime }: { runtime: Pick<Runtime, 'acknowledged' | 'readAgain'> }) {
  const queryClient = useQueryClient();
  const alert = useAckTarget((state) => state.alert);
  const [note, setNote] = useState('');
  /** As typed here; until then it is what this screen remembers, which another page may have changed since. */
  const [name, setName] = useState<string | null>(null);
  const [remembered, remember] = useAuthor();
  const author = name ?? (alert ? storedAuthor() || remembered : '');
  const ack = useRpcMutation<Alert, AlertAckParams>('alerts.ack', {
    successToast: 'Acknowledged',
    // A refusal is shown in the dialog, beside what it is about.
    errorToast: false,
  });
  const firing = useStrip((state) => alert !== null && state.firing.has(alert.id));
  /** Whose acknowledgement the engine said stands, when it refused this one. */
  const [refusedFor, setRefusedFor] = useState<AlertAckStands | null>(null);
  // This dialog's own answer reaches the screen as an event before the call returns.
  const answered = alert !== null && (refusedFor !== null || (!ack.isPending && !firing));
  // Asked again with every change: a third person may come while this is being read.
  const now = useRpc<Alert>('alerts.get', { id: alert?.id }, { enabled: answered, invalidateOn: ['alerts.changed'] });
  const over = now.data?.state === 'resolved';
  const told = acknowledgementOf(now.data);
  const latest = told && (!refusedFor || told.at > refusedFor.at) ? told : refusedFor;
  const first = over ? null : latest;
  const alertId = useId();
  const outcome = useRef<HTMLParagraphElement>(null);
  const saidAt = useRef(0);

  // The buttons change their meaning, and the focus goes with them: what is
  // typed next must not press one that has just appeared. It is also how a
  // screen reader hears what happened.
  useLayoutEffect(() => {
    if (answered) outcome.current?.focus();
  }, [answered]);
  // Again for a third person: whoever reads Sara's name must not put theirs on top of Lina's.
  const firstAt = first?.at;
  useLayoutEffect(() => {
    if (answered) saidAt.current = performance.now();
  }, [answered, firstAt]);
  const unread = () => performance.now() - saidAt.current < UNREAD_MS;

  const close = () => {
    useAckTarget.setState({ alert: null });
    setNote('');
    setName(null);
    setRefusedFor(null);
    ack.reset();
  };

  const acknowledge = (seen: NonNullable<AlertAckParams['seen']> | null) => {
    if (!alert) return;
    const { id, title } = alert;
    const text = note.trim();
    const who = author.trim();
    // Not `mutate`'s own callbacks: they are not called once the dialog has
    // been closed, and the screen has to be told all the same. Nor after the
    // lists have been read again, which can take a while.
    ack.mutateAsync({ id, ...(text ? { note: text } : {}), ...(who ? { author: who } : {}), seen }).then(
      () => {
        runtime.acknowledged(id);
        if (useAckTarget.getState().alert?.id === id) close();
        void invalidateMethods(queryClient, ['alerts.']);
      },
      (error: RpcError) => {
        const stands = standsFirst(error);
        const open = useAckTarget.getState().alert?.id === id;
        if (open && stands) setRefusedFor(stands);
        // It is not firing any more, and this screen has not heard of it.
        if (error.code === 'conflict') {
          runtime.readAgain();
          return;
        }
        // Closed meanwhile, the dialog has nowhere to say it, and whoever pressed
        // Acknowledge would go on believing that everybody knows they have it.
        if (!open) toast.error(`Not acknowledged: ${title}`, { description: error.message });
      },
    );
  };

  const putOnTop = () => {
    if (first && !unread()) acknowledge({ at: first.at });
  };

  // It stands where Acknowledge stood. The second press of a double click there
  // would take the sentence away, and leave somebody sure that they have it.
  const closeRead = () => {
    if (!unread()) close();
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
          <>
            {first && (
              <Button loading={ack.isPending} onClick={putOnTop}>
                Put mine on top
              </Button>
            )}
            <Button variant="primary" onClick={closeRead}>
              Close
            </Button>
          </>
        ) : (
          <>
            <Button onClick={close}>Cancel</Button>
            <Button variant="primary" loading={ack.isPending} onClick={() => acknowledge(null)}>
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
          {answered && (
            // Read out when the focus comes to it, and not again each second that "3 seconds ago" counts on.
            <p ref={outcome} className={styles.ackAnswered} role="status" aria-live="off" tabIndex={-1}>
              <Icon icon={CircleCheck} size={16} />
              <span dir="auto">{first ? <Stands first={first} /> : answeredWords(now.data)}</span>
            </p>
          )}
          {(!answered || first) && (
            <>
              <Field label="Note" hint="Optional. Kept with the alert and in the audit trail.">
                {/* The focus starts here, so this is where a screen reader hears which alert it is. */}
                <Textarea data-autofocus aria-describedby={alertId} value={note} maxLength={NOTE_MAX} rows={3} onChange={(event) => setNote(event.target.value)} />
              </Field>
              <Field label="Your name" hint="Optional. Says who has it. Remembered on this screen.">
                <Input
                  size="sm"
                  value={author}
                  maxLength={AUTHOR_MAX}
                  onChange={(event) => {
                    setName(event.target.value);
                    remember(event.target.value);
                  }}
                />
              </Field>
            </>
          )}
          {ack.error && (!answered || (first && !standsFirst(ack.error))) && (
            <p className={styles.ackError} role="alert">
              {ack.error.message}
            </p>
          )}
        </div>
      )}
    </Dialog>
  );
}
