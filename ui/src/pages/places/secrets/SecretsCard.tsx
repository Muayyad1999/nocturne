/**
 * *Codes and passwords*: what people type and Nocturne never uses itself.
 *
 * A text is fetched when it is asked for, kept in this component only, and
 * gone after half a minute, or when one leaves the page. Each showing is
 * written down. Copying goes past the list of what was copied last.
 */

import { Copy, Eye, EyeOff, KeyRound, PencilLine, Plus, Trash, Wifi } from 'lucide-react';
import { useEffect, useRef, useState, type FormEvent } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import { rpc } from '@/api/client';
import type { RpcError } from '@/api/errors';
import { invalidateMethods, useHasMethod, useRpc } from '@/api/hooks';
import type { Applied, Ref, SecretName, SecretSetParams, ShownSecret } from '@/api/types/places/door';
import type { Rows } from '@/api/types/places/tree';
import { Button, IconButton } from '@/design/Button';
import { Checkbox } from '@/design/Checkbox';
import { confirm, Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { Icon } from '@/design/Icon';
import { Input } from '@/design/Input';
import { Panel } from '@/design/Panel';
import { Skeleton } from '@/design/Skeleton';
import { toast } from '@/design/Toast';
import { copyText } from '@/lib/clipboard';
import { useNow } from '@/lib/useNow';
import { steps } from '../door/steps';
import { doorName } from '../shared/fold';
import { apart } from '../shared/text';
import { Name } from '../shared/Way';
import { When } from '../shared/When';
import styles from './secrets.module.css';

/** As long as `hide_at` says; counted here, because two clocks differ. */
const SHOWN_MS = 30_000;
const PLACE_NAMES = ['Door code', 'Alarm code', 'Key box', 'Wi-Fi for visitors'];
const THING_NAMES = ['PIN', "Administrator's page", 'Door code', 'Wi-Fi'];
const MOST_LETTERS = 40;

export interface SecretsCardProps {
  of: Ref;
  name: string;
  /** Nothing is added to what is closed or put aside. */
  locked?: boolean;
}

interface Shown {
  key: string;
  text: string;
  until: number;
}

const keyOf = (one: SecretName) => `${one.of?.ref ?? ''} ${one.name}`;

export function SecretsCard({ of, name, locked = false }: SecretsCardProps) {
  const canKeep = useHasMethod('places.secret.names') === true;
  const names = useRpc<Rows<SecretName>>(
    'places.secret.names',
    { ref: of },
    { enabled: canKeep, invalidateOn: ['places.changed'] },
  );
  const [shown, setShown] = useState<Shown | null>(null);
  const [writing, setWriting] = useState<SecretName | 'new' | null>(null);
  const write = useWriteSecret(of, name);

  // Whatever comes of an answer that arrives after one went away: nothing.
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);
  useEffect(() => {
    if (!shown) return;
    const timer = setTimeout(() => setShown(null), Math.max(0, shown.until - Date.now()));
    // Behind another window nobody reads it any more, and somebody else may.
    const hide = () => document.hidden && setShown(null);
    document.addEventListener('visibilitychange', hide);
    return () => {
      clearTimeout(timer);
      document.removeEventListener('visibilitychange', hide);
    };
  }, [shown]);

  if (!canKeep) return null;

  const fetchText = (one: SecretName) =>
    rpc<ShownSecret>('places.secret.show', { ref: one.of?.ref ?? of, name: one.name });
  const show = async (one: SecretName) => {
    try {
      const { text } = await fetchText(one);
      if (alive.current) setShown({ key: keyOf(one), text, until: Date.now() + SHOWN_MS });
    } catch (error) {
      toast.error(`${one.name} is not shown`, { description: (error as RpcError).message });
    }
  };
  const copy = async (one: SecretName) => {
    try {
      const { text } = await fetchText(one);
      if (await copyText(text)) toast.success(`${one.name} is copied`);
      else toast.error(`${one.name} is not copied`, { description: 'This window may not write to the clipboard.' });
    } catch (error) {
      toast.error(`${one.name} is not copied`, { description: (error as RpcError).message });
    }
  };
  const remove = async (one: SecretName) => {
    const yes = await confirm({
      title: `Remove ${one.name}?`,
      description: `It is gone for good: Undo cannot bring it back.`,
      confirmLabel: 'Remove',
      tone: 'danger',
    });
    if (yes && (await write({ name: one.name, text: null }))) toast.success(`${one.name} is removed`);
  };

  const rows = names.data?.rows ?? [];
  const own = rows.filter((one) => !one.of);
  return (
    <Panel
      title="Codes and passwords"
      actions={
        locked ? undefined : (
          <Button size="sm" icon={Plus} onClick={() => setWriting('new')}>
            Add
          </Button>
        )
      }
    >
      {names.isPending ? (
        <Skeleton height={28} />
      ) : names.isError && rows.length === 0 ? (
        <p role="alert">What is kept here could not be read: {names.error.message}</p>
      ) : rows.length === 0 ? (
        <p className={styles.quiet}>Nothing is kept for it. A door code, a PIN, the Wi-Fi of the visitors: here it lies in the vault, and not in a note.</p>
      ) : (
        <ul className={styles.rows}>
          {rows.map((one) => {
            const isShown = shown?.key === keyOf(one);
            return (
              <li key={keyOf(one)} className={styles.row}>
                <Icon icon={one.wifi ? Wifi : KeyRound} size={14} />
                <span className={styles.name}>
                  <Name>{one.name}</Name>
                  {one.of && (
                    <span className={styles.quiet}>
                      {' '}
                      of <Name>{one.of.name}</Name>
                    </span>
                  )}
                  <span className={styles.by}>
                    {apart(one.by.name)}, <When at={one.changed_at} how="day" />
                  </span>
                </span>
                <span className={styles.text}>
                  {isShown && shown ? (
                    <>
                      <code dir="ltr">{shown.text}</code> <Left until={shown.until} />
                    </>
                  ) : (
                    <span aria-label="hidden">••••••</span>
                  )}
                </span>
                <span className={styles.buttons}>
                  <IconButton
                    size="sm"
                    icon={isShown ? EyeOff : Eye}
                    aria-label={`${isShown ? 'Hide' : 'Show'} ${one.name}`}
                    onClick={() => (isShown ? setShown(null) : void show(one))}
                  />
                  <IconButton size="sm" icon={Copy} aria-label={`Copy ${one.name}`} onClick={() => void copy(one)} />
                  {!one.of && !locked && (
                    <>
                      <IconButton size="sm" icon={PencilLine} aria-label={`Change ${one.name}`} onClick={() => setWriting(one)} />
                      <IconButton size="sm" icon={Trash} aria-label={`Remove ${one.name}`} onClick={() => void remove(one)} />
                    </>
                  )}
                </span>
              </li>
            );
          })}
        </ul>
      )}
      <p className={styles.foot}>
        Each showing is written down. Logins Nocturne itself uses are under Credentials and are never shown.
      </p>
      {writing && (
        <SecretDialog
          of={of}
          write={write}
          title={writing === 'new' ? `A code or password for ${name}` : `Change ${writing.name}`}
          was={writing === 'new' ? undefined : writing}
          taken={own.map((one) => one.name)}
          onClose={() => setWriting(null)}
        />
      )}
    </Panel>
  );
}

