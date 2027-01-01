/**
 * How a device is watched: what is switched on, the login SNMP asks with, on
 * which port and how often. The same fields whether Nocturne also logs in to
 * the device or only watches it — for one that is only watched they are the
 * only place a login can be given at all.
 */

import { Pencil, Plus } from 'lucide-react';
import { useRef, type ReactNode } from 'react';
import type { Credential, DeviceRow } from '@/api/types/core';
import { Button } from '@/design/Button';
import { Combobox } from '@/design/Combobox';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Switch } from '@/design/Switch';
import type { DeviceForm, FormField } from './form';
import {
  hasInterval,
  hasNobody,
  INTERVAL_S,
  isWatched,
  loginProblem,
  snmpChoice,
  snmpLogin,
  snmpLoginOptions,
  SNMP_PORT,
  wayProblem,
} from './monitoring';
import { NamedButton } from './NamedButton';
import { CHOICE, SnmpLoginBox, useFocusFollows, type SnmpDraftState } from './SnmpLogin';
import styles from './DeviceDrawer.module.css';

export interface MonitoringFieldsProps {
  form: DeviceForm;
  onChange: (patch: Partial<DeviceForm>) => void;
  /** What is said at a field that keeps the form from being saved. */
  said: (field: FormField) => ReactNode;
  /** Null until they have been read. */
  logins: readonly Credential[] | null;
  /** Why they could not be read. */
  loginsError?: string;
  draft: SnmpDraftState;
  /** A device of a lab: it has no agent to ask. */
  simulated: boolean;
  /** Every other device, for who else uses a login that is changed here. */
  others: readonly DeviceRow[];
  /** The form was opened to look at this part of it. */
  autoFocus: boolean;
}

/** How many of `devices` are asked over SNMP with `login`. */
export function askedWith(devices: readonly DeviceRow[], login: Credential): number {
  return devices.filter(
    ({ monitor, credential_id }) =>
      monitor.snmp && (monitor.snmp_credential_id || credential_id) === login.id,
  ).length;
}

