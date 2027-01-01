/**
 * The notification-channel editor.
 *
 * A channel's secret — the webhook URL (which for Slack, Teams and Discord
 * *is* the secret) or the SMTP password — lives in the vault and is never
 * returned, so the field shows only whether one is set and offers Replace and
 * Clear. Leaving it alone sends nothing at all, which is what keeps a save of
 * the name from wiping the URL.
 *
 * The backend decides what may be saved — an `http://` URL only for a
 * receiver marked as being on your own network, never with a user name or
 * password in it; no log-in with STARTTLS `never` — and names the field a
 * refusal is about. The refusal is shown beside that field (`channelForm.ts`).
 *
 * A screen channel sends nothing over the network: it has no secret, and what
 * it has instead is in `ScreenChannelFields.tsx`.
 */

import { Save, Send } from 'lucide-react';
import { useEffect, useId, useRef, useState } from 'react';
import { useRpcMutation } from '@/api/hooks';
import type {
  Channel,
  ChannelField,
  ChannelRow,
  ChannelKind,
  ChannelSaveParams,
  ChannelTestResult,
  EmailSettings,
  Severity,
} from '@/api/types/monitor';
import { openVaultGate } from '@/app/VaultGate';
import { Badge } from '@/design/Badge';
import { Button } from '@/design/Button';
import { Checkbox } from '@/design/Checkbox';
import { confirm } from '@/design/Dialog';
import { Drawer } from '@/design/Drawer';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Select } from '@/design/Select';
import { Switch } from '@/design/Switch';
import { TagInput } from '@/design/TagInput';
import { formatCount } from '@/lib/format';
import { channelProblems, channelSaveParams, newFloor, refusalField, screenForm, type ChannelForm } from './channelForm';
import { useScreenTest } from './data';
import styles from './Monitoring.module.css';
import { ScreenChannelFields } from './ScreenChannelFields';
import { SecretField } from './SecretField';
import {
  BUILTIN_CHANNEL_HELP,
  CHANNEL_KINDS,
  channelKindHelp,
  channelKindLabel,
  channelSecret,
  SEVERITIES,
  severityLabel,
  waitsForVault,
} from './vocab';

const EMPTY_EMAIL: EmailSettings = {
  host: '',
  port: 587,
  starttls: 'auto',
  username: '',
  from: '',
  to: [],
};

/** What a press came to is said at the top of a form longer than the window. */
const bringIntoView = (node: HTMLElement | null) => node?.scrollIntoView({ block: 'nearest' });

/**
 * Save is at the foot of that form: what is wrong is brought to the person,
 * or the press looks as if it did nothing.
 */
function goToFirstProblem(form: HTMLElement | null): void {
  const control = form?.querySelector<HTMLElement>('[aria-invalid="true"]');
  if (control) control.focus();
  else bringIntoView(form?.querySelector<HTMLElement>('[data-invalid], [role="alert"]') ?? null);
}

export interface ChannelDrawerProps {
  channel: ChannelRow | null;
  onClose: () => void;
}

