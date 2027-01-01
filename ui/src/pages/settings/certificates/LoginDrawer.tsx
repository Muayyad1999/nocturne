/**
 * One device and its login: what is known of it, and one try by hand.
 *
 * A try is never made by opening this, by reloading, or twice by a second
 * press: each costs one of the few a device allows. What stood in the way of
 * a try (it only speaks HTTP, it wants the password itself, something else may
 * have its address) is a decision about this one device, and is offered where
 * it was met, with what it gives away.
 */

import { CircleCheck, CircleX, LogIn, RotateCcw, TriangleAlert } from 'lucide-react';
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { useRpcMutation } from '@/api/hooks';
import type { RpcError } from '@/api/errors';
import type {
  Credential,
  DeviceRow,
  LoginAllowParams,
  LoginForgetParams,
  LoginState,
  LoginTried,
  LoginTryParams,
  LoginWay,
} from '@/api/types/core';
import { lookAtCertificate } from '@/app/CertificateDialog';
import { openVaultGate } from '@/app/VaultGate';
import { isBehindTheVault } from '@/app/wayBackIn';
import { Button } from '@/design/Button';
import { confirm } from '@/design/Dialog';
import { Combobox } from '@/design/Combobox';
import { Drawer } from '@/design/Drawer';
import { Field } from '@/design/Field';
import { Icon } from '@/design/Icon';
import { Input } from '@/design/Input';
import { KeyValue, type KeyValueItem } from '@/design/KeyValue';
import { Select } from '@/design/Select';
import { StatusPill } from '@/design/StatusPill';
import { Switch } from '@/design/Switch';
import { TimeAgo } from '@/design/TimeAgo';
import settings from '../Settings.module.css';
import styles from './LoginDrawer.module.css';
import { aboutTheLock, loginId, outcomeOf, reachedOver, stateOf, WAYS } from './words';

/** Which device the drawer is about; `null`: one is to be chosen. */
export interface LoginAt {
  device_id: string | null;
  /** The row it was opened from, by `loginId`. */
  login?: string;
}

interface LoginDrawerProps {
  at: LoginAt | null;
  onChange: (at: LoginAt | null) => void;
  devices: readonly DeviceRow[];
  credentials: readonly Credential[];
  logins: readonly LoginState[];
  onUseAgain: (login: LoginState) => void;
  using: boolean;
}

export function LoginDrawer({ at, onChange, devices, credentials, logins, onUseAgain, using }: LoginDrawerProps) {
  // What is shown while it slides away is what was shown.
  const [shown, setShown] = useState(at);
  useEffect(() => {
    if (at) setShown(at);
  }, [at]);
  const now = at ?? shown;
  const device = devices.find((entry) => entry.id === now?.device_id);
  const own = logins.filter((entry) => entry.device_id === now?.device_id);
  const login = own.find((entry) => loginId(entry) === now?.login) ?? own[0];

  return (
    <Drawer
      open={at !== null}
      onClose={() => onChange(null)}
      size="lg"
      title={device ? `Login at ${device.name}` : 'Try a login'}
      description={device ? <bdi>{device.address}</bdi> : 'Once, by hand. Afterwards Nocturne signs in by itself.'}
    >
      <div className={settings.stack}>
        {now && !now.login && (
          <Field label="Device" required>
            <Combobox
              options={devices.map(({ id, name, address }) => ({ value: id, label: name, description: address }))}
              value={now.device_id}
              onChange={(device_id) => onChange({ device_id })}
              placeholder="Choose a camera or recorder"
              emptyText="No device of that name"
            />
          </Field>
        )}
        {device && (
          <>
            {login && (
              <Known
                login={login}
                name={credentials.find((entry) => entry.id === login.credential_id)?.name}
                device={device}
                onUseAgain={() => onUseAgain(login)}
                using={using}
              />
            )}
            <TryIt
              key={device.id}
              device={device}
              credentials={credentials}
              first={login?.credential_id ?? device.credential_id ?? null}
              state={login}
            />
            {login && <Allowed login={login} device={device} />}
          </>
        )}
      </div>
    </Drawer>
  );
}

