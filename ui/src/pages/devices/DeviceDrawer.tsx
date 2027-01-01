/**
 * Adding a device, and editing one. The same form either way: what Nocturne
 * needs to reach the device, who it logs in as, how it is watched, and where
 * the device belongs.
 *
 * **Check it works** is the moment a user decides whether to trust the
 * product, so it is here rather than two screens away. `devices.test` works on
 * a device that exists, so what was typed is saved first; the button says so.
 * It asks what is switched on: the command line, SNMP, or both, and a device
 * that has neither is pinged.
 */

import { KeyRound, Plug, Plus, Radio } from 'lucide-react';
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Link } from 'react-router';
import { toRpcError, type RpcError } from '@/api/errors';
import { useHasMethod, useRpc, useRpcMutation } from '@/api/hooks';
import type {
  ConnectionTest,
  Credential,
  CredentialInput,
  DeviceInput,
  DeviceRow,
  DeviceUpdateParams,
  ProfileList,
  Transport,
} from '@/api/types/core';
import { destination } from '@/app/destinations';
import { isBehindTheVault } from '@/app/wayBackIn';
import { Button } from '@/design/Button';
import { Combobox, type ComboboxOption } from '@/design/Combobox';
import { confirm } from '@/design/Dialog';
import { Drawer } from '@/design/Drawer';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Select } from '@/design/Select';
import { TagInput } from '@/design/TagInput';
import { toast } from '@/design/Toast';
import { commandLineTypes } from '@/lib/deviceTypes';
import { Quoted } from '@/pages/config/Quoted';
import { defaultPort, TRANSPORT_LABEL, TRANSPORT_OPTIONS } from './device';
import {
  BLANK,
  fromDevice,
  keptLogin,
  merge,
  problemsOf,
  sameForm,
  toInput,
  unreadable,
  usable,
  type DeviceForm,
  type FormField,
} from './form';
import {
  checkOf,
  draftTouched,
  hasNobody,
  loginProblem,
  monitoredOf,
  ownName,
  snmpChoice,
  type Check,
} from './monitoring';
import { MonitoringFields } from './MonitoringFields';
import { PingAnswer, usePing } from './Ping';
import { bringIntoSight } from './sight';
import { LoginRefused, useSnmpDraft } from './SnmpLogin';
import { TestResult, TestResultPending } from './TestResult';
import styles from './DeviceDrawer.module.css';

/** The parts of the form a link can open it at. */
export type DeviceFormPart = 'monitoring';

export interface DeviceDrawerProps {
  open: boolean;
  onClose: () => void;
  /** The device being edited, or null to add a new one. */
  device: DeviceRow | null;
  /** Every device, for the jump-host list. */
  devices: readonly DeviceRow[];
  /** Opens the form at one part of it, for a problem that is put right there. */
  at?: DeviceFormPart;
  /** Called with the id of a device that was just created. */
  onCreated?: (device: DeviceRow) => void;
}

/**
 * Mounted anew for every device and every time it is opened, so a second "Add
 * device" never shows the previous device's details.
 */
export function DeviceDrawer({ open, device, ...rest }: DeviceDrawerProps) {
  return open ? <OpenDrawer key={device?.id ?? 'new'} device={device} {...rest} /> : null;
}

/** A login for the command line that is being typed. */
type LoginDraft = Pick<CredentialInput, 'name' | 'username' | 'password'>;

/** The parameters whose refusal has a place of its own in the form. */
const FIELDS: readonly FormField[] = [
  'name',
  'address',
  'port',
  'credential_id',
  'jump_device_id',
  'monitor.snmp_credential_id',
];

/** The field a refusal is about, or null when it is about none of them. */
function fieldOf(refusal: RpcError | null): FormField | null {
  if (!refusal) return null;
  if (refusal.code === 'conflict') return 'name';
  const { field: named } = (refusal.details ?? {}) as { field?: unknown };
  return FIELDS.find((field) => field === named) ?? null;
}

/** The later of what is known about a device. */
function newer(a: DeviceRow | null, b: DeviceRow | null | undefined): DeviceRow | null {
  if (!a || !b || a.id !== b.id) return a;
  return b.updated_at > a.updated_at ? b : a;
}

