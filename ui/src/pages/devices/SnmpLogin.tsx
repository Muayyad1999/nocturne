/**
 * Typing the login SNMP asks with, where it is needed: a new one, or the SNMP
 * side of one that exists. It ends in the vault like every other login, under
 * a name, so the next switch of the same building only has to choose it.
 *
 * {@link useSnmpDraft} holds what is typed and keeps it; {@link SnmpLoginBox}
 * is the box around it. They are apart because the form around the box saves
 * the login together with the device: a community that was typed and not
 * "saved" first must not be lost without a word.
 */

import { Eye, EyeOff, KeyRound } from 'lucide-react';
import { useState, type ReactNode } from 'react';
import { useRpcMutation } from '@/api/hooks';
import type { Credential, CredentialInput, CredentialUpdateParams } from '@/api/types/core';
import { toRpcError, type RpcError } from '@/api/errors';
import { Button } from '@/design/Button';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Select } from '@/design/Select';
import { formatCount } from '@/lib/format';
import {
  draftInput,
  draftOf,
  draftProblem,
  newDraft,
  type DraftProblem,
  type SnmpDraft,
  type SnmpVersion,
} from './monitoring';
import styles from './DeviceDrawer.module.css';

const VERSIONS: readonly { value: SnmpVersion; label: string }[] = [
  { value: 'v2c', label: 'Version 2c, with a community' },
  { value: 'v1', label: 'Version 1, with a community' },
  { value: 'v3', label: 'Version 3, with a user' },
];

const AUTH = [
  { value: '', label: 'None' },
  { value: 'md5', label: 'MD5' },
  { value: 'sha1', label: 'SHA-1' },
  { value: 'sha224', label: 'SHA-224' },
  { value: 'sha256', label: 'SHA-256' },
  { value: 'sha384', label: 'SHA-384' },
  { value: 'sha512', label: 'SHA-512' },
];

const PRIVACY = [
  { value: '', label: 'None' },
  { value: 'des', label: 'DES' },
  { value: 'aes128', label: 'AES-128' },
  { value: 'aes192', label: 'AES-192' },
  { value: 'aes256', label: 'AES-256' },
];

export interface SnmpDraftState {
  draft: SnmpDraft | null;
  /** What is missing from it, once somebody tried to keep it. */
  problem: DraftProblem | null;
  /** What the engine said when it did not take it. */
  refusal: RpcError | null;
  saving: boolean;
  openNew: () => void;
  openChange: (login: Credential) => void;
  edit: (patch: Partial<SnmpDraft>) => void;
  close: () => void;
  /** Keeps it in the vault. Null when it cannot be kept yet: the box says why. */
  keep: () => Promise<Credential | null>;
}

export function useSnmpDraft(logins: readonly Credential[]): SnmpDraftState {
  const [draft, setDraft] = useState<SnmpDraft | null>(null);
  const [tried, setTried] = useState(false);
  const [refusal, setRefusal] = useState<RpcError | null>(null);
  const create = useRpcMutation<Credential, CredentialInput>('credentials.create', {
    invalidates: ['credentials.'],
    errorToast: false,
  });
  const update = useRpcMutation<Credential, CredentialUpdateParams>('credentials.update', {
    invalidates: ['credentials.'],
    errorToast: false,
  });

  const start = (next: SnmpDraft | null) => {
    setDraft(next);
    setTried(false);
    setRefusal(null);
  };

  return {
    draft,
    problem: draft && tried ? draftProblem(draft) : null,
    refusal,
    saving: create.isPending || update.isPending,
    openNew: () => start(newDraft(logins)),
    openChange: (login) => start(draftOf(login)),
    edit: (patch) => {
      setDraft((state) => (state ? { ...state, ...patch } : state));
      setRefusal(null);
    },
    close: () => start(null),
    keep: async () => {
      if (!draft) return null;
      setTried(true);
      if (draftProblem(draft)) return null;
      try {
        const kept = draft.of
          ? await update.mutateAsync({ id: draft.of.id, ...draftInput(draft) })
          : await create.mutateAsync(draftInput(draft));
        start(null);
        return kept;
      } catch (error) {
        setRefusal(toRpcError(error));
        return null;
      }
    },
  };
}

export interface SnmpLoginBoxProps {
  state: SnmpDraftState;
  onKept: (login: Credential) => void;
  /** Left out when there is no going back: no other login to choose. */
  onCancel?: () => void;
  /** How many other devices ask with the login being changed. */
  usedElsewhere?: number;
}

