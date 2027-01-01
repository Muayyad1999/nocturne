/**
 * What Nocturne goes by when it signs in to cameras, recorders and other
 * devices with a web page: what became of each login, and the certificates it
 * recognises the devices by.
 *
 * Such a device locks an account after a few wrong tries, and then nobody gets
 * in, the recorder included. So the program stops after the first refusal, and
 * the next step is a person's. This is where that step is made.
 */

import { Cctv, LogIn, RotateCcw, ShieldCheck, Trash } from 'lucide-react';
import { useMemo, useState } from 'react';
import { useHasMethod, useRpc, useRpcMutation } from '@/api/hooks';
import type {
  CertificateForgetParams,
  Credential,
  DeviceRow,
  LoginForgetParams,
  LoginState,
  RefusedCertificate,
  TrustedCertificate,
} from '@/api/types/core';
import { certificateId, lookAtCertificate, useRefusedCertificates } from '@/app/CertificateDialog';
import { Button } from '@/design/Button';
import { confirm } from '@/design/Dialog';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { StatusPill } from '@/design/StatusPill';
import { Table, type TableColumn } from '@/design/Table';
import { TimeAgo } from '@/design/TimeAgo';
import { toast } from '@/design/Toast';
import { plural } from '@/lib/format';
import { formatDate } from '@/lib/time';
import { Group } from '../parts';
import styles from '../Settings.module.css';
import { LoginDrawer, type LoginAt } from './LoginDrawer';
import { countOf, loginId, stateOf } from './words';

export function DeviceTrust() {
  return useHasMethod('logins.state') === true ? <LoginsAndCertificates /> : null;
}

/** A device by its name, and its address where there is room for it. */
function DeviceName({ device }: { device: DeviceRow | undefined }) {
  // Added or removed a moment ago: the list of devices is read anew by itself.
  if (!device) return <span className={styles.muted}>Not in the list of devices</span>;
  return (
    <span className={styles.refused} title={`${device.name} (${device.address})`}>
      <span className={styles.refusedName}>{device.name}</span>
      <span className={styles.refusedAddress}>{device.address}</span>
    </span>
  );
}

type Certificate = TrustedCertificate & { refused?: RefusedCertificate };