/** What is known of this login, and how to have it used again. */
function Known({
  login,
  name,
  device,
  onUseAgain,
  using,
}: {
  login: LoginState;
  name: string | undefined;
  device: DeviceRow;
  onUseAgain: () => void;
  using: boolean;
}) {
  const { tone, label } = stateOf(login);
  const unlocked = useRpcMutation<LoginState[], LoginForgetParams>('logins.forget', {
    invalidates: ['logins.'],
    successToast: `The tries at ${device.name} count from nothing again`,
    errorToast: 'The count stays as it is',
  });
  // Only where waiting does not help: a count that ends by itself is not to be talked away.
  const neverEnds = login.lock?.forgets_s === 0 && (login.tries > 0 || !login.may_try);

  const facts: KeyValueItem[] = [
    { label: 'Login', value: login.credential_id === null ? 'Typed by hand' : (name ?? 'A stored login') },
    { label: 'Last worked', value: login.worked_at === null ? 'Not yet' : <TimeAgo at={login.worked_at} /> },
    { label: 'Last heard', value: login.at === null ? 'Nothing yet' : <TimeAgo at={login.at} /> },
  ];
  if (login.list === 'onvif') facts.push({ label: 'Accounts', value: 'Those the open standard has of its own there' });
  for (const way of Object.keys(WAYS) as LoginWay[]) {
    const reach = login.reached[way];
    if (reach) facts.push({ label: WAYS[way], value: reachedOver(reach, way) });
  }
  facts.push({
    label: 'Who else signs in',
    value: login.who_else === null ? 'Not read' : login.who_else.map(({ from }) => from).join(', ') || 'Nobody',
  });

  return (
    <section className={styles.part} aria-label="What is known">
      <div className={settings.row}>
        <StatusPill tone={tone}>{label}</StatusPill>
        {login.word !== 'worked' && login.word !== 'not_tried' && (
          <span className={settings.muted}>
            {login.stopped ? 'Nothing signs in with it by itself.' : 'Nocturne may use it by itself again.'}
          </span>
        )}
      </div>
      {(login.stopped || neverEnds || login.locked_until !== null) && (
        <div className={styles.buttons}>
          {login.stopped && (
            <Button icon={RotateCcw} loading={using} onClick={onUseAgain}>
              Use it by itself again
            </Button>
          )}
          {(neverEnds || login.locked_until !== null) && (
            <Button
              loading={unlocked.isPending}
              onClick={() =>
                void confirm({
                  title: `Was ${device.name} unlocked at the device itself?`,
                  description:
                    'Nocturne then counts wrong tries there from nothing. If nobody unlocked it, the next wrong one may lock the login for everybody, the recorder included.',
                  confirmLabel: 'Yes, it was unlocked',
                }).then((yes) => {
                  if (yes) unlocked.mutate({ device_id: device.id, unlocked: true });
                })
              }
            >
              It was unlocked there…
            </Button>
          )}
        </div>
      )}
      <ul className={styles.said}>
        {login.locked_until !== null && (
          <li>
            The device says it is locked; that ends <TimeAgo at={login.locked_until} />.
          </li>
        )}
        {aboutTheLock(login).map((line) => (
          <li key={line}>{line}</li>
        ))}
      </ul>
      <KeyValue items={facts} />
    </section>
  );
}

const TYPED = '';

interface TryItProps {
  device: DeviceRow;
  credentials: readonly Credential[];
  /** The login that is offered first. */
  first: string | null;
  state: LoginState | undefined;
}