export function SnmpLoginBox({ state, onKept, onCancel, usedElsewhere = 0 }: SnmpLoginBoxProps) {
  const { draft, problem, refusal } = state;
  if (!draft) return null;

  const has = draft.of?.snmp;
  const said = (field: DraftProblem['field']) =>
    problem?.field === field ? problem.message : undefined;
  const nameTaken = refusal?.code === 'conflict' ? refusal.message : undefined;
  const authenticated = draft.auth_protocol !== '';

  return (
    <div className={styles.inline} role="group" aria-label={draft.of ? 'Change this SNMP login' : 'New SNMP login'}>
      <div className={styles.inlineHead}>
        <h5 className={styles.inlineTitle}>
          {draft.of ? `Change “${draft.of.name}”` : 'New SNMP login'}
        </h5>
        <span className={styles.testHint}>
          {draft.of
            ? 'What is stored is not shown. What you leave empty stays as it is.'
            : 'Kept in the vault and never shown again. Other devices can use it too.'}
        </span>
      </div>

      <div className={styles.pair}>
        <Field label="Version">
          <Select
            value={draft.version}
            options={VERSIONS}
            onChange={(event) => state.edit({ version: event.target.value as SnmpVersion })}
          />
        </Field>
        {!draft.of && (
          <Field label="Name" error={said('name') ?? nameTaken}>
            <Input
              value={draft.name}
              onChange={(event) => state.edit({ name: event.target.value })}
            />
          </Field>
        )}
      </div>

      {draft.version === 'v3' ? (
        <>
          <Field
            label="User"
            hint="Its name and its passphrases have to be the ones set on the device."
            error={said('user')}
          >
            <Input
              mono
              autoComplete="off"
              spellCheck={false}
              value={draft.user}
              onChange={(event) => state.edit({ user: event.target.value })}
            />
          </Field>
          <div className={styles.pair}>
            <Field label="Authentication">
              <Select
                value={draft.auth_protocol}
                options={AUTH}
                onChange={(event) => state.edit({ auth_protocol: event.target.value })}
              />
            </Field>
            <Field
              label="Authentication passphrase"
              hint={authenticated ? secretHint(has?.has_auth_password) : undefined}
              error={said('auth_password')}
            >
              <SecretInput
                disabled={!authenticated}
                value={draft.auth_password}
                onChange={(auth_password) => state.edit({ auth_password })}
              />
            </Field>
          </div>
          <div className={styles.pair}>
            <Field
              label="Privacy"
              hint={authenticated ? undefined : 'Only together with authentication.'}
            >
              <Select
                disabled={!authenticated}
                value={authenticated ? draft.priv_protocol : ''}
                options={PRIVACY}
                onChange={(event) => state.edit({ priv_protocol: event.target.value })}
              />
            </Field>
            <Field
              label="Privacy passphrase"
              hint={
                authenticated && draft.priv_protocol !== ''
                  ? secretHint(has?.has_priv_password)
                  : undefined
              }
              error={said('priv_password')}
            >
              <SecretInput
                disabled={!authenticated || draft.priv_protocol === ''}
                value={draft.priv_password}
                onChange={(priv_password) => state.edit({ priv_password })}
              />
            </Field>
          </div>
        </>
      ) : (
        <Field
          label="Community"
          hint={
            has?.has_community
              ? 'One is stored. Type another to replace it.'
              : 'Exactly as on the device, capitals included. A device that is asked with a wrong one stays silent.'
          }
          error={said('community')}
        >
          <SecretInput
            value={draft.community}
            onChange={(community) => state.edit({ community })}
          />
        </Field>
      )}

      {usedElsewhere > 0 && (
        <p className={styles.testHint}>
          {usedElsewhere === 1
            ? 'One other device uses this login and is asked with what you change here.'
            : `${formatCount(usedElsewhere)} other devices use this login and are asked with what you change here.`}
        </p>
      )}
      {refusal && !nameTaken && (
        <p className={styles.error} role="alert">
          {refusal.message}
        </p>
      )}

      <div className={styles.inlineActions}>
        {onCancel && (
          <Button size="sm" onClick={onCancel}>
            Cancel
          </Button>
        )}
        <Button
          size="sm"
          variant="primary"
          icon={KeyRound}
          loading={state.saving}
          onClick={() => {
            void state.keep().then((kept) => {
              if (kept) onKept(kept);
            });
          }}
        >
          {draft.of ? 'Save the change' : 'Save this login'}
        </Button>
      </div>
    </div>
  );
}

function secretHint(stored: boolean | undefined): ReactNode {
  return stored ? 'One is stored. Type another to replace it.' : 'At least 8 characters.';
}

interface SecretInputProps {
  value: string;
  onChange: (value: string) => void;
  disabled?: boolean;
}

/**
 * A secret while it is typed, with the eye to look at it: a community with a
 * slip in it is answered by silence, never by "wrong community".
 */
export function SecretInput({ value, onChange, disabled = false }: SecretInputProps) {
  const [visible, setVisible] = useState(false);
  return (
    <Input
      mono
      disabled={disabled}
      type={visible ? 'text' : 'password'}
      autoComplete="new-password"
      spellCheck={false}
      value={value}
      onChange={(event) => onChange(event.target.value)}
      trailing={
        <button
          type="button"
          className={styles.reveal}
          disabled={disabled}
          aria-label={visible ? 'Hide what you typed' : 'Show what you typed'}
          aria-pressed={visible}
          onClick={() => setVisible(!visible)}
        >
          {visible ? <EyeOff size={14} /> : <Eye size={14} />}
        </button>
      }
    />
  );
}