export function MonitoringFields({
  form,
  onChange,
  said,
  logins,
  loginsError,
  draft,
  simulated,
  others,
  autoFocus,
}: MonitoringFieldsProps) {
  const under = useRef<HTMLDivElement>(null);
  useFocusFollows(draft.draft !== null, under);

  const nobody = hasNobody(form);
  const off = !isWatched(form);
  const known = logins ?? [];
  const missing = logins ? loginProblem(form, known) : null;
  const wrong = said('monitor.snmp_credential_id');
  const current = snmpLogin(form, known);
  const kept = known.find((login) => login.id === form.snmp_credential_id);
  const unreachable = simulated ? null : wayProblem(form);

  // Opened to look at this part: at the login where one can be chosen, else at
  // the first switch, which is what has to be on before anything else is.
  const focusLogin =
    autoFocus && !off && form.monitor_snmp && !simulated && draft.draft === null;

  return (
    <div className={styles.switches}>
      <div className={styles.switchRow}>
        <Switch
          data-autofocus={(autoFocus && !focusLogin) || undefined}
          checked={!off}
          disabled={nobody}
          onChange={(event) => onChange({ monitor_enabled: event.target.checked })}
        >
          Monitor this device
        </Switch>
        <p className={styles.switchHint}>
          {nobody
            ? 'It has no address, so there is nobody to ask.'
            : 'Check regularly that it answers, and keep its history.'}
        </p>
      </div>

      <div className={styles.switchRow}>
        <Switch
          checked={form.monitor_icmp}
          disabled={off}
          onChange={(event) => onChange({ monitor_icmp: event.target.checked })}
        >
          Reachability by ping
        </Switch>
      </div>

      <div className={styles.switchRow}>
        <Switch
          checked={form.monitor_snmp}
          // It can still be switched off where it can never work.
          disabled={off || (simulated && !form.monitor_snmp)}
          onChange={(event) => {
            const on = event.target.checked;
            onChange({ monitor_snmp: on });
            // Nothing to choose from: ask for one straight away.
            if (!on || !logins || draft.draft) return;
            if (snmpLoginOptions(form, logins).every((option) => option.disabled)) draft.openNew();
          }}
        >
          Interface counters and health over SNMP
        </Switch>
        <p className={styles.switchHint}>
          {simulated
            ? 'A simulated device has no SNMP agent. Its ports are read through its command line.'
            : form.transport === 'none'
              ? 'Traffic and errors on every port, processor and memory. The device has to have SNMP switched on.'
              : 'Lighter than logging in, and it can be asked more often. Without it Nocturne logs in every few minutes to read the ports.'}
        </p>
      </div>

      {form.monitor_snmp && !simulated && (
        <div className={styles.under} ref={under}>
          {draft.draft && (
            <SnmpLoginBox
              state={draft}
              onKept={(login) => {
                // A change is made to the login that is chosen already.
                if (!draft.draft?.of) onChange({ snmp_credential_id: login.id });
              }}
              onCancel={draft.close}
              usedElsewhere={draft.draft.of ? askedWith(others, draft.draft.of) : 0}
            />
          )}
          {draft.draft === null && (
            <Field
              label="SNMP login"
              hint={
                loginsError ?? missing ?? 'The community or version 3 user the device answers to.'
              }
              error={wrong}
            >
              <Combobox
                {...CHOICE}
                data-autofocus={focusLogin || undefined}
                disabled={off}
                options={snmpLoginOptions(form, known)}
                value={snmpChoice(form, known)}
                onChange={(value) => onChange({ snmp_credential_id: value ?? '' })}
                placeholder={logins === null ? '' : 'Choose a login'}
                emptyText={
                  logins === null
                    ? 'The logins are being read'
                    : 'No login with a community or a version 3 user'
                }
              />
            </Field>
          )}

          {draft.draft === null && (
            <div className={styles.inlineActions}>
              <Button size="sm" icon={Plus} disabled={off} onClick={draft.openNew}>
                New SNMP login…
              </Button>
              {current && (
                <NamedButton
                  size="sm"
                  variant="ghost"
                  icon={Pencil}
                  disabled={off}
                  onClick={() => draft.openChange(current)}
                >
                  Change “{current.name}”…
                </NamedButton>
              )}
            </div>
          )}

          {unreachable && (
            <p className={styles.caution} role="note">
              {unreachable}
            </p>
          )}
        </div>
      )}

      {!form.monitor_snmp && kept && !simulated && (
        <div className={styles.under}>
          <p className={styles.kept}>
            <span>It keeps the SNMP login “{kept.name}” for when this is switched on again.</span>
            <Button size="sm" variant="ghost" onClick={() => onChange({ snmp_credential_id: '' })}>
              Forget it
            </Button>
          </p>
        </div>
      )}

      {hasInterval(form) && (
        <div className={styles.under}>
          <div className={styles.pair}>
            {form.monitor_snmp && !simulated && (
              <Field
                label="SNMP port"
                hint="161, unless it was changed on the device."
                error={said('monitor.snmp_port')}
              >
                <Input
                  mono
                  inputMode="numeric"
                  disabled={off}
                  value={form.snmp_port}
                  placeholder={String(SNMP_PORT)}
                  onChange={(event) => onChange({ snmp_port: event.target.value })}
                />
              </Field>
            )}
            <Field
              label="Ask every"
              hint={
                form.monitor_icmp && form.monitor_snmp && !simulated
                  ? 'In seconds, by ping and SNMP alike: from 5 to a day.'
                  : 'In seconds: from 5 to a day.'
              }
              error={said('monitor.interval_s')}
            >
              <Input
                mono
                inputMode="numeric"
                disabled={off}
                value={form.interval_s}
                placeholder={String(INTERVAL_S)}
                trailing="s"
                onChange={(event) => onChange({ interval_s: event.target.value })}
              />
            </Field>
          </div>
        </div>
      )}

      <div className={styles.switchRow}>
        <Switch
          checked={form.protected}
          onChange={(event) => onChange({ protected: event.target.checked })}
        >
          Protected
        </Switch>
        <p className={styles.switchHint}>
          Nothing automated and nothing the assistant proposes is applied to it without a person
          approving that change.
        </p>
      </div>
    </div>
  );
}
