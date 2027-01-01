/**
 * Judging a host key that was refused (`docs/dev/spec-way-back-in.md`).
 *
 * A key that is not the one remembered follows every replaced device, and it
 * is also the one moment somebody could be standing between a person and
 * their device. The dialog comes by itself, to somebody who was doing
 * something else and may be tired: so the button that has the focus is the
 * one that changes nothing, trusting takes the device's name, and what tells
 * the two cases apart is said before either is offered.
 */

import { useQueryClient } from '@tanstack/react-query';
import { CircleCheck, CircleX, Copy, ShieldAlert, ShieldCheck } from 'lucide-react';
import { useEffect, useId, useState, type ReactNode } from 'react';
import { useNavigate } from 'react-router';
import { rpc } from '@/api/client';
import { rpcQueryKey, useEvent, useHasMethod, useRpc, useRpcMutation } from '@/api/hooks';
import type {
  HostKeyEvent,
  HostKeysChangedEvent,
  HostKeyTrustParams,
  KnownHost,
  RefusedHostKey,
} from '@/api/types/core';
import { useGate } from '@/app/VaultGate';
import { Button, IconButton } from '@/design/Button';
import { CodeBlock } from '@/design/CodeBlock';
import { Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { Icon } from '@/design/Icon';
import { Input } from '@/design/Input';
import { Textarea } from '@/design/Textarea';
import { TimeAgo } from '@/design/TimeAgo';
import { notifications, toast } from '@/design/Toast';
import { copyText } from '@/lib/clipboard';
import { plural } from '@/lib/format';
import { askAboutHostKey, hostKeySettled, isLeft, keepRefusing, lookAtHostKey, useHostKeyQuestions } from './asked';
import styles from './HostKeyDialog.module.css';
import { addressOf, blocksOf, commandsOf, hostKeyId, isIn, isTyped, nameToType, whose } from './words';

const REFUSED = 'hostkeys.refused';
/** Where the refused keys are listed; the engine's refusals name the same place. */
export const REFUSED_KEYS_PATH = '/settings/security';

/** The keys that wait for a decision, newest first. */
export function useRefusedHostKeys(enabled = true) {
  return useRpc<RefusedHostKey[]>(REFUSED, undefined, {
    enabled,
    invalidateOn: ['connect.host_key_changed', 'connect.host_key_unknown', 'hostkeys.changed', 'devices.changed'],
  });
}

/** How long new keys are gathered before one toast speaks for all of them. */
export const GATHER_MS = 1500;

export function HostKeyDialog() {
  return useHasMethod(REFUSED) === true ? <HostKeyQuestions /> : null;
}

function HostKeyQuestions() {
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const refused = useRefusedHostKeys();
  const asked = useHostKeyQuestions((state) => state.asked);
  // One question at a time, and the one about the vault first: it holds up more.
  const vaultAsks = useGate()?.state === 'asking';
  const [announced] = useState(() => ({
    keys: new Set<string>(),
    gathering: [] as HostKeyEvent[],
    /** The toast about one host, by its id. */
    toasts: new Map<string, number>(),
  }));

  // Asked from the list and not from the event, which only has the list read
  // again: a key may have been refused at night, by a backup, when no window
  // was open to hear of it.
  const keys = refused.data;
  useEffect(() => {
    for (const key of keys ?? []) {
      if (key.known && !isLeft(key)) askAboutHostKey(key);
    }
  }, [keys]);

  useEvent<HostKeyEvent>('connect.host_key_changed', (event) => {
    if (!event.accepted) return;
    toast.warning(`${addressOf(event)} shows another host key than before`, {
      description: 'It was accepted, because checking host keys is switched off.',
    });
  });

  // Under the strict policy every new device does this, so it is a toast, and
  // one for all that come at once: a discovery can bring fifty.
  useEvent<HostKeyEvent>('connect.host_key_unknown', (event) => {
    const key = `${hostKeyId(event)} ${event.presented.fingerprint}`;
    if (isLeft(event) || announced.keys.has(key)) return;
    announced.keys.add(key);
    announced.gathering.push(event);
    if (announced.gathering.length > 1) return;
    setTimeout(() => {
      // Somebody who has the question on the screen does not have to be told of it.
      const { asked } = useHostKeyQuestions.getState();
      const events = announced.gathering.splice(0).filter((entry) => !asked.includes(hostKeyId(entry)));
      void queryClient
        .fetchQuery({ queryKey: rpcQueryKey(REFUSED), queryFn: () => rpc<RefusedHostKey[]>(REFUSED) })
        // Without the list the address has to do for a name.
        .catch((): RefusedHostKey[] => [])
        .then((rows) => announce(events, rows));
    }, GATHER_MS);
  });

  // Decided, or over. The same key is news again when it turns up after that.
  useEvent<HostKeysChangedEvent>('hostkeys.changed', (host) => {
    for (const key of announced.keys) {
      if (key.startsWith(`${hostKeyId(host)} `)) announced.keys.delete(key);
    }
  });

  const announce = (events: readonly HostKeyEvent[], rows: readonly RefusedHostKey[]) => {
    const [first] = events;
    if (!first) return;
    if (events.length > 1) {
      toast.warning(`${plural(events.length, 'host')} showed keys nobody has confirmed`, {
        description: 'Nocturne connects to none of them until somebody has.',
        action: { label: 'Look at them…', onSelect: () => void navigate(REFUSED_KEYS_PATH) },
        duration: 12_000,
      });
      return;
    }
    const row = rows.find((entry) => hostKeyId(entry) === hostKeyId(first));
    const id = toast.warning(`${row ? whose(row) : addressOf(first)} showed a key nobody has confirmed`, {
      description: 'Nocturne does not connect to it until somebody has.',
      action: { label: 'Look at it…', onSelect: () => lookAtHostKey(first) },
      duration: 12_000,
    });
    announced.toasts.set(hostKeyId(first), id);
  };

  const current = asked[0];
  // The toast has said its say once the question is on the screen, whatever
  // brought it there. In a narrow window it would lie on the answers.
  useEffect(() => {
    const said = current === undefined ? undefined : announced.toasts.get(current);
    if (said !== undefined) toast.dismiss(said);
  }, [current, announced]);

  const row = keys?.find((entry) => hostKeyId(entry) === current);
  const { refetch } = refused;
  useEffect(() => {
    if (current === undefined) return;
    const { sought } = useHostKeyQuestions.getState();
    if (row) {
      if (sought) useHostKeyQuestions.setState({ sought: null });
      return;
    }
    // Not in the list as this window has it. It may be newer than the list,
    // or over: asked once more before the question is dropped.
    let left = false;
    void refetch().then((answer) => {
      if (left) return;
      if (answer.isError) {
        toast.error('The refused host keys could not be read', { description: answer.error.message });
      }
      if (answer.data?.some((entry) => hostKeyId(entry) === current)) return;
      hostKeySettled(current);
      // Somebody pressed a button for it, beside a failure that is older than
      // what was decided since. One that does nothing would look broken.
      if (sought && hostKeyId(sought) === current) {
        useHostKeyQuestions.setState({ sought: null });
        if (!answer.isError) {
          toast.info(`No key of ${addressOf(sought)} is refused any more`, { description: 'Connect to it again.' });
        }
      }
    });
    return () => {
      left = true;
    };
  }, [current, row, refetch]);

  if (!row || vaultAsks) return null;
  const waiting = keys?.filter((entry) => asked.includes(hostKeyId(entry))) ?? [];
  return (
    <Judge
      // Another key while the dialog is up is another question: whatever was
      // typed was typed about the one before.
      key={`${hostKeyId(row)} ${row.presented.fingerprint}`}
      refused={row}
      others={waiting.length - 1}
      onKeep={() => leave([row])}
      onSeeAll={() => {
        leave(waiting);
        void navigate(REFUSED_KEYS_PATH);
      }}
    />
  );
}

/** Keeps refusing, and leaves a line in the bell: a dialog that is gone is easily forgotten. */
function leave(rows: readonly RefusedHostKey[]): void {
  keepRefusing(rows);
  const [first] = rows;
  if (!first) return;
  notifications.record(
    'warning',
    rows.length > 1 ? `${plural(rows.length, 'host')} are refused over their keys` : titleOf(first),
    { description: 'Nocturne does not connect. Settings → Security → Refused host keys.' },
  );
}

/** What happened, naming the device. */
export function titleOf(key: RefusedHostKey): string {
  const shows = key.devices.length > 1 ? 'show' : 'shows';
  return key.known
    ? `${whose(key)} ${shows} another key than before`
    : `${whose(key)} ${shows} a key nobody has confirmed`;
}

interface JudgeProps {
  refused: RefusedHostKey;
  /** How many more hosts wait for the same question. */
  others: number;
  onKeep: () => void;
  onSeeAll: () => void;
}

function Judge({ refused, others, onKeep, onSeeAll }: JudgeProps) {
  const [typed, setTyped] = useState('');
  const { known, presented } = refused;
  const name = nameToType(refused);
  const trust = useRpcMutation<KnownHost, HostKeyTrustParams>('hostkeys.trust', {
    invalidates: ['hostkeys.'],
    successToast: `The key of ${whose(refused)} is trusted. Nocturne connects to it again.`,
    errorToast: false,
  });

  return (
    <Dialog
      open
      onClose={onKeep}
      closeOnPressOutside={false}
      dismissible={!trust.isPending}
      className={styles.dialog}
      title={titleOf(refused)}
      description={
        known
          ? `The key is how Nocturne tells ${addressOf(refused)} from somebody who answers in its place. It has refused to connect.`
          : `Nocturne connects only to devices whose key somebody has confirmed, so it has refused ${addressOf(refused)}.`
      }
      footer={
        <>
          {others > 0 && (
            <Button variant="ghost" className={styles.others} disabled={trust.isPending} onClick={onSeeAll}>
              {`${plural(others, 'more host waits', 'more hosts wait')}: see all`}
            </Button>
          )}
          <Button data-autofocus disabled={trust.isPending} onClick={onKeep}>
            Keep refusing
          </Button>
          <Button
            variant="danger"
            loading={trust.isPending}
            disabled={!isTyped(typed, name)}
            onClick={() =>
              // Exactly the key that is on the screen, whatever the host shows by now.
              trust.mutate({
                host: refused.host,
                port: refused.port,
                algorithm: presented.algorithm,
                fingerprint: presented.fingerprint,
                openssh: presented.openssh,
              })
            }
          >
            {known ? 'Trust the new key' : 'Trust this key'}
          </Button>
        </>
      }
    >
      <div className={styles.body}>
        {known && (
          <KeyShown
            label="The key it had"
            when={
              <>
                first seen <TimeAgo at={known.first_seen} />
              </>
            }
            algorithm={known.algorithm}
            fingerprint={known.fingerprint}
          />
        )}
        <KeyShown
          label={known ? 'The key it shows now' : 'The key it shows'}
          when={
            <>
              since <TimeAgo at={refused.since} />
            </>
          }
          algorithm={presented.algorithm}
          fingerprint={presented.fingerprint}
          copyable
        />
        {known && known.algorithm !== presented.algorithm && (
          <p className={styles.aside}>
            {`They are keys of two kinds. A device can have one of each, and may show the other after its software was updated: compare its own ${presented.algorithm} key.`}
          </p>
        )}

        <ul className={styles.cases}>
          <li>
            <Icon icon={ShieldCheck} size={16} className={styles.right} />
            <span>
              {known ? (
                <>
                  <strong>Trust it</strong> right after the device was replaced or its keys were made again.
                </>
              ) : (
                <>
                  <strong>Trust it</strong> once you have compared it with what the device itself prints.
                </>
              )}
            </span>
          </li>
          <li>
            <Icon icon={ShieldAlert} size={16} className={styles.wrong} />
            <span>
              <strong>Keep refusing</strong>
              {known
                ? ' if nobody knows of such a thing: then somebody may be between you and it.'
                : ' if the two are not the same: then somebody may be between you and it.'}
            </span>
          </li>
        </ul>

        <Compare refused={refused} />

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

export interface KeyShownProps {
  label: string;
  when: ReactNode;
  algorithm: string;
  fingerprint: string;
  copyable?: boolean;
}

/** One key: what it is to the reader, its kind, and its fingerprint in blocks of four. */
export function KeyShown({ label, when, algorithm, fingerprint, copyable = false }: KeyShownProps) {
  const id = useId();
  const { kind, blocks } = blocksOf(fingerprint);
  return (
    <section className={styles.key} aria-labelledby={id}>
      <h3 className={styles.keyLabel} id={id}>
        {label}
      </h3>
      <span className={styles.when}>{when}</span>
      <div className={styles.keyBody}>
        <span className={styles.algorithm}>{algorithm}</span>
        {/* The gaps are style and not spaces: a copy of it is the fingerprint. */}
        <code className={styles.fingerprint}>
          {kind && <span className={styles.kind}>{kind}</span>}
          {blocks.map((block, index) => (
            <span key={index}>{block}</span>
          ))}
        </code>
        {copyable && <CopyButton text={fingerprint} what="the fingerprint" />}
      </div>
    </section>
  );
}

function CopyButton({ text, what }: { text: string; what: string }) {
  return (
    <IconButton
      icon={Copy}
      size="sm"
      aria-label={`Copy ${what}`}
      onClick={() =>
        void copyText(text).then((copied) => {
          if (copied) toast.success('Copied');
          else toast.error('Could not copy to the clipboard');
        })
      }
    />
  );
}

/** How to find out: ask the device itself, and let Nocturne compare what it says. */
function Compare({ refused }: { refused: RefusedHostKey }) {
  const [pasted, setPasted] = useState('');
  const { presented } = refused;
  const commands = commandsOf(refused);
  const found = isIn(pasted, presented);

  return (
    <section className={styles.compare} aria-label="Compare it with the device">
      <p>
        To be sure, ask the device itself on its console. Over the network you may be asking whoever is in between.
      </p>
      {commands.map((command) => (
        <CodeBlock key={command} code={command} />
      ))}
      <Field label="Paste what it prints, and Nocturne compares">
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
            <Icon icon={CircleCheck} size={14} /> The same key: it is in what you pasted.
          </>
        )}
        {found === false && (
          <>
            <Icon icon={CircleX} size={14} />
            <span>
              {`This key is not in there. If the device printed a whole ${presented.algorithm} key, that is another one: keep refusing.`}
            </span>
          </>
        )}
      </p>
      <details className={styles.forms}>
        <summary>Other forms of the same key</summary>
        {presented.md5 && (
          <p className={styles.form}>
            <span>MD5</span> <code>{presented.md5}</code>
          </p>
        )}
        <CodeBlock code={presented.openssh} wrap maxHeight={120} />
      </details>
    </section>
  );
}
