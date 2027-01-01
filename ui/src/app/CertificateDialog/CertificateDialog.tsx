/**
 * Judging the certificate of a device that shows another one than before.
 *
 * The same question as about a changed host key, and it is asked in the same
 * way (`HostKeyDialog`): from any page, with the safe answer under the finger,
 * and trusting takes the name of the device. No authority vouches for the
 * certificate of a camera, so that it is still the same is all there is to go
 * by. Until somebody has decided, nothing is sent to the device at all, and
 * no password above all.
 */

import { CircleCheck, CircleX, ShieldAlert, ShieldCheck } from 'lucide-react';
import { useEffect, useState } from 'react';
import { useNavigate } from 'react-router';
import { useHasMethod, useRpc, useRpcMutation } from '@/api/hooks';
import type {
  CertificateTrustParams,
  Device,
  PresentedCertificate,
  RefusedCertificate,
  TrustedCertificate,
} from '@/api/types/core';
import { isTyped, KeyShown, useHostKeyQuestions } from '@/app/HostKeyDialog';
import { useGate } from '@/app/VaultGate';
import { Button } from '@/design/Button';
import { Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { Icon } from '@/design/Icon';
import { Input } from '@/design/Input';
import { Textarea } from '@/design/Textarea';
import { TimeAgo } from '@/design/TimeAgo';
import { notifications, toast } from '@/design/Toast';
import { plural } from '@/lib/format';
import { formatDate } from '@/lib/time';
// The same question looks the same.
import styles from '../HostKeyDialog/HostKeyDialog.module.css';
import {
  askAboutCertificate,
  certificateId,
  certificateSettled,
  keepRefusing,
  useCertificateQuestions,
} from './asked';

const REFUSED = 'certificates.refused';
const LIST_PATH = '/settings/security';

/** The certificates that wait for a decision, newest first. */
export function useRefusedCertificates(enabled = true) {
  return useRpc<RefusedCertificate[]>(REFUSED, undefined, {
    enabled,
    invalidateOn: ['connect.certificate_changed', 'certificates.changed', 'devices.changed'],
  });
}

export function CertificateDialog() {
  return useHasMethod(REFUSED) === true ? <CertificateQuestions /> : null;
}

function CertificateQuestions() {
  const navigate = useNavigate();
  const refused = useRefusedCertificates();
  const asked = useCertificateQuestions((state) => state.asked);
  // One question at a time.
  const vaultAsks = useGate()?.state === 'asking';
  const keysAsk = useHostKeyQuestions((state) => state.asked.length > 0);

  // From the list and not from the event, which a window that was closed at
  // night never heard.
  const rows = refused.data;
  useEffect(() => {
    for (const row of rows ?? []) askAboutCertificate(row);
  }, [rows]);

  const current = asked[0];
  const row = rows?.find((entry) => certificateId(entry) === current);
  const { refetch } = refused;
  useEffect(() => {
    if (current === undefined) return;
    const { sought } = useCertificateQuestions.getState();
    if (row) {
      if (sought) useCertificateQuestions.setState({ sought: null });
      return;
    }
    // The list may be older than the question, or the question may be over.
    let left = false;
    void refetch().then((answer) => {
      if (left || answer.data?.some((entry) => certificateId(entry) === current)) return;
      certificateSettled(current);
      // Somebody pressed a button for it. One that does nothing would look broken.
      if (sought !== current) return;
      useCertificateQuestions.setState({ sought: null });
      if (answer.isError) {
        toast.error('The refused certificates could not be read', { description: answer.error.message });
      } else {
        toast.info('That certificate is not refused any more', { description: 'Try the device again.' });
      }
    });
    return () => {
      left = true;
    };
  }, [current, row, refetch]);

  const device = useRpc<Device>('devices.get', { id: row?.device_id ?? '' }, { enabled: row !== undefined });
  const name = row && device.data?.id === row.device_id ? device.data.name : undefined;

  if (!row || name === undefined || vaultAsks || keysAsk) return null;
  const waiting = rows?.filter((entry) => asked.includes(certificateId(entry))) ?? [];
  const leave = (left: readonly RefusedCertificate[]) => {
    keepRefusing(left);
    // A dialog that is gone is easily forgotten.
    notifications.record(
      'warning',
      left.length > 1 ? `${plural(left.length, 'device')} are refused over their certificates` : titleOf(name),
      { description: 'Nocturne sends nothing there. Settings → Security → Certificates of devices.' },
    );
  };
  return (
    <Judge
      // Another certificate is another question: what was typed was typed about the one before.
      key={`${certificateId(row)} ${row.presented.sha256}`}
      refused={row}
      name={name}
      others={waiting.length - 1}
      onKeep={() => leave([row])}
      onSeeAll={() => {
        leave(waiting);
        void navigate(LIST_PATH);
      }}
    />
  );
}

const titleOf = (name: string) => `${name} shows another certificate than before`;

interface JudgeProps {
  refused: RefusedCertificate;
  name: string;
  others: number;
  onKeep: () => void;
  onSeeAll: () => void;
}

function Judge({ refused, name, others, onKeep, onSeeAll }: JudgeProps) {
  const [typed, setTyped] = useState('');
  const { device_id, port, known, presented } = refused;
  const trust = useRpcMutation<TrustedCertificate, CertificateTrustParams>('certificates.trust', {
    invalidates: ['certificates.'],
    successToast: `The certificate of ${name} is trusted. Nocturne talks to it again.`,
    errorToast: false,
  });

  return (
    <Dialog
      open
      onClose={onKeep}
      closeOnPressOutside={false}
      dismissible={!trust.isPending}
      className={styles.dialog}
      title={titleOf(name)}
      description={`The certificate at port ${port} is how Nocturne tells the device from somebody who answers in its place. Nothing was sent to it, and no password.`}
      footer={
        <>
          {others > 0 && (
            <Button variant="ghost" className={styles.others} disabled={trust.isPending} onClick={onSeeAll}>
              {`${plural(others, 'more device waits', 'more devices wait')}: see all`}
            </Button>
          )}
          <Button data-autofocus disabled={trust.isPending} onClick={onKeep}>
            Keep refusing
          </Button>
          <Button
            variant="danger"
            loading={trust.isPending}
            disabled={!isTyped(typed, name)}
            // Exactly the one on the screen, whatever the device shows by now.
            onClick={() => trust.mutate({ device_id, port, sha256: presented.sha256 })}
          >
            Trust the new certificate
          </Button>
        </>
      }
    >
      <div className={styles.body}>
        <KeyShown
          label="The certificate it had"
          when={
            <>
              first seen <TimeAgo at={known.first_seen} />
            </>
          }
          algorithm="SHA-256"
          fingerprint={known.sha256}
        />
        <KeyShown
          label="The certificate it shows now"
          when={
            <>
              since <TimeAgo at={refused.since} />
            </>
          }
          algorithm="SHA-256"
          fingerprint={presented.sha256}
          copyable
        />
        <p className={styles.aside}>{aboutItself(presented)}</p>

        <ul className={styles.cases}>
          <li>
            <Icon icon={ShieldCheck} size={16} className={styles.right} />
            <span>
              <strong>Trust it</strong> right after the device was reset or exchanged, or was given a new certificate.
            </span>
          </li>
          <li>
            <Icon icon={ShieldAlert} size={16} className={styles.wrong} />
            <span>
              <strong>Keep refusing</strong> if nobody knows of such a thing: then another device may have its address, or
              somebody may be between you and it.
            </span>
          </li>
        </ul>

        <Compare sha256={presented.sha256} />

        <Field
          label={
            <>
              Type <code>{name}</code> to trust it
            </>
          }
          error={trust.error?.message}
        >
          <Input
            mono
            autoComplete="off"
            autoCapitalize="off"
            spellCheck={false}
            value={typed}
            disabled={trust.isPending}
            onChange={(event) => setTyped(event.target.value)}
          />
        </Field>
      </div>
    </Dialog>
  );
}

/** What the certificate says of itself, which proves nothing. */
function aboutItself({ subject, issuer, until }: PresentedCertificate): string {
  if (subject === null) return 'Nothing in it could be read but its fingerprint.';
  const made = issuer === subject ? 'made by the device itself' : `signed by “${issuer || 'nobody named'}”`;
  return `It says it is for “${subject || 'nobody named'}”, ${made}, good until ${formatDate(until)}. Anybody can write that into one: only the fingerprint tells.`;
}

/** Is this fingerprint in what was pasted? Only a whole one counts. `null`: nothing was pasted. */
export function isFingerprintIn(pasted: string, sha256: string): boolean | null {
  const digits = (text: string) => text.toLowerCase().replace(/[\s:.-]/g, '');
  const text = digits(pasted);
  return text === '' ? null : text.includes(digits(sha256));
}

function Compare({ sha256 }: { sha256: string }) {
  const [pasted, setPasted] = useState('');
  const found = isFingerprintIn(pasted, sha256);
  return (
    <section className={styles.compare} aria-label="Compare it with the device">
      <p>
        To be sure, connect a computer to the device itself, open its page there, and look at the certificate in the
        browser. Over the network you may be looking at whoever is in between.
      </p>
      <Field label="Paste the SHA-256 fingerprint the browser shows, and Nocturne compares">
        <Textarea
          mono
          rows={2}
          autoComplete="off"
          spellCheck={false}
          value={pasted}
          onChange={(event) => setPasted(event.target.value)}
        />
      </Field>
      <p className={styles.verdict} role="status" data-found={found ?? undefined}>
        {found === true && (
          <>
            <Icon icon={CircleCheck} size={14} /> The same certificate.
          </>
        )}
        {found === false && (
          <>
            <Icon icon={CircleX} size={14} />
            <span>Not this one. If that was the whole SHA-256 fingerprint, keep refusing.</span>
          </>
        )}
      </p>
    </section>
  );
}
