/**
 * The way back into a locked vault, on every page (`docs/dev/spec-way-back-in.md`).
 *
 * A vault with a master password is locked after every start. While it is,
 * this asks for the password over whatever page is open; "Carry on without
 * it" leaves the band (`VaultBand`) in its place. Both follow `vault.changed`,
 * so the password entered on one screen lets everybody in.
 */

import { useQueryClient } from '@tanstack/react-query';
import { ArrowBigUpDash, Eye, EyeOff, LockOpen } from 'lucide-react';
import { useEffect, useId, useRef, useState, type KeyboardEvent, type MouseEvent, type SyntheticEvent } from 'react';
import { useEvent, useRpcMutation } from '@/api/hooks';
import type { VaultRefusal, VaultStatus, VaultUnlockParams } from '@/api/types/core';
import { registerCommand } from '@/app/CommandPalette/commands';
import { Button, IconButton } from '@/design/Button';
import { Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { Icon } from '@/design/Icon';
import { Input } from '@/design/Input';
import { toast } from '@/design/Toast';
import { useNow } from '@/lib/useNow';
import { Firing } from './Firing';
import { carryOnWithout, openVaultGate, useGate, useStandstill, useVault, useVaultGate } from './gate';
import styles from './VaultGate.module.css';

export function VaultGate() {
  const gate = useGate();
  const queryClient = useQueryClient();

  // Everything is asked for again, on every screen. What failed while the
  // vault was locked works now: a page that keeps showing "the vault is
  // locked" sends people looking for a second lock. And once it is locked,
  // channels, schedules and forwarders are rows that wait.
  useEvent<VaultStatus>('vault.changed', () => void queryClient.invalidateQueries());

  // The desktop shell's: no window was on the screen, the system said that
  // the vault is locked, and somebody clicked on that (`src/locked.rs`).
  useEvent('shell.ask_for_password', openVaultGate);

  // The result of a test, or a row, can be older than the vault's state: its
  // button to the password must not be one that does nothing.
  const sought = useVaultGate((state) => state.sought);
  const state = useVault().data?.state;
  useEffect(() => {
    if (!sought || state === undefined) return;
    useVaultGate.setState({ sought: false });
    if (state === 'locked') return;
    toast.info('The vault is unlocked already', { description: 'What did not work without it can be tried again.' });
  }, [sought, state]);

  const passed = gate?.state === 'passed';
  useEffect(() => {
    if (!passed) return;
    return registerCommand({
      id: 'vault.unlock',
      title: 'Unlock the vault…',
      group: 'Security',
      keywords: ['master password', 'credentials', 'locked'],
      icon: LockOpen,
      run: openVaultGate,
    });
  }, [passed]);

  if (gate?.state !== 'asking') return null;
  // A lock of its own for every time it is locked: nothing typed for the one
  // before is still there.
  return <Question key={gate.since} since={gate.since} />;
}

const NOT_IT = 'That is not the master password.';

function refusalOf(details: unknown): Partial<VaultRefusal> {
  return typeof details === 'object' && details !== null ? (details as Partial<VaultRefusal>) : {};
}

function Question({ since }: { since: number }) {
  const formId = useId();
  const field = useRef<HTMLInputElement>(null);
  const [password, setPassword] = useState('');
  const [visible, setVisible] = useState(false);
  const [capsLock, setCapsLock] = useState(false);
  /** From when to when the engine lets the next try wait, after several wrong ones. */
  const [wait, setWait] = useState({ from: 0, until: 0 });
  const standstill = useStandstill();
  const foreign = useVault().data?.problem === 'foreign_key';
  const now = useNow(1000);

  const unlock = useRpcMutation<VaultStatus, VaultUnlockParams>('vault.unlock', {
    invalidates: ['vault.'],
    successToast: 'Unlocked. What waited for it goes on by itself.',
    errorToast: false,
  });
  const refusal = refusalOf(unlock.error?.details);
  const seconds = Math.ceil((wait.until - Math.max(now, wait.from)) / 1000);

  const submit = (event: SyntheticEvent) => {
    event.preventDefault();
    if (password === '' || unlock.isPending) return;
    unlock.mutate(
      { password },
      {
        onError: (error) => {
          const from = Date.now();
          setWait({ from, until: from + (refusalOf(error.details).retry_in_ms ?? 0) });
          // Selected, so that typing it again replaces it.
          field.current?.focus();
          field.current?.select();
        },
      },
    );
  };

  const watchCapsLock = (event: KeyboardEvent | MouseEvent) => setCapsLock(event.getModifierState('CapsLock'));

  return (
    <Dialog
      open
      onClose={() => carryOnWithout(since)}
      // It comes by itself, and often to a window somebody is about to click
      // to bring it to the front.
      closeOnPressOutside={false}
      // A form that an address opens comes up after it, and waits for it.
      front
      size="sm"
      title="Unlock Nocturne"
      description={
        // There may never have been a master password, and nobody finds out
        // from a question for one that the file is the wrong one.
        foreign
          ? `The file vault.key belongs to another vault: it opens none of the passwords stored here. Put the right one back in its place, then enter its master password, or anything if it has none. Until then, ${standstill}.`
          : `Its stored passwords are behind a master password. Until it is entered, ${standstill}.`
      }
      footer={
        <>
          <Button onClick={() => carryOnWithout(since)}>Carry on without it</Button>
          <Button type="submit" form={formId} variant="primary" icon={LockOpen} loading={unlock.isPending} disabled={password === ''}>
            Unlock
          </Button>
        </>
      }
    >
      <form id={formId} className={styles.form} onSubmit={submit}>
        <Firing onShow={() => carryOnWithout(since)} />
        <Field
          label="Master password"
          error={unlock.error ? (refusal.reason === 'wrong_password' ? NOT_IT : unlock.error.message) : undefined}
        >
          <Input
            ref={field}
            data-autofocus
            name="password"
            type={visible ? 'text' : 'password'}
            autoComplete="current-password"
            autoCapitalize="off"
            spellCheck={false}
            value={password}
            onChange={(event) => setPassword(event.target.value)}
            onKeyDown={watchCapsLock}
            onKeyUp={watchCapsLock}
            onClick={watchCapsLock}
            onBlur={() => setCapsLock(false)}
            trailing={
              <IconButton
                icon={visible ? EyeOff : Eye}
                size="sm"
                tooltip={false}
                aria-label={visible ? 'Hide the password' : 'Show the password'}
                aria-pressed={visible}
                onClick={() => setVisible(!visible)}
              />
            }
          />
        </Field>
        <div className={styles.signs}>
          <p className={styles.sign} role="status">
            {capsLock && (
              <>
                <Icon icon={ArrowBigUpDash} size={14} /> Caps Lock is on
              </>
            )}
          </p>
          {seconds > 0 && (
            <p className={styles.wait}>{`After that many wrong tries the next one is looked at in ${seconds} s.`}</p>
          )}
        </div>
      </form>
    </Dialog>
  );
}
