/**
 * Changing many devices at once. Every field is "leave as it is" until its
 * checkbox is ticked, and the dialog says, before anything happens, exactly
 * what will change and on how many devices.
 */

import { Plus } from 'lucide-react';
import { useRef, useState, type ReactNode } from 'react';
import { useRpc, useRpcMutation } from '@/api/hooks';
import type {
  BulkUpdateResult,
  Credential,
  DeviceBulkUpdateParams,
  DeviceRow,
  ProfileList,
} from '@/api/types/core';
import { Button } from '@/design/Button';
import { Checkbox } from '@/design/Checkbox';
import { Combobox } from '@/design/Combobox';
import { Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Select } from '@/design/Select';
import { TagInput } from '@/design/TagInput';
import { toast } from '@/design/Toast';
import { commandLineTypes } from '@/lib/deviceTypes';
import { formatCount, plural } from '@/lib/format';
import {
  consequences,
  describe,
  editProblems,
  namesOf,
  NOTHING,
  paramsOf,
  type Edits,
} from './bulk';
import { draftTouched, holdsSnmp, INTERVAL_S, SNMP_PORT, snmpWords } from './monitoring';
import { CHOICE, SnmpLoginBox, useFocusFollows, useSnmpDraft } from './SnmpLogin';
import styles from './BulkEditDialog.module.css';

type TextKey = 'site' | 'role' | 'profile' | 'credential_id' | 'snmp_credential_id' | 'snmp_port';
type FlagKey = 'monitor_enabled' | 'monitor_snmp' | 'protected';

interface ArmedRowProps {
  label: string;
  armed: boolean;
  onArm: (armed: boolean) => void;
  /** What is wrong with the value, said under it, and the id it is said with. */
  error?: { id: string; message: string | undefined };
  children: ReactNode;
}

function ArmedRow({ label, armed, onArm, error, children }: ArmedRowProps) {
  return (
    <div className={styles.row}>
      <Checkbox checked={armed} onChange={(event) => onArm(event.target.checked)}>
        {label}
      </Checkbox>
      <div className={styles.control} data-off={!armed}>
        {children}
        {armed && error?.message && (
          <p id={error.id} className={styles.error} role="alert">
            {error.message}
          </p>
        )}
      </div>
    </div>
  );
}

export interface BulkEditDialogProps {
  open: boolean;
  onClose: () => void;
  ids: readonly string[];
}

export function BulkEditDialog({ open, onClose, ids }: BulkEditDialogProps) {
  return open ? <OpenDialog onClose={onClose} ids={ids} /> : null;
}

/** Stands for a login that has no id yet. */
const TYPED = 'typed';