function OpenDrawer({
  onClose,
  device,
  devices,
  at,
  onCreated,
}: Omit<DeviceDrawerProps, 'open'>) {
  /** The device as it is stored, once there is one: an added one after its first save. */
  const [stored, setStored] = useState<DeviceRow | null>(device);
  const [form, setForm] = useState<DeviceForm>(() => (device ? fromDevice(device) : BLANK));
  /** Whether somebody tried to save: what is missing is not held against them before that. */
  const [tried, setTried] = useState(false);
  const [refusal, setRefusal] = useState<RpcError | null>(null);
  const [test, setTest] = useState<{ result: ConnectionTest; login: boolean } | null>(null);
  const [newLogin, setNewLogin] = useState<LoginDraft | null>(null);
  /** Whether somebody tried to keep that login, which has to have a name for it. */
  const [askedToKeep, setAskedToKeep] = useState(false);
  /** The logins that were put into the vault from here. */
  const [made, setMade] = useState<readonly Credential[]>([]);
  /** Counts up to show the first thing that keeps the form from being saved. */
  const [reveal, setReveal] = useState(0);
  const formRef = useRef<HTMLDivElement>(null);
  const monitoringRef = useRef<HTMLElement>(null);
  const answerRef = useRef<HTMLDivElement>(null);

  const credentials = useRpc<Credential[]>('credentials.list', undefined, {
    invalidateOn: ['credentials.changed'],
  });
  const profiles = useRpc<ProfileList>('profiles.list', undefined, {
    invalidateOn: ['profiles.changed'],
  });
  const logins = credentials.data ?? null;
  const snmp = useSnmpDraft(logins ?? [], (login) => setMade((before) => [...before, login]));
  const ping = usePing();
  const canPing = useHasMethod('probe.ping') === true;

  const create = useRpcMutation<DeviceRow, DeviceInput>('devices.create', {
    invalidates: ['devices.'],
    errorToast: false,
  });
  const update = useRpcMutation<DeviceRow, DeviceUpdateParams>('devices.update', {
    invalidates: ['devices.'],
    errorToast: false,
  });
  const createCredential = useRpcMutation<Credential, CredentialInput>('credentials.create', {
    invalidates: ['credentials.'],
    errorToast: false,
  });
  const takeOut = useRpcMutation<unknown, { id: string }>('credentials.delete', {
    invalidates: ['credentials.'],
    errorToast: 'The login was not taken out of the vault',
  });
  const runTest = useRpcMutation<ConnectionTest, { id: string }>('devices.test', {
    errorToast: 'The test could not be run',
  });

  // Devices are read again at every poll. Only a change to the device itself
  // reaches the form, and only the fields nobody has typed in.
  const latest = newer(newer(stored, device), devices.find(({ id }) => id === stored?.id));
  useEffect(() => {
    if (!stored || !latest || latest.updated_at <= stored.updated_at) return;
    setForm((current) => merge(current, fromDevice(stored), fromDevice(latest)));
    setStored(latest);
  }, [stored, latest]);

  // Opened for how it is monitored: that part first, not the name. Without an
  // address there is nothing to set there yet.
  const [opensAtAddress] = useState(() => hasNobody(form));
  useEffect(() => {
    if (at === 'monitoring' && !opensAtAddress) monitoringRef.current?.scrollIntoView?.({ block: 'start' });
  }, [at, opensAtAddress]);

  // The first field that is wrong takes the focus, wherever it is.
  useEffect(() => {
    if (reveal === 0) return;
    const wrong = formRef.current?.querySelector<HTMLElement>('[aria-invalid="true"], [role="alert"]');
    bringIntoSight(wrong, 'center');
    wrong?.focus({ preventScroll: true });
  }, [reveal]);

  // The answer of a test is below the fold of a long form. It is looked for
  // when it is drawn: what stands there while it is awaited is a good deal
  // shorter, and the rest of the answer would stay out of sight.
  const testing = runTest.isPending;
  useEffect(() => {
    if (testing || test) bringIntoSight(answerRef.current, 'nearest');
  }, [testing, test]);

  const simulated = stored?.lab != null;
  const editing = stored !== null;
  const saving =
    create.isPending || update.isPending || createCredential.isPending || snmp.saving;
  const monitorOnly = form.transport === 'none';
  const serial = form.transport === 'serial';
  const nobody = hasNobody(form);
  // Said and not refused: two sites behind jump hosts may use the same addresses.
  const typedAddress = form.address.trim();
  const sameAddress = devices.find(
    ({ id, address, lab }) => id !== stored?.id && !lab && typedAddress !== '' && address === typedAddress,
  );
  // Logins that were typed and are not in the vault yet. They are kept with the
  // device, or they would be lost without a word, and a test waits for them.
  const loginTyped = !monitorOnly && Boolean(newLogin?.username || newLogin?.password);
  const snmpTyped =
    snmp.draft !== null && form.monitor_snmp && !simulated && draftTouched(snmp.draft);
  const unsaved =
    stored === null || !sameForm(form, fromDevice(stored)) || loginTyped || snmpTyped;
  const problems = problemsOf(form, stored, logins);
  const broken = logins !== null && unreadable(stored, logins);
  const check = checkOf(form, simulated);
  const kept = keptLogin(form, stored, logins ?? []);
  /** A login could not be kept for the lock, which is nothing its name can help. */
  const behindTheVault = createCredential.error !== null && isBehindTheVault(createCredential.error);

  const edit = (patch: Partial<DeviceForm>) => {
    setForm((current) => ({ ...current, ...patch }));
    setRefusal(null);
  };

  /** Where a refusal is said; null when its field is not there, and it goes below. */
  const about = fieldOf(refusal);
  const refusedAt = about && usable(about, form, simulated) ? about : null;

  const said = (field: FormField): ReactNode => {
    if (refusal && refusedAt === field) return <Quoted text={refusal.message} />;
    if (tried && problems[field] !== undefined) return problems[field];
    // What brought somebody here is said without their having to save first.
    if (field === 'monitor.snmp_credential_id' && broken && form.monitor_enabled && logins) {
      return loginProblem(form, logins) ?? undefined;
    }
    return undefined;
  };

  const profileOptions: ComboboxOption[] = [
    { value: '', label: 'Detect automatically', description: 'On the first connection' },
    ...commandLineTypes(profiles.data?.profiles, device?.profile).map((profile) => ({
      value: profile.id,
      label: profile.name,
      description: profile.id,
    })),
  ];
  const profileName = (id: string) =>
    profiles.data?.profiles.find((profile) => profile.id === id)?.name ?? id;

  const credentialOptions: ComboboxOption[] = (logins ?? []).map((credential) => ({
    value: credential.id,
    label: credential.name,
    description: credential.username || 'no user name',
  }));

  const jumpOptions: ComboboxOption[] = devices
    .filter((candidate) => candidate.id !== stored?.id && candidate.transport === 'ssh')
    .map((candidate) => ({
      value: candidate.id,
      label: candidate.name,
      description: candidate.address,
    }));

  const typeLogin = (login: LoginDraft | null) => {
    setNewLogin(login);
    setAskedToKeep(false);
    // What was wrong with the one before is not wrong with this one.
    createCredential.reset();
  };

  const keepLogin = async (): Promise<Credential | null> => {
    if (!newLogin?.name?.trim()) {
      setAskedToKeep(true);
      setReveal((count) => count + 1);
      return null;
    }
    try {
      const kept = await createCredential.mutateAsync(newLogin);
      setMade((before) => [...before, kept]);
      edit({ credential_id: kept.id });
      typeLogin(null);
      return kept;
    } catch {
      // Said under the name of the login.
      return null;
    }
  };

  /**
   * Saves what the form says and returns the device, or null when something is
   * missing or refused.
   */
  const save = async (): Promise<DeviceRow | null> => {
    const stop = () => {
      setTried(true);
      setReveal((count) => count + 1);
      return null;
    };
    setRefusal(null);
    let sent = form;
    let known = logins;
    const kept = (login: Credential) => {
      known = known && [...known.filter(({ id }) => id !== login.id), login];
    };

    if (loginTyped) {
      const login = await keepLogin();
      if (!login) return stop();
      kept(login);
      sent = { ...sent, credential_id: login.id };
    }
    if (snmp.draft && sent.monitor_snmp && !simulated) {
      const needed = problemsOf(sent, stored, known)['monitor.snmp_credential_id'] !== undefined;
      if (needed || snmpTyped) {
        const changing = snmp.draft.of !== null;
        const login = await snmp.keep();
        if (!login) return stop();
        kept(login);
        if (!changing) {
          sent = { ...sent, snmp_credential_id: login.id };
          edit({ snmp_credential_id: login.id });
        }
      }
    }
    if (Object.keys(problemsOf(sent, stored, known)).length > 0) return stop();

    try {
      const input = toInput(sent, stored, known);
      const saved = stored
        ? await update.mutateAsync({ id: stored.id, ...input })
        : await create.mutateAsync(input);
      // What was typed while it was being saved is still to be saved.
      setForm((current) => merge(current, sent, fromDevice(saved)));
      setStored(saved);
      setTried(false);
      if (!stored) onCreated?.(saved);
      return saved;
    } catch (error) {
      const refused = toRpcError(error);
      setRefusal(refused);
      // The field it is said at is not there while a login is being typed.
      if (fieldOf(refused) === 'monitor.snmp_credential_id') snmp.close();
      return stop();
    }
  };

  /**
   * Closes the form. A login that was made in it and that no device uses in
   * the end would stay in the vault, where nobody knows what it is for. While
   * the device is being saved nobody can say yet whether it will use one.
   */
  const leave = async (now = stored) => {
    if (saving) return onClose();
    const used = new Set(
      [now, ...devices].flatMap((each) =>
        each ? [each.credential_id, each.monitor.snmp_credential_id] : [],
      ),
    );
    const left = made.filter(({ id }) => !used.has(id) && logins?.some((login) => login.id === id));
    if (left.length > 0 && (await confirm(aboutLeftLogins(left, now)))) {
      // One that cannot be taken out is told as a toast, and keeps nobody here.
      await Promise.allSettled(left.map(({ id }) => takeOut.mutateAsync({ id })));
    }
    onClose();
  };

  const onSave = async () => {
    const saved = await save();
    if (!saved) return;
    const title = editing ? `Saved ${saved.name}` : `Added ${saved.name}`;
    const missing = saved.monitor.enabled && !saved.lab && logins
      ? loginProblem(monitoredOf(saved), logins)
      : null;
    if (missing && broken) {
      toast.warning(title, { description: `It still cannot be read over SNMP. ${missing}` });
    } else toast.success(title);
    await leave(saved);
  };

  const onTest = async (login: boolean) => {
    setTest(null);
    ping.clear();
    const subject = stored && !unsaved ? stored : await save();
    if (!subject) return;
    try {
      setTest({ result: await runTest.mutateAsync({ id: subject.id }), login });
    } catch {
      // Told as a toast: the test never ran.
    }
  };

  const onPing = async () => {
    setTest(null);
    await ping.start(form.address);
  };

  return (
    <Drawer
      open
      onClose={() => void leave()}
      size="lg"
      className={styles.drawer}
      title={stored ? `Edit ${stored.name}` : 'Add device'}
      description={editing ? whenItCounts(form) : whatFollows(form)}
      footer={
        <>
          <Button onClick={() => void leave()} disabled={saving}>
            {editing ? 'Close' : 'Cancel'}
          </Button>
          <Button variant="primary" loading={saving} onClick={() => void onSave()}>
            {editing ? 'Save changes' : 'Add device'}
          </Button>
        </>
      }
    >
      <div className={styles.form} ref={formRef}>
        <section className={styles.section}>
          <h4 className={styles.sectionTitle}>How to reach it</h4>
          <Field
            label="Name"
            required={nobody}
            hint={
              nobody
                ? 'What you will call it here.'
                : 'What you will call it here. Left empty, the address is used.'
            }
            error={said('name')}
          >
            <Input
              data-autofocus={at === undefined || undefined}
              value={form.name}
              placeholder="core-sw1"
              onChange={(event) => edit({ name: event.target.value })}
            />
          </Field>

          <div className={monitorOnly ? undefined : styles.row}>
            <Field
              label={serial ? 'Serial port' : 'Address'}
              required={!simulated && !monitorOnly}
              hint={
                sameAddress ? (
                  <>
                    “{sameAddress.name}” is listed at this address already.{' '}
                    {!editing && <Link to={`/devices/${encodeURIComponent(sameAddress.id)}`}>Look at it</Link>}
                  </>
                ) : serial ? (
                  'COM3 or /dev/ttyUSB0'
                ) : monitorOnly ? (
                  'Hostname or IP address. Left empty for a switch without management: it is then on the list and not watched.'
                ) : (
                  'Hostname or IP address'
                )
              }
              error={said('address')}
            >
              <Input
                // Opened to have it watched: that starts with somewhere to ask.
                data-autofocus={(at === 'monitoring' && nobody) || undefined}
                mono
                value={form.address}
                placeholder={serial ? '/dev/ttyUSB0' : '10.0.0.1'}
                onChange={(event) => edit({ address: event.target.value })}
              />
            </Field>
            {!monitorOnly && (
              <Field
                label={serial ? 'Baud rate' : 'Port'}
                hint="Default"
                error={said('port')}
              >
                <Input
                  mono
                  inputMode="numeric"
                  value={form.port}
                  placeholder={defaultPort(form.transport)}
                  onChange={(event) => edit({ port: event.target.value })}
                />
              </Field>
            )}
          </div>
          {stored && hasNobody(stored) && !nobody && monitorOnly && !form.monitor_enabled && (
            <p className={styles.kept}>
              <span>It was not watched, because it had no address.</span>
              <Button size="sm" onClick={() => edit({ monitor_enabled: true })}>
                Watch it from now on
              </Button>
            </p>
          )}
          {!editing && !serial && <NoAddress />}

          <Field
            label="Connection"
            hint={
              simulated
                ? 'It belongs to a lab, and Nocturne reaches it there.'
                : TRANSPORT_OPTIONS.find((option) => option.value === form.transport)?.hint
            }
          >
            <Select
              disabled={simulated}
              value={form.transport}
              options={
                simulated
                  ? [{ value: 'sim', label: TRANSPORT_LABEL.sim }]
                  : TRANSPORT_OPTIONS.map(({ value, label }) => ({ value, label }))
              }
              onChange={(event) => {
                edit({ transport: event.target.value as Transport });
                setTest(null);
              }}
            />
          </Field>

          {kept && (
            <p className={styles.kept}>
              <span>The login “{kept.name}” is kept with it.</span>
              <Button
                size="sm"
                variant="ghost"
                onClick={() =>
                  // SNMP may be asked with it, and then goes on being asked so.
                  edit({
                    credential_id: '',
                    snmp_credential_id: snmpChoice(form, logins ?? []) ?? '',
                  })
                }
              >
                Take it off
              </Button>
            </p>
          )}

          <Field
            label="Device type"
            hint={
              monitorOnly
                ? 'Processor and memory are read over SNMP when the type is known. The check below offers the one it recognises.'
                : 'Left on “Detect automatically”, Nocturne works it out on the first connection and remembers it.'
            }
          >
            <Combobox
              options={profileOptions}
              value={form.profile}
              onChange={(value) => edit({ profile: value ?? '' })}
              placeholder="Detect automatically"
            />
          </Field>
        </section>

        {!monitorOnly && (
          <section className={styles.section}>
            <h4 className={styles.sectionTitle}>How to log in</h4>
            {newLogin === null ? (
              <Field
                label="Credential"
                hint={
                  logins?.length === 0
                    ? 'No credential exists yet. Create one here, or under Settings → Credentials.'
                    : 'The stored login Nocturne uses for this device.'
                }
                error={said('credential_id')}
              >
                <div className={styles.testBar}>
                  <div className={styles.grow}>
                    <Combobox
                      clearable
                      options={credentialOptions}
                      value={form.credential_id === '' ? null : form.credential_id}
                      onChange={(value) => edit({ credential_id: value ?? '' })}
                      placeholder="No credential"
                      emptyText="No credential matches"
                    />
                  </div>
                  <Button
                    size="sm"
                    icon={Plus}
                    onClick={() => typeLogin({ name: '', username: '', password: '' })}
                  >
                    New credential
                  </Button>
                </div>
              </Field>
            ) : (
              <div className={styles.inline}>
                <div className={styles.inlineHead}>
                  <h5 className={styles.inlineTitle}>New credential</h5>
                  <span className={styles.testHint}>
                    Secrets go straight into the vault and are never shown again.
                  </span>
                </div>
                <Field
                  label="Name"
                  required
                  error={
                    createCredential.error && !behindTheVault ? (
                      <Quoted text={createCredential.error.message} />
                    ) : askedToKeep && !newLogin.name?.trim() ? (
                      'Give the login a name.'
                    ) : undefined
                  }
                >
                  <Input
                    value={newLogin.name ?? ''}
                    placeholder="Campus switches"
                    onChange={(event) => setNewLogin({ ...newLogin, name: event.target.value })}
                  />
                </Field>
                <div className={styles.pair}>
                  <Field label="User name">
                    <Input
                      mono
                      autoComplete="off"
                      value={newLogin.username ?? ''}
                      onChange={(event) =>
                        setNewLogin({ ...newLogin, username: event.target.value })
                      }
                    />
                  </Field>
                  <Field label="Password">
                    <Input
                      type="password"
                      autoComplete="new-password"
                      value={newLogin.password ?? ''}
                      onChange={(event) =>
                        setNewLogin({ ...newLogin, password: event.target.value })
                      }
                    />
                  </Field>
                </div>
                {createCredential.error && behindTheVault && (
                  <LoginRefused refusal={createCredential.error} />
                )}
                <div className={styles.inlineActions}>
                  <Button size="sm" onClick={() => typeLogin(null)}>
                    Cancel
                  </Button>
                  <Button
                    size="sm"
                    variant="primary"
                    icon={KeyRound}
                    loading={createCredential.isPending}
                    onClick={() =>
                      void keepLogin().then((kept) => {
                        if (kept) toast.success(`Credential “${kept.name}” saved`);
                      })
                    }
                  >
                    Save credential
                  </Button>
                </div>
              </div>
            )}

            <Field
              label="Jump host"
              hint="Reach this device through another one over SSH. Up to five hops."
              error={said('jump_device_id')}
            >
              <Combobox
                clearable
                options={jumpOptions}
                value={form.jump_device_id === '' ? null : form.jump_device_id}
                onChange={(value) => edit({ jump_device_id: value ?? '' })}
                placeholder="Connect directly"
                emptyText="No other SSH device"
              />
            </Field>
          </section>
        )}

        <section className={styles.section}>
          <h4 className={styles.sectionTitle}>Where it belongs</h4>
          <div className={styles.pair}>
            <Field label="Site" hint="Building, campus or data centre.">
              <Input
                value={form.site}
                placeholder="HQ"
                onChange={(event) => edit({ site: event.target.value })}
              />
            </Field>
            <Field label="Role" hint="core, distribution, access, edge, firewall…">
              <Input
                value={form.role}
                placeholder="access"
                onChange={(event) => edit({ role: event.target.value })}
              />
            </Field>
          </div>
          <Field label="Tags" hint="Enter or a comma ends a tag.">
            <TagInput
              value={form.tags}
              onChange={(tags) => edit({ tags })}
              placeholder="critical, l3"
            />
          </Field>
        </section>

        <section className={styles.section} ref={monitoringRef}>
          <h4 className={styles.sectionTitle}>Monitoring and safety</h4>
          <MonitoringFields
            form={form}
            onChange={edit}
            said={said}
            logins={logins}
            loginsError={
              credentials.error
                ? `The logins could not be read: ${credentials.error.message}`
                : undefined
            }
            draft={snmp}
            simulated={simulated}
            others={devices.filter(({ id }) => id !== stored?.id)}
            autoFocus={at === 'monitoring'}
          />
        </section>

        <section className={styles.section}>
          <h4 className={styles.sectionTitle}>Check it works</h4>
          <div className={styles.testBar}>
            {check.by === 'test' && (
              <Button
                icon={Plug}
                loading={testing || saving}
                onClick={() => void onTest(check.login)}
                disabled={!simulated && form.address.trim() === ''}
              >
                {testLabel(check, unsaved)}
              </Button>
            )}
            {check.by === 'ping' && canPing && (
              <Button
                icon={Radio}
                loading={ping.running}
                onClick={() => void onPing()}
                disabled={form.address.trim() === ''}
              >
                Ping it
              </Button>
            )}
            <p className={styles.testHint}>
              {nobody
                ? 'It has no address, so there is nobody to ask.'
                : checkHint(check, unsaved, editing, canPing)}
            </p>
          </div>
          <div ref={answerRef} className={styles.answer}>
            {testing && <TestResultPending />}
            {!testing && test && (
              <TestResult
                result={test.result}
                login={test.login}
                profileName={profileName}
                profile={form.profile}
                onUseProfile={(profile) => edit({ profile })}
                onUseName={
                  ownName(form, test.result.snmp?.sys_name) ? (name) => edit({ name }) : undefined
                }
                onPing={canPing && !ping.asked ? () => void ping.start(form.address) : undefined}
              />
            )}
            <PingAnswer ping={ping} />
          </div>
        </section>

        {refusal && refusedAt === null && (
          <p className={styles.error} role="alert" tabIndex={-1}>
            <Quoted text={refusal.message} />
          </p>
        )}
      </div>
    </Drawer>
  );
}