/** "24 s", for the eye: a reader is told that it goes, once. */
function Left({ until }: { until: number }) {
  const now = useNow(1000);
  return (
    <span className={styles.left} aria-hidden="true">
      {Math.max(0, Math.ceil((until - now) / 1000))} s
    </span>
  );
}

function useWriteSecret(of: Ref, owner: string) {
  const queryClient = useQueryClient();
  return async (secret: Omit<SecretSetParams, 'ref'>, isNew = false): Promise<boolean> => {
    try {
      const { step } = await rpc<Applied>('places.secret.set', { ref: of, ...secret });
      if (step !== undefined) {
        // Ctrl+Z means what was done last. What took a text away cannot be
        // taken back, and then it must not take back what was done before it.
        if (isNew) steps.made({ step, title: `“${secret.name ?? 'Door code'}” of ${apart(owner)}` });
        else steps.forget();
      }
      await invalidateMethods(queryClient, ['places.']);
      return true;
    } catch (error) {
      toast.error(`${secret.name ?? 'It'} is not saved`, { description: (error as RpcError).message });
      return false;
    }
  };
}

interface SecretDialogProps {
  of: Ref;
  write: ReturnType<typeof useWriteSecret>;
  title: string;
  was: SecretName | undefined;
  taken: readonly string[];
  onClose: () => void;
}

function SecretDialog({ of, write, title, was, taken, onClose }: SecretDialogProps) {
  const offered = (of.startsWith('place:') ? PLACE_NAMES : THING_NAMES).filter((one) => !taken.includes(one));
  const [name, setName] = useState(was?.name ?? offered[0] ?? '');
  const [isWifi, setWifi] = useState(was?.wifi ?? /wi-?fi/i.test(offered[0] ?? ''));
  const [text, setText] = useState('');
  const [busy, setBusy] = useState(false);
  const isTaken = !was && taken.some((one) => doorName(one) === doorName(name));
  const isTooLong = [...name.trim()].length > MOST_LETTERS;

  const save = async (event: FormEvent) => {
    event.preventDefault();
    if (busy || name.trim() === '' || text === '' || isTaken || isTooLong) return;
    setBusy(true);
    const isSaved = await write({ name: name.trim(), text, ...(isWifi ? { wifi: true } : {}) }, !was);
    setBusy(false);
    if (!isSaved) return;
    toast.success(`${name.trim()} is in the vault`);
    onClose();
  };

  return (
    <Dialog
      open
      size="sm"
      onClose={onClose}
      title={title}
      description={was ? 'The old one is gone for good: Undo cannot bring it back.' : 'It lies in the vault, in no search, no list and no printout.'}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            type="submit"
            form="secret-form"
            loading={busy}
            disabled={name.trim() === '' || text === '' || isTaken || isTooLong}
          >
            Save
          </Button>
        </>
      }
    >
      <form id="secret-form" className={styles.form} autoComplete="off" onSubmit={(event) => void save(event)}>
        {!was && (
          <>
            <Field
              label={isWifi ? 'Name of the wireless network' : 'What it is'}
              error={isTaken ? 'There is one of this name already: change that one.' : isTooLong ? `At most ${MOST_LETTERS} letters.` : undefined}
            >
              <Input dir="auto" value={name} onChange={(event) => setName(event.target.value)} />
            </Field>
            <div className={styles.offers}>
              {offered.map((one) => (
                <Button
                  key={one}
                  size="sm"
                  variant={one === name ? 'secondary' : 'ghost'}
                  onClick={() => {
                    setName(one);
                    setWifi(/wi-?fi/i.test(one));
                  }}
                >
                  {one}
                </Button>
              ))}
            </div>
            <Checkbox checked={isWifi} onChange={(event) => setWifi(event.target.checked)}>
              It is a wireless network, by its name
            </Checkbox>
          </>
        )}
        <Field label="Code or password">
          <Input
            mono
            autoComplete="off"
            spellCheck={false}
            data-autofocus={was ? '' : undefined}
            maxLength={500}
            value={text}
            onChange={(event) => setText(event.target.value)}
          />
        </Field>
      </form>
    </Dialog>
  );
}