function LoginsAndCertificates() {
  const [at, setAt] = useState<LoginAt | null>(null);
  const devices = useRpc<DeviceRow[]>('devices.list', undefined, { invalidateOn: ['devices.changed'] });
  const credentials = useRpc<Credential[]>('credentials.list', undefined, { invalidateOn: ['credentials.changed'] });
  const logins = useRpc<LoginState[]>('logins.state', undefined, {
    invalidateOn: ['logins.changed', 'devices.changed', 'credentials.changed'],
  });
  const trusted = useRpc<TrustedCertificate[]>('certificates.list', undefined, {
    invalidateOn: ['certificates.changed', 'connect.certificate_changed', 'devices.changed'],
  });
  const refused = useRefusedCertificates();

  const byId = useMemo(() => new Map(devices.data?.map((device) => [device.id, device])), [devices.data]);
  const nameOf = (id: string) => byId.get(id)?.name ?? '';
  const loginName = (id: string | null) =>
    id === null ? 'Typed by hand' : (credentials.data?.find((entry) => entry.id === id)?.name ?? 'A stored login');

  const again = useRpcMutation<LoginState[], LoginForgetParams>('logins.forget', {
    invalidates: ['logins.'],
    errorToast: 'The login is still not used',
  });
  const forget = useRpcMutation<{ forgotten: number }, CertificateForgetParams>('certificates.forget', {
    invalidates: ['certificates.'],
    errorToast: 'The certificate was not forgotten',
  });

  const certificates = useMemo(() => {
    const waiting = new Map(refused.data?.map((entry) => [certificateId(entry), entry]));
    return (trusted.data ?? []).map((entry): Certificate => ({ ...entry, refused: waiting.get(certificateId(entry)) }));
  }, [trusted.data, refused.data]);

  const allowAgain = (login: LoginState) =>
    again.mutate(
      { device_id: login.device_id },
      { onSuccess: () => toast.success(`Nocturne signs in to ${nameOf(login.device_id)} by itself again`) },
    );

  const stopped = useMemo(
    () => [...new Set((logins.data ?? []).filter((login) => login.stopped).map((login) => login.device_id))],
    [logins.data],
  );
  /** One password was changed on forty cameras, and that is one decision. */
  const onAllAgain = async () => {
    const devices = plural(stopped.length, 'device');
    const confirmed = await confirm({
      title: `Use the logins at ${devices} again?`,
      description:
        'Do this when the passwords are right again. Where one is still wrong it costs one more wrong try, never the last before the lock, and then it stops there again.',
      confirmLabel: 'Use them again',
    });
    if (!confirmed) return;
    again.mutate(
      { device_ids: stopped },
      { onSuccess: () => toast.success(`Nocturne signs in to ${devices} by itself again`) },
    );
  };

  const onForget = async (certificate: Certificate) => {
    const name = nameOf(certificate.device_id);
    const confirmed = await confirm({
      title: `Forget the certificate of ${name}?`,
      description: `Whatever answers at port ${certificate.port} next is taken for the device, and its certificate is remembered. Do this only when you know that it was given a new one.`,
      confirmLabel: 'Forget it',
      tone: 'danger',
    });
    if (!confirmed) return;
    forget.mutate(
      { device_id: certificate.device_id, port: certificate.port },
      { onSuccess: () => toast.success(`Forgot the certificate of ${name}`) },
    );
  };

  const open = (login: LoginState) => setAt({ device_id: login.device_id, login: loginId(login) });

  const loginColumns: TableColumn<LoginState>[] = [
    {
      id: 'device',
      header: 'Device',
      required: true,
      sortValue: (login) => nameOf(login.device_id),
      cell: (login) => <DeviceName device={byId.get(login.device_id)} />,
    },
    {
      id: 'login',
      header: 'Login',
      width: 130,
      sortValue: (login) => loginName(login.credential_id),
      cell: (login) => (
        <span title={loginName(login.credential_id)}>
          {loginName(login.credential_id)}
          {login.list === 'onvif' && ' (ONVIF)'}
        </span>
      ),
    },
    {
      id: 'word',
      header: 'State',
      width: 164,
      required: true,
      sortValue: (login) => stateOf(login).order,
      cell: (login) => {
        const { tone, label } = stateOf(login);
        return <StatusPill tone={tone}>{label}</StatusPill>;
      },
    },
    {
      id: 'tries',
      header: 'Our wrong tries',
      width: 142,
      align: 'right',
      sortValue: (login) => login.tries,
      cell: countOf,
    },
    {
      id: 'at',
      header: 'Last heard',
      width: 110,
      align: 'right',
      defaultHidden: true,
      sortValue: (login) => login.at ?? 0,
      cell: (login) => <TimeAgo at={login.at} />,
    },
    {
      id: 'open',
      header: 'Decide',
      width: 114,
      align: 'right',
      required: true,
      cell: (login) => (
        // A device has a row for each login: by its name alone two buttons sound alike.
        <Button
          size="sm"
          aria-label={`Look at it… ${nameOf(login.device_id)}, ${loginName(login.credential_id)}`}
          onClick={() => open(login)}
        >
          Look at it…
        </Button>
      ),
    },
  ];

  const certificateColumns: TableColumn<Certificate>[] = [
    {
      id: 'device',
      header: 'Device',
      required: true,
      sortValue: (entry) => nameOf(entry.device_id),
      cell: (entry) => <DeviceName device={byId.get(entry.device_id)} />,
    },
    { id: 'port', header: 'Port', width: 76, align: 'right', mono: true, sortValue: (entry) => entry.port, cell: (entry) => entry.port },
    {
      id: 'state',
      header: 'Shows',
      width: 130,
      required: true,
      sortValue: (entry) => (entry.refused ? 0 : 1),
      cell: (entry) =>
        entry.refused ? <StatusPill tone="crit">Another one</StatusPill> : <StatusPill tone="ok">The same</StatusPill>,
    },
    {
      id: 'sha256',
      header: 'SHA-256 fingerprint',
      width: 170,
      mono: true,
      sortValue: (entry) => entry.sha256,
      cell: (entry) => <span title={entry.sha256}>{entry.sha256}</span>,
    },
    {
      id: 'subject',
      header: 'Says it is for',
      width: 160,
      defaultHidden: true,
      sortValue: (entry) => entry.subject ?? '',
      cell: (entry) => entry.subject ?? '',
    },
    {
      id: 'until',
      header: 'Good until',
      width: 110,
      align: 'right',
      defaultHidden: true,
      sortValue: (entry) => entry.until ?? 0,
      cell: (entry) => formatDate(entry.until),
    },
    {
      id: 'first_seen',
      header: 'First seen',
      width: 112,
      align: 'right',
      sortValue: (entry) => entry.first_seen,
      cell: (entry) => <TimeAgo at={entry.first_seen} />,
    },
    {
      id: 'judge',
      header: 'Decide',
      width: 114,
      align: 'right',
      cell: (entry) =>
        entry.refused && (
          <Button
            size="sm"
            aria-label={`Look at the certificate… ${nameOf(entry.device_id)}`}
            onClick={() => lookAtCertificate(entry)}
          >
            Look at it…
          </Button>
        ),
    },
  ];

  return (
    <>
      <Group
        title="Logins at cameras and recorders"
        description="These devices lock an account after a few wrong tries. Nocturne counts its own, stops after the first refusal, and never uses the last one before the lock."
        actions={
          <>
            {stopped.length > 1 && (
              <Button icon={RotateCcw} loading={again.isPending} onClick={() => void onAllAgain()}>
                {`Use all ${stopped.length} again…`}
              </Button>
            )}
            <Button icon={LogIn} onClick={() => setAt({ device_id: null })}>
              Try a login…
            </Button>
          </>
        }
      >
        <Table
          className={styles.table}
          id="device-logins"
          aria-label="Logins at cameras and recorders"
          columns={loginColumns}
          rows={logins.data ?? []}
          rowKey={loginId}
          onRowActivate={open}
          loading={logins.isPending || devices.isPending}
          maxHeight={360}
          defaultSort={{ columnId: 'word', direction: 'asc' }}
          rowActions={(login) => [
            { label: 'Try it by hand…', icon: LogIn, onSelect: () => open(login) },
            {
              label: 'Use it by itself again',
              icon: RotateCcw,
              disabled: !login.stopped,
              onSelect: () => allowAgain(login),
            },
          ]}
          empty={
            logins.isError ? (
              <ErrorState
                size="compact"
                title="The logins could not be read"
                error={logins.error}
                onRetry={() => void logins.refetch()}
              />
            ) : (
              <EmptyState
                size="compact"
                icon={Cctv}
                title="No login yet"
                description="A camera or recorder with a login is listed here. The first time, somebody tries the login by hand."
              />
            )
          }
        />
      </Group>

      <Group
        title="Certificates of devices"
        description="A device makes its own certificate, so nobody vouches for it. Nocturne remembers the first one each showed, and sends nothing to a device that shows another until somebody has judged it."
      >
        {refused.isError && (
          <ErrorState
            size="compact"
            title="Whether a certificate is refused could not be read"
            error={refused.error}
            onRetry={() => void refused.refetch()}
          />
        )}
        <Table
          className={styles.table}
          id="device-certificates"
          aria-label="Certificates of devices"
          columns={certificateColumns}
          rows={certificates}
          rowKey={certificateId}
          onRowActivate={(entry) => entry.refused && lookAtCertificate(entry)}
          loading={trusted.isPending || devices.isPending}
          maxHeight={360}
          defaultSort={{ columnId: 'state', direction: 'asc' }}
          rowActions={(entry) => [
            ...(entry.refused
              ? [{ label: 'Look at it…', icon: ShieldCheck, onSelect: () => lookAtCertificate(entry) }]
              : []),
            { label: 'Forget it…', icon: Trash, tone: 'danger', onSelect: () => void onForget(entry) },
          ]}
          empty={
            trusted.isError ? (
              <ErrorState
                size="compact"
                title="The certificates could not be read"
                error={trusted.error}
                onRetry={() => void trusted.refetch()}
              />
            ) : (
              <EmptyState
                size="compact"
                icon={ShieldCheck}
                title="No certificate yet"
                description="The first time Nocturne signs in to a device over HTTPS, the certificate it shows is recorded here."
              />
            )
          }
        />
      </Group>

      <LoginDrawer
        at={at}
        onChange={setAt}
        devices={devices.data ?? []}
        credentials={credentials.data ?? []}
        logins={logins.data ?? []}
        onUseAgain={allowAgain}
        using={again.isPending}
      />
    </>
  );
}