const NOBODY = 'Without an address nothing is asked of it: it is on the list, and not watched.';

/** The question about logins that were made here and that nothing uses. */
function aboutLeftLogins(left: readonly Credential[], stored: DeviceRow | null) {
  const names = left.map(({ name }) => `“${name}”`).join(' and ');
  const one = left.length === 1;
  return {
    title: `Keep the ${one ? 'login' : 'logins'} ${names}?`,
    description: `${one ? 'It was' : 'They were'} made for this device, which ${
      stored ? `does not use ${one ? 'it' : 'them'}` : 'was not added'
    }. Nothing else uses ${one ? 'it' : 'them'} either.`,
    confirmLabel: 'Take out of the vault',
    cancelLabel: one ? 'Keep it' : 'Keep them',
    tone: 'danger' as const,
  };
}

/** What happens to a device once it is added, for somebody who is about to do it. */
function whatFollows(form: DeviceForm): string {
  if (hasNobody(form)) return NOBODY;
  if (!form.monitor_enabled) {
    return 'It is not monitored: Nocturne reads it only when you ask, or a schedule of yours does.';
  }
  if (form.transport !== 'none') {
    return 'Nocturne connects to it as soon as it is saved, and nothing is changed on it.';
  }
  return form.monitor_icmp || form.monitor_snmp
    ? 'Nocturne starts watching it as soon as it is saved, and never logs in to it.'
    : 'Neither the ping nor SNMP is switched on, so nothing will be known about it.';
}