export function ChannelDrawer({ channel, onClose }: ChannelDrawerProps) {
  const [name, setName] = useState(channel?.name ?? '');
  const [kind, setKind] = useState<ChannelKind>(channel?.kind ?? 'slack');
  const [enabled, setEnabled] = useState(channel?.enabled ?? true);
  /** `null` until somebody chooses: a new channel's floor goes by its kind. */
  const [chosenFloor, setChosenFloor] = useState<Severity | null>(channel?.min_severity ?? null);
  const minSeverity = chosenFloor ?? newFloor(kind);
  const [email, setEmail] = useState<EmailSettings>(channel?.email ?? EMPTY_EMAIL);
  /** `undefined` leaves the stored secret alone; `''` clears it. */
  const [secret, setSecret] = useState<string | undefined>(undefined);
  const [ownNetwork, setOwnNetwork] = useState(channel?.own_network ?? false);
  const [screen, setScreen] = useState(() => screenForm(channel?.screen));
  /** Whether Save was pressed: nobody is told off for a number still being typed. */
  const [tried, setTried] = useState(false);
  const ownNetworkHelp = useId();

  const save = useRpcMutation<Channel, ChannelSaveParams>('notify.channels.save', {
    invalidates: ['notify.'],
    successToast: channel ? 'Channel saved' : 'Channel created',
    errorToast: false,
  });
  const test = useRpcMutation<ChannelTestResult, { id: string }>('notify.channels.test', {
    invalidates: ['notify.'],
    errorToast: false,
  });

  const screenTest = useScreenTest();
  const [screenTested, setScreenTested] = useState<string | null>(null);

  const isEmail = kind === 'email';
  const isScreen = kind === 'screen';
  const isWebhook = !isEmail && !isScreen;
  const hasSecret = channel?.has_secret ?? false;
  const willHaveSecret = secret === undefined ? hasSecret : secret !== '';

  const form: ChannelForm = {
    id: channel?.id,
    name,
    kind,
    enabled,
    min_severity: minSeverity,
    email,
    secret,
    own_network: ownNetwork,
    screen,
  };
  const params = JSON.stringify(channelSaveParams(form));
  const [opened] = useState(params);
  const problems = tried ? channelProblems(form) : {};

  // A refusal stays beside its field until the next save, or until that is
  // changed — then it is about something that is no longer there.
  const refused = refusalField(save.error);
  const errorOf = (field: ChannelField) => problems[field] ?? (refused === field ? save.error?.message : undefined);
  const edited = <T,>(set: (value: T) => void) => (value: T) => {
    if (save.error) save.reset();
    set(value);
  };

  const fields = useRef<HTMLDivElement>(null);
  const [attempts, setAttempts] = useState(0);
  useEffect(() => {
    if (attempts > 0) goToFirstProblem(fields.current);
  }, [attempts]);
  useEffect(() => {
    if (save.error) goToFirstProblem(fields.current);
  }, [save.error]);

  const trySave = () => {
    setTried(true);
    if (Object.keys(channelProblems(form)).length > 0) {
      setAttempts(attempts + 1);
      return;
    }
    save.mutate(channelSaveParams(form), { onSuccess: onClose });
  };

  /**
   * Escape and a press outside close the drawer, and a screen channel is a
   * dozen choices: those are not thrown away by a slip.
   */
  const close = async () => {
    if (isScreen && params !== opened) {
      const ok = await confirm({
        title: 'Close without saving?',
        description: 'What you have changed in this channel is lost.',
        confirmLabel: 'Close without saving',
        cancelLabel: 'Go on editing',
        tone: 'danger',
      });
      if (!ok) return;
    }
    onClose();
  };

  const runTest = async () => {
    if (!channel) return;
    if (!isScreen) {
      test.mutate({ id: channel.id });
      return;
    }
    setScreenTested(null);
    try {
      setScreenTested(await screenTest.run(channel, params !== opened));
    } catch {
      // Shown from `screenTest.error`, in the form.
    }
  };
  const testError = test.error ?? screenTest.error;

  return (
    <Drawer
      open
      onClose={() => void close()}
      title={channel ? `Edit ${channel.name}` : 'New notification channel'}
      description={
        channel?.builtin ? (
          <>
            <Badge variant="outline" title={BUILTIN_CHANNEL_HELP}>
              Built in
            </Badge>{' '}
            {channelKindHelp(kind)}
          </>
        ) : (
          channelKindHelp(kind)
        )
      }
      footer={
        <>
          {channel && (
            <Button
              icon={Send}
              loading={test.isPending || screenTest.pending}
              disabled={channelSecret(channel) === 'missing'}
              onClick={() => void runTest()}
            >
              {isScreen ? 'Test on every open screen…' : 'Send a test message'}
            </Button>
          )}
          <Button
            variant="primary"
            icon={Save}
            loading={save.isPending}
            disabled={name.trim() === '' || (isWebhook && !willHaveSecret)}
            onClick={trySave}
          >
            Save
          </Button>
        </>
      }
    >
      <div ref={fields} className={styles.form}>
        {/* Before any alert is lost: a channel saved before a rule existed
            and breaking it is not sent to, and this says what to change. */}
        {channel?.refused && (
          <p className={styles.error} role="status">
            Nothing is sent to this channel as it is saved: {channel.refused}.
          </p>
        )}
        {channel?.locked && !channel.refused && (
          <div className={styles.waits} role="status">
            <p className={styles.hint}>{waitsForVault(channel)}</p>
            <Button size="sm" onClick={openVaultGate}>
              Unlock the vault…
            </Button>
          </div>
        )}
        {save.error && refused === null && (
          <p className={styles.error} role="alert">
            {channel && save.error.code === 'not_found'
              ? `${channel.name} was deleted while you had it open, so there is nothing left to save this to.`
              : save.error.message}
          </p>
        )}
        {testError && (
          <p ref={bringIntoView} className={styles.error} role="alert">
            {testError.message}
          </p>
        )}
        {screenTested && (
          <p ref={bringIntoView} className={styles.testResult} role="status">
            A test went to every open screen listening to {channel?.name}. {screenTested}
          </p>
        )}
        {test.data?.sent && (
          <p ref={bringIntoView} className={styles.testResult} role="status">
            Test message delivered
            {test.data.attempts > 1 ? ` after ${formatCount(test.data.attempts)} attempts.` : '.'}
          </p>
        )}

        <Field label="Name" required error={errorOf('name')}>
          <Input
            aria-label="Name"
            placeholder="Night shift"
            value={name}
            onChange={(event) => edited(setName)(event.target.value)}
          />
        </Field>

        <div className={styles.row}>
          <Field
            label="Kind"
            hint={
              !channel
                ? undefined
                : isScreen
                  ? 'Fixed once the channel exists: a screen channel has nothing in common with the others.'
                  : 'Fixed once the channel exists: the vault holds either a URL or a password for it, not both.'
            }
            error={errorOf('kind')}
          >
            <Select
              aria-label="Kind"
              value={kind}
              disabled={Boolean(channel)}
              options={CHANNEL_KINDS.map((value) => ({ value, label: channelKindLabel(value) }))}
              onChange={(event) => edited(setKind)(event.target.value as ChannelKind)}
            />
          </Field>
          <Field label="Only from" hint="Alerts below this severity are not sent to this channel.">
            <Select
              aria-label="Only from"
              value={minSeverity}
              options={SEVERITIES.map((severity) => ({
                value: severity,
                label: `${severityLabel(severity)} and above`,
              }))}
              onChange={(event) => setChosenFloor(event.target.value as Severity)}
            />
          </Field>
        </div>

        {isScreen && (
          <ScreenChannelFields
            id={channel?.id}
            value={screen}
            onChange={edited(setScreen)}
            floor={minSeverity}
            problems={{
              repeat_every_s: errorOf('repeat_every_s'),
              repeat_max: errorOf('repeat_max'),
              quiet: errorOf('quiet'),
            }}
          />
        )}
        {isEmail && (
          <>
            <div className={styles.row}>
              <Field label="SMTP host" required error={errorOf('host')}>
                <Input
                  aria-label="SMTP host"
                  mono
                  value={email.host}
                  onChange={(event) => edited(setEmail)({ ...email, host: event.target.value })}
                />
              </Field>
              <Field label="Port">
                <Input
                  aria-label="Port"
                  type="number"
                  value={String(email.port)}
                  onChange={(event) => setEmail({ ...email, port: Number(event.target.value) || 587 })}
                />
              </Field>
              <Field
                label="STARTTLS"
                hint="A log-in is only ever made after STARTTLS: with Never, leave the user name and password empty."
                error={errorOf('starttls')}
              >
                <Select
                  aria-label="STARTTLS"
                  value={email.starttls}
                  options={[
                    { value: 'auto', label: 'When the server offers it' },
                    { value: 'required', label: 'Required' },
                    { value: 'never', label: 'Never' },
                  ]}
                  onChange={(event) => edited(setEmail)({ ...email, starttls: event.target.value })}
                />
              </Field>
            </div>
            <div className={styles.row}>
              <Field label="Username">
                <Input
                  aria-label="Username"
                  value={email.username}
                  onChange={(event) => edited(setEmail)({ ...email, username: event.target.value })}
                />
              </Field>
              <Field label="From" required error={errorOf('from')}>
                <Input
                  aria-label="From"
                  placeholder="nocturne@example.com"
                  value={email.from}
                  onChange={(event) => edited(setEmail)({ ...email, from: event.target.value })}
                />
              </Field>
            </div>
            <Field label="To" required hint="One or more addresses; press Enter after each." error={errorOf('to')}>
              <TagInput
                aria-label="To"
                value={email.to}
                onChange={(to) => edited(setEmail)({ ...email, to })}
                placeholder="oncall@example.com"
              />
            </Field>
            <SecretField
              label="Password"
              help="The SMTP password, kept in the vault."
              isSet={hasSecret}
              value={secret}
              onChange={edited(setSecret)}
              onReset={() => edited(setSecret)(undefined)}
            />
          </>
        )}
        {isWebhook && (
          <>
            <SecretField
              label="Webhook URL"
              help={
                kind === 'webhook'
                  ? 'Where the JSON is posted. It is a secret: it is kept in the vault and never shown again.'
                  : 'The incoming-webhook URL. It is the secret itself: anyone holding it can post to that channel.'
              }
              placeholder="https://…"
              isSet={hasSecret}
              value={secret}
              onChange={edited(setSecret)}
              onReset={() => edited(setSecret)(undefined)}
              error={errorOf('url')}
            />
            <div className={styles.stackTight}>
              <Checkbox
                checked={ownNetwork}
                aria-describedby={ownNetworkHelp}
                aria-invalid={refused === 'own_network' || undefined}
                onChange={(event) => edited(setOwnNetwork)(event.target.checked)}
              >
                The receiver is on my own network
              </Checkbox>
              <p id={ownNetworkHelp} className={refused === 'own_network' ? styles.error : styles.hint}>
                {errorOf('own_network') ??
                  'Only then may the URL start with http://. Over http:// the URL — which lets anyone post to the receiver — and every alert cross the network as text anybody on the way can read. A user name or password in an http:// URL is refused either way. Leave this off for Slack, Teams, Discord and anything on the internet.'}
              </p>
            </div>
          </>
        )}

        <Switch checked={enabled} onChange={(event) => setEnabled(event.target.checked)}>
          Channel is on
        </Switch>

        {isScreen && !enabled && (
          <p className={styles.hint}>
            Switched off, it makes no sound, shows no line and no system notification on any screen. The alerts are still on
            the Alerts tab.
          </p>
        )}
        {isWebhook && !willHaveSecret && (
          <p className={styles.hint}>A webhook channel cannot be saved without the URL it posts to.</p>
        )}
        {channel && channelSecret(channel) === 'missing' && (
          <p className={styles.hint}>
            This channel has no secret stored, so it cannot send anything until one is set.
          </p>
        )}
      </div>
    </Drawer>
  );
}
