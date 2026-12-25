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
 */

import { Save, Send } from 'lucide-react';
import { useId, useState } from 'react';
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
import { Button } from '@/design/Button';
import { Checkbox } from '@/design/Checkbox';
import { Drawer } from '@/design/Drawer';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Select } from '@/design/Select';
import { Switch } from '@/design/Switch';
import { TagInput } from '@/design/TagInput';
import { formatCount } from '@/lib/format';
import { channelSaveParams, refusalField } from './channelForm';
import styles from './Monitoring.module.css';
import { SecretField } from './SecretField';
import { SEVERITIES, severityLabel, waitsForVault } from './vocab';

const KINDS: readonly { value: ChannelKind; label: string; help: string }[] = [
  { value: 'webhook', label: 'Webhook', help: 'A JSON POST of the alert itself.' },
  { value: 'slack', label: 'Slack', help: 'An incoming webhook URL from a Slack app.' },
  { value: 'teams', label: 'Microsoft Teams', help: 'An incoming webhook URL from a Teams connector.' },
  { value: 'discord', label: 'Discord', help: 'A channel webhook URL from Discord.' },
  { value: 'email', label: 'E-mail', help: 'SMTP submission, with STARTTLS where the server offers it.' },
];

const EMPTY_EMAIL: EmailSettings = {
  host: '',
  port: 587,
  starttls: 'auto',
  username: '',
  from: '',
  to: [],
};

export interface ChannelDrawerProps {
  channel: ChannelRow | null;
  onClose: () => void;
}

export function ChannelDrawer({ channel, onClose }: ChannelDrawerProps) {
  const [name, setName] = useState(channel?.name ?? '');
  const [kind, setKind] = useState<ChannelKind>(channel?.kind ?? 'slack');
  const [enabled, setEnabled] = useState(channel?.enabled ?? true);
  const [minSeverity, setMinSeverity] = useState<Severity>(channel?.min_severity ?? 'info');
  const [email, setEmail] = useState<EmailSettings>(channel?.email ?? EMPTY_EMAIL);
  /** `undefined` leaves the stored secret alone; `''` clears it. */
  const [secret, setSecret] = useState<string | undefined>(undefined);
  const [ownNetwork, setOwnNetwork] = useState(channel?.own_network ?? false);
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

  const isEmail = kind === 'email';
  const hasSecret = channel?.has_secret ?? false;
  const willHaveSecret = secret === undefined ? hasSecret : secret !== '';

  // A refusal stays beside its field until the next save, or until that is
  // changed — then it is about something that is no longer there.
  const refused = refusalField(save.error);
  const errorOf = (field: ChannelField) => (refused === field ? save.error?.message : undefined);
  const edited = <T,>(set: (value: T) => void) => (value: T) => {
    if (save.error) save.reset();
    set(value);
  };

  return (
    <Drawer
      open
      onClose={onClose}
      title={channel ? `Edit ${channel.name}` : 'New notification channel'}
      description={KINDS.find((entry) => entry.value === kind)?.help}
      footer={
        <>
          {channel && (
            <Button
              icon={Send}
              loading={test.isPending}
              disabled={!channel.has_secret && channel.kind !== 'email'}
              onClick={() => test.mutate({ id: channel.id })}
            >
              Send a test message
            </Button>
          )}
          <Button
            variant="primary"
            icon={Save}
            loading={save.isPending}
            disabled={name.trim() === '' || (!isEmail && !willHaveSecret)}
            onClick={() =>
              save.mutate(
                channelSaveParams({
                  id: channel?.id,
                  name,
                  kind,
                  enabled,
                  min_severity: minSeverity,
                  email,
                  secret,
                  own_network: ownNetwork,
                }),
                { onSuccess: onClose },
              )
            }
          >
            Save
          </Button>
        </>
      }
    >
      <div className={styles.form}>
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
            {save.error.message}
          </p>
        )}
        {test.error && (
          <p className={styles.error} role="alert">
            {test.error.message}
          </p>
        )}
        {test.data?.sent && (
          <p className={styles.testResult} role="status">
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
              channel
                ? 'Fixed once the channel exists: the vault holds either a URL or a password for it, not both.'
                : undefined
            }
            error={errorOf('kind')}
          >
            <Select
              aria-label="Kind"
              value={kind}
              disabled={Boolean(channel)}
              options={KINDS.map((entry) => ({ value: entry.value, label: entry.label }))}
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
              onChange={(event) => setMinSeverity(event.target.value as Severity)}
            />
          </Field>
        </div>

        {isEmail ? (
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
        ) : (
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

        {!isEmail && !willHaveSecret && (
          <p className={styles.hint}>A webhook channel cannot be saved without the URL it posts to.</p>
        )}
        {channel && !channel.has_secret && (
          <p className={styles.hint}>
            This channel has no secret stored, so it cannot send anything until one is set.
          </p>
        )}
      </div>
    </Drawer>
  );
}