/** From when on what is changed about a device counts. */
function whenItCounts(form: DeviceForm): string {
  if (hasNobody(form)) return NOBODY;
  return form.transport === 'none'
    ? 'Changes take effect the next time it is asked.'
    : 'Changes take effect on the next connection.';
}

/** What the button of a test does, and whether it saves first. */
function testLabel(check: Extract<Check, { by: 'test' }>, saves: boolean): string {
  const subject = check.login ? 'connection' : 'SNMP';
  return saves ? `Save and test ${subject}` : `Test ${subject}`;
}

function checkHint(check: Check, saves: boolean, exists: boolean, canPing: boolean): string {
  if (check.by === 'nothing') {
    return 'Nothing is switched on that could be tried. Switch on the ping or SNMP above, or choose a connection Nocturne can log in with.';
  }
  if (check.by === 'ping') {
    return canPing
      ? 'Sends three pings to the address above. Nothing has to be saved for it.'
      : 'Only the ping is switched on, and this build cannot send one by hand.';
  }
  const first = saves
    ? exists
      ? 'What you changed is saved first. '
      : 'The device is added first. '
    : '';
  if (!check.login) {
    return `${first}Nocturne asks it for its name over SNMP. Nothing is changed on the device.`;
  }
  return check.snmp
    ? `${first}Nocturne logs in, reads the prompt, disconnects, and asks for its name over SNMP. Nothing is changed on the device.`
    : `${first}Nocturne logs in, reads the prompt and disconnects. Nothing is changed on the device.`;
}

/**
 * For somebody with a switch that has nothing to type here. Most networks have
 * more of these than of the others, and the wrong thing to do with one is to
 * make up an address for it.
 */
function NoAddress() {
  return (
    <details className={styles.aside}>
      <summary className={styles.asideSummary}>What if it has no address?</summary>
      <div className={styles.asideBody}>
        <p>
          A switch without management has no address, no web page and no SNMP, so nothing can ask it
          anything. To have it on the list all the same, choose “Monitor only” below, leave the
          address empty and give it a name.
        </p>
        <p>
          What it is doing is seen on the map: “Links drawn by hand” on{' '}
          <Link to={destination('topology').path}>{destination('topology').label}</Link> draws it on
          the port of the managed switch it hangs on. That port is what can be watched: whether the
          link is up, its traffic and its errors.
        </p>
        <p>
          How to tell: a socket marked CONSOLE, or a light marked SYS that is on or blinks, means
          that it can be managed. An ONV switch says it in the model name: with an M after the
          number (POE33108PFM) it can be managed, without one (POE33108P) it cannot.
        </p>
      </div>
    </details>
  );
}