function TryIt({ device, credentials, first, state }: TryItProps) {
  const stored = credentials.filter((entry) => entry.has_password);
  const [chosen, setChosen] = useState(first !== null && stored.some(({ id }) => id === first) ? first : TYPED);
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [way, setWay] = useState<LoginWay | ''>('');
  const [port, setPort] = useState('');
  const [path, setPath] = useState('');

  const attempt = useRpcMutation<LoginTried, LoginTryParams>('logins.try', {
    invalidates: ['logins.', 'certificates.'],
    errorToast: false,
  });
  const allow = useRpcMutation<LoginState[], LoginAllowParams>('logins.allow', {
    invalidates: ['logins.'],
    errorToast: 'That was not allowed',
  });

  const typed = chosen === TYPED;
  const portNumber = port.trim() === '' ? undefined : Number(port);
  const wrongPort = portNumber !== undefined && !(Number.isInteger(portNumber) && portNumber > 0 && portNumber < 65_536);
  const ready = !wrongPort && (!typed || (username.trim() !== '' && password !== ''));
  const busy = attempt.isPending || allow.isPending;

  // "Pending" is shown a moment after the press, and a second press in between
  // would cost a second try at the device.
  const under = useRef(false);
  const go = (also: Partial<LoginTryParams> = {}) => {
    if (!ready || under.current) return;
    under.current = true;
    attempt.mutate({
      device_id: device.id,
      ...(typed ? { username, password } : { credential_id: chosen }),
      ...(way === '' ? {} : { way }),
      ...(portNumber === undefined ? {} : { port: portNumber }),
      ...(way === 'rtsp' && path.trim() !== '' ? { path: path.trim() } : {}),
      ...also,
    }, {
      onSettled: () => {
        under.current = false;
      },
    });
  };
  const allowAndGo = (also: Partial<LoginTryParams>) =>
    allow.mutate({ device_id: device.id, basic: true }, { onSuccess: () => go(also) });

  // At 443 nothing speaks HTTP in clear: whoever typed it meant HTTPS.
  const clearPort = portNumber === 443 ? undefined : portNumber;
  const blocked = state !== undefined && !state.may_try;

  return (
    <form
      className={styles.part}
      aria-label="Try it once"
      onSubmit={(event) => {
        event.preventDefault();
        go();
      }}
    >
      <h3 className={styles.heading}>Try it once</h3>
      <Field label="Login">
        <Select
          value={chosen}
          onChange={(event) => setChosen(event.target.value)}
          options={[
            ...stored.map(({ id, name, username: user }) => ({ value: id, label: user ? `${name} (${user})` : name })),
            { value: TYPED, label: 'Another one, typed here and kept nowhere' },
          ]}
        />
      </Field>
      {typed && (
        <div className={settings.fields}>
          <Field label="User name" required>
            <Input mono autoComplete="off" value={username} onChange={(event) => setUsername(event.target.value)} />
          </Field>
          <Field label="Password" required>
            <Input
              type="password"
              autoComplete="off"
              value={password}
              onChange={(event) => setPassword(event.target.value)}
            />
          </Field>
        </div>
      )}
      <details className={styles.more}>
        <summary>Where and how</summary>
        <div className={settings.fields}>
          <Field label="Way in">
            <Select
              value={way}
              onChange={(event) => setWay(event.target.value as LoginWay | '')}
              options={[
                { value: '', label: 'The usual one of its type' },
                ...Object.entries(WAYS).map(([value, label]) => ({ value, label })),
              ]}
            />
          </Field>
          <Field
            label="Port"
            hint={
              way === 'rtsp'
                ? 'Left empty: the one it answered at before, or else the usual one.'
                : 'Left empty: as it answered before, or else the usual one. A port typed here is asked over HTTPS.'
            }
            error={wrongPort ? 'A number from 1 to 65535.' : undefined}
          >
            <Input mono inputMode="numeric" value={port} onChange={(event) => setPort(event.target.value)} />
          </Field>
          {way === 'rtsp' && (
            <Field label="Path of the stream" hint="Left empty: the main stream, where its type says what that is.">
              <Input mono value={path} placeholder="/stream1" onChange={(event) => setPath(event.target.value)} />
            </Field>
          )}
        </div>
      </details>
      {blocked && (
        <p className={settings.note} data-tone="warn" role="status">
          {state.again_at === null
            ? 'One more wrong try could lock this login, and the device never forgets one. It can be tried again once it was unlocked at the device.'
            : 'One more wrong try could lock this login for everybody. It can be tried again '}
          {state.again_at !== null && (
            <>
              <TimeAgo at={state.again_at} />.
            </>
          )}
        </p>
      )}
      <div className={styles.buttons}>
        <Button
          type="submit"
          variant="primary"
          icon={LogIn}
          loading={busy}
          disabled={!ready || blocked}
        >
          Try it
        </Button>
        <span className={settings.muted}>A wrong login counts at the device.</span>
      </div>
      <div role="status" aria-live="polite">
        {!busy && attempt.data && <Outcome tried={attempt.data} typed={attempt.variables.credential_id === undefined} />}
        {!busy && attempt.error && (
          <Stopped
            error={attempt.error}
            device={device}
            port={clearPort}
            // What was agreed to for this try holds for the next step of it too.
            onHttp={() => go({ ...agreed(attempt.variables), http: true, port: clearPort })}
            onThisOne={() => go({ ...agreed(attempt.variables), this_one: true })}
            onBasic={() => allowAndGo(agreed(attempt.variables))}
          />
        )}
      </div>
    </form>
  );
}