/** Mounted anew every time it is opened: what was ticked last time is not ticked now. */
function OpenDialog({ onClose, ids }: Omit<BulkEditDialogProps, 'open'>) {
  const [edits, setEdits] = useState<Edits>(NOTHING);

  const credentials = useRpc<Credential[]>('credentials.list', undefined, {
    invalidateOn: ['credentials.changed'],
  });
  const profiles = useRpc<ProfileList>('profiles.list');
  const devices = useRpc<DeviceRow[]>('devices.list', undefined, {
    invalidateOn: ['devices.changed'],
  });
  const snmp = useSnmpDraft(credentials.data ?? []);
  const form = useRef<HTMLDivElement>(null);
  useFocusFollows(snmp.draft !== null, form);
  const bulk = useRpcMutation<BulkUpdateResult, DeviceBulkUpdateParams>('devices.bulk_update', {
    invalidates: ['devices.'],
    errorToast: 'The devices were not changed',
  });

  const profileName = (id: string) =>
    profiles.data?.profiles.find((profile) => profile.id === id)?.name ?? id;
  /** A login that is being typed for them: it is kept when the edit is applied. */
  const typed =
    snmp.draft && edits.snmp_credential_id !== null && draftTouched(snmp.draft) ? snmp.draft : null;
  const credentialName = (id: string) =>
    typed && id === TYPED
      ? typed.name.trim()
      : (credentials.data?.find((credential) => credential.id === id)?.name ?? id);

  const armText = (key: TextKey, armed: boolean) =>
    setEdits((state) => ({ ...state, [key]: armed ? '' : null }));
  const armFlag = (key: FlagKey, armed: boolean) =>
    setEdits((state) => ({ ...state, [key]: armed ? true : null }));

  const changes = describe(
    typed ? { ...edits, snmp_credential_id: TYPED } : edits,
    profileName,
    credentialName,
  );
  const wrong = editProblems(edits);
  const size = plural(ids.length, 'device');
  const selected = (devices.data ?? []).filter(({ id }) => ids.includes(id));
  // Nothing is said about what the devices will lack until the logins are known.
  const { simulated, unreadable, nobody } = consequences(selected, edits, credentials.data ?? []);
  const lacking = credentials.data && !typed ? unreadable : [];

  const apply = async () => {
    let sent = edits;
    // A login that was typed and not kept yet is what the devices are to be
    // asked with; leaving it behind would switch them on with nothing.
    if (typed) {
      const kept = await snmp.keep();
      if (!kept) return;
      sent = { ...edits, snmp_credential_id: kept.id };
      setEdits(sent);
    }
    try {
      const result = await bulk.mutateAsync(paramsOf(ids, sent));
      toast.success(`Changed ${plural(result.count, 'device')}`, {
        description:
          result.without_snmp > 0
            ? `The SNMP settings of ${plural(result.without_snmp, 'simulated device')} stay as they are.`
            : undefined,
      });
      onClose();
    } catch {
      // Told as a toast; nothing was changed, and what was ticked is still here.
    }
  };

  return (
    <Dialog
      open
      onClose={onClose}
      size="lg"
      title={`Edit ${size}`}
      description="Only the fields you tick are changed; everything else is left exactly as it is."
      dismissible={!bulk.isPending}
      footer={
        <>
          <Button onClick={onClose} disabled={bulk.isPending}>
            Cancel
          </Button>
          <Button
            variant="primary"
            loading={bulk.isPending || snmp.saving}
            disabled={changes.length === 0 || Object.keys(wrong).length > 0}
            onClick={() => void apply()}
          >
            Apply to {size}
          </Button>
        </>
      }
    >
      <div className={styles.form} ref={form}>
        <ArmedRow label="Site" armed={edits.site !== null} onArm={(armed) => armText('site', armed)}>
          <Input
            aria-label="Site"
            disabled={edits.site === null}
            value={edits.site ?? ''}
            placeholder="Leave empty to clear it"
            onChange={(event) => setEdits({ ...edits, site: event.target.value })}
          />
        </ArmedRow>

        <ArmedRow label="Role" armed={edits.role !== null} onArm={(armed) => armText('role', armed)}>
          <Input
            aria-label="Role"
            disabled={edits.role === null}
            value={edits.role ?? ''}
            placeholder="Leave empty to clear it"
            onChange={(event) => setEdits({ ...edits, role: event.target.value })}
          />
        </ArmedRow>

        <ArmedRow
          label="Device type"
          armed={edits.profile !== null}
          onArm={(armed) => armText('profile', armed)}
        >
          <Combobox
            aria-label="Device type"
            disabled={edits.profile === null}
            options={[
              { value: '', label: 'Detect automatically' },
              ...commandLineTypes(profiles.data?.profiles).map((profile) => ({
                value: profile.id,
                label: profile.name,
                description: profile.id,
              })),
            ]}
            value={edits.profile}
            onChange={(value) => setEdits({ ...edits, profile: value ?? '' })}
          />
        </ArmedRow>

        <ArmedRow
          label="Credential"
          armed={edits.credential_id !== null}
          onArm={(armed) => armText('credential_id', armed)}
        >
          <Combobox
            aria-label="Credential"
            disabled={edits.credential_id === null}
            options={[
              { value: '', label: 'No credential' },
              ...(credentials.data ?? []).map((credential) => ({
                value: credential.id,
                label: credential.name,
                description: credential.username || 'no user name',
              })),
            ]}
            value={edits.credential_id}
            onChange={(value) => setEdits({ ...edits, credential_id: value ?? '' })}
          />
        </ArmedRow>

        <ArmedRow
          label="Monitoring"
          armed={edits.monitor_enabled !== null}
          onArm={(armed) => armFlag('monitor_enabled', armed)}
        >
          <Select
            aria-label="Monitoring"
            disabled={edits.monitor_enabled === null}
            value={edits.monitor_enabled === false ? 'off' : 'on'}
            options={[
              { value: 'on', label: 'Monitored' },
              { value: 'off', label: 'Not monitored' },
            ]}
            onChange={(event) =>
              setEdits({ ...edits, monitor_enabled: event.target.value === 'on' })
            }
          />
        </ArmedRow>

        {nobody.length > 0 && (
          <p className={styles.nothing}>
            {`${namesOf(nobody)} ${nobody.length === 1 ? 'has' : 'have'} no address, so there is nobody to ask: ${nobody.length === 1 ? 'it stays' : 'they stay'} unwatched.`}
          </p>
        )}

        <ArmedRow
          label="SNMP"
          armed={edits.monitor_snmp !== null}
          onArm={(armed) => armFlag('monitor_snmp', armed)}
        >
          <Select
            aria-label="SNMP"
            disabled={edits.monitor_snmp === null}
            value={edits.monitor_snmp === false ? 'off' : 'on'}
            options={[
              { value: 'on', label: 'Read counters and health over SNMP' },
              { value: 'off', label: 'Do not ask over SNMP' },
            ]}
            onChange={(event) => setEdits({ ...edits, monitor_snmp: event.target.value === 'on' })}
          />
        </ArmedRow>

        <ArmedRow
          label="SNMP login"
          armed={edits.snmp_credential_id !== null}
          onArm={(armed) => {
            armText('snmp_credential_id', armed);
            if (!armed) snmp.close();
          }}
        >
          <div className={styles.withButton}>
            <Combobox
              {...CHOICE}
              aria-label="SNMP login"
              disabled={edits.snmp_credential_id === null}
              options={[
                { value: '', label: 'The credential each device logs in with' },
                ...(credentials.data ?? []).filter(holdsSnmp).map((login) => ({
                  value: login.id,
                  label: login.name,
                  description: snmpWords(login),
                })),
              ]}
              value={edits.snmp_credential_id}
              onChange={(value) => setEdits({ ...edits, snmp_credential_id: value ?? '' })}
              emptyText="No login with a community or a version 3 user"
            />
            <Button
              icon={Plus}
              disabled={edits.snmp_credential_id === null || snmp.draft !== null}
              onClick={snmp.openNew}
            >
              New…
            </Button>
          </div>
        </ArmedRow>
        {snmp.draft && edits.snmp_credential_id !== null && (
          <SnmpLoginBox
            state={snmp}
            onKept={(login) => setEdits({ ...edits, snmp_credential_id: login.id })}
            onCancel={snmp.close}
          />
        )}
        {/* Here and not at the end of the form, which can be below the fold. */}
        {lacking.length > 0 && (
          <p className={styles.caution} role="status">
            {`${plural(lacking.length, 'device')} would be switched on for SNMP and have no login to be asked with: ${namesOf(lacking)}. Choose an SNMP login for ${lacking.length === 1 ? 'it' : 'them'} here.`}
          </p>
        )}
        {simulated.length > 0 && (
          <p className={styles.nothing}>
            {simulated.length === 1 && ids.length > 1
              ? 'One of them is simulated and has no SNMP: its settings for it stay as they are.'
              : ids.length === 1
                ? 'It is simulated and has no SNMP: its settings for it stay as they are.'
                : `${simulated.length === ids.length ? 'All' : formatCount(simulated.length)} of them are simulated and have no SNMP: their settings for it stay as they are.`}
          </p>
        )}

        <ArmedRow
          label="SNMP port"
          armed={edits.snmp_port !== null}
          onArm={(armed) => armText('snmp_port', armed)}
          error={{ id: 'bulk-snmp-port', message: wrong.snmp_port }}
        >
          <Input
            aria-label="SNMP port"
            aria-describedby={wrong.snmp_port ? 'bulk-snmp-port' : undefined}
            mono
            inputMode="numeric"
            disabled={edits.snmp_port === null}
            invalid={wrong.snmp_port !== undefined}
            value={edits.snmp_port ?? ''}
            placeholder={String(SNMP_PORT)}
            onChange={(event) => setEdits({ ...edits, snmp_port: event.target.value })}
          />
        </ArmedRow>

        <ArmedRow
          label="Ask every"
          armed={edits.interval_s !== null}
          onArm={(armed) =>
            setEdits((state) => ({ ...state, interval_s: armed ? String(INTERVAL_S) : null }))
          }
          error={{ id: 'bulk-interval', message: wrong.interval_s }}
        >
          <Input
            aria-label="Ask every"
            aria-describedby={wrong.interval_s ? 'bulk-interval' : undefined}
            mono
            inputMode="numeric"
            disabled={edits.interval_s === null}
            invalid={wrong.interval_s !== undefined}
            value={edits.interval_s ?? ''}
            placeholder={String(INTERVAL_S)}
            trailing="s"
            onChange={(event) => setEdits({ ...edits, interval_s: event.target.value })}
          />
        </ArmedRow>

        <ArmedRow
          label="Protected"
          armed={edits.protected !== null}
          onArm={(armed) => armFlag('protected', armed)}
        >
          <Select
            aria-label="Protected"
            disabled={edits.protected === null}
            value={edits.protected === false ? 'no' : 'yes'}
            options={[
              { value: 'yes', label: 'Protected from automation' },
              { value: 'no', label: 'Not protected' },
            ]}
            onChange={(event) => setEdits({ ...edits, protected: event.target.value === 'yes' })}
          />
        </ArmedRow>

        <div className={styles.tags}>
          <Field label="Add tags" hint="Added to whatever each device already has.">
            <TagInput
              value={edits.add_tags}
              onChange={(tags) => setEdits({ ...edits, add_tags: tags })}
              placeholder="critical"
            />
          </Field>
          <Field label="Remove tags" hint="Ignored on devices that do not have them.">
            <TagInput
              value={edits.remove_tags}
              onChange={(tags) => setEdits({ ...edits, remove_tags: tags })}
              placeholder="legacy"
            />
          </Field>
        </div>

        {changes.length > 0 ? (
          <p className={styles.summary}>
            This will {changes.join(', ')} on {size}.
          </p>
        ) : (
          <p className={styles.nothing}>Tick a field to change it. Nothing is changed yet.</p>
        )}
      </div>
    </Dialog>
  );
}