/** What somebody has said yes to on the way here. */
function agreed({ http, this_one }: LoginTryParams): Partial<LoginTryParams> {
  return { ...(http ? { http } : {}), ...(this_one ? { this_one } : {}) };
}

const ICONS = { ok: CircleCheck, warn: TriangleAlert, crit: CircleX } as const;

function Note({ tone, title, children }: { tone: 'ok' | 'warn' | 'crit'; title: string; children: ReactNode }) {
  return (
    <div className={`${settings.note} ${styles.note}`} data-tone={tone}>
      <Icon icon={ICONS[tone]} size={16} className={styles[tone]} />
      <div className={styles.noteBody}>
        <strong>{title}</strong>
        {children}
      </div>
    </div>
  );
}

function Outcome({ tried, typed }: { tried: LoginTried; typed: boolean }) {
  const { tone, title, text } = outcomeOf(tried, typed);
  return (
    <Note tone={tone} title={title}>
      <p>{text}</p>
      <p className={settings.muted}>{reachedOver(tried.reached, tried.way)}</p>
      {tried.certificate && (
        <p>
          Its certificate is remembered from now on. Compare the SHA-256 fingerprint with the one the device shows on
          its own page: <code className={styles.fingerprint}>{tried.certificate.sha256}</code>
        </p>
      )}
    </Note>
  );
}

interface StoppedProps {
  error: RpcError;
  device: DeviceRow;
  port: number | undefined;
  onHttp: () => void;
  onThisOne: () => void;
  onBasic: () => void;
}

/** Nothing that holds the login left Nocturne. After anything else it may have arrived (`full` is said by both). */
const NOT_SENT = [
  'login_busy',
  'login_count',
  'login_locked',
  'login_stopped',
  'other_device',
  'certificate',
  'no_https',
  'only_basic',
  'jump_host',
  'no_way_to_sign_in',
];

/** Nothing was decided about the login: what stood in the way, and what can be done about it here. */
function Stopped({ error, device, port, onHttp, onThisOne, onBasic }: StoppedProps) {
  const details = (error.details ?? {}) as { reason?: string; port?: number };
  const locked = isBehindTheVault(error);
  const unsent = locked || error.code === 'invalid' || NOT_SENT.includes(details.reason ?? '');
  let act: ReactNode = null;
  if (locked) {
    act = <Button onClick={openVaultGate}>Unlock the vault…</Button>;
  } else if (details.reason === 'no_https') {
    act = (
      <Button onClick={onHttp}>{port === undefined ? 'Ask over HTTP' : `Ask over HTTP at port ${port}`}</Button>
    );
  } else if (details.reason === 'only_basic') {
    act = (
      <Button variant="danger" onClick={onBasic}>
        Allow it for this device, and try
      </Button>
    );
  } else if (details.reason === 'other_device') {
    act = <Button onClick={onThisOne}>{`This is ${device.name}: try it`}</Button>;
  } else if (details.reason === 'certificate') {
    act = (
      <Button onClick={() => lookAtCertificate({ device_id: device.id, port: details.port ?? 443 })}>
        Look at the certificate…
      </Button>
    );
  }
  return (
    <Note tone="warn" title={unsent ? 'The login was not sent' : 'Whether the login works is not known'}>
      <p>{error.message}</p>
      {act && <div className={styles.buttons}>{act}</div>}
    </Note>
  );
}

/** What somebody allowed for this one device, and how to take it back. */
function Allowed({ login, device }: { login: LoginState; device: DeviceRow }) {
  const allow = useRpcMutation<LoginState[], LoginAllowParams>('logins.allow', {
    invalidates: ['logins.'],
    errorToast: 'That was not changed',
  });
  return (
    <section className={styles.part} aria-label="What this device is allowed">
      <Switch
        checked={login.basic}
        disabled={allow.isPending}
        onChange={(event) => allow.mutate({ device_id: device.id, basic: event.target.checked })}
      >
        The password itself may be sent to this device
      </Switch>
      <p className={settings.settingHelp}>
        Only for a device that takes nothing else. Without TLS whoever listens on the way can read it then, and use it.
      </p>
    </section>
  );
}
