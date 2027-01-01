/**
 * What a device was asked for and does not have.
 *
 * That is an answer, and no failure: a small switch has no list of its parts
 * and never will. But where only its SNMP agent has none and the device has a
 * command for it, the person is told that there is another way to it, and what
 * that way costs.
 */

import { useMemo } from 'react';
import { useRpc, useRpcMutation } from '@/api/hooks';
import type {
  CollectAbsence,
  CollectFailuresParams,
  Kind,
  SettingsGetParams,
  SettingsSetParams,
} from '@/api/types/core';
import type { MonitorSettings } from '@/api/types/monitor';
import { Button } from '@/design/Button';
import { confirm } from '@/design/Dialog';
import { TimeAgo } from '@/design/TimeAgo';
import { toast } from '@/design/Toast';
import { plural } from '@/lib/format';
import { SOURCE_LABEL } from './device';
import styles from './Absent.module.css';

/** What a device said it does not have, kept up with as it is read. */
export function useAbsences(deviceId: string): ReadonlyMap<Kind, CollectAbsence> {
  const absences = useRpc<CollectAbsence[]>(
    'collect.absent',
    { id: deviceId } satisfies CollectFailuresParams,
    { invalidateOn: ['collect.absent', 'collect.updated', 'devices.changed'] },
  );
  return useMemo(
    () => new Map((absences.data ?? []).map((absence) => [absence.kind, absence])),
    [absences.data],
  );
}

/** In text elements alone: it stands on a card and in the sentence of an empty state. */
export function Absent({ absence }: { absence: CollectAbsence }) {
  return (
    <span className={styles.absent}>
      <span>
        The device was asked <TimeAgo at={absence.at} /> over{' '}
        {SOURCE_LABEL[absence.source] ?? absence.source}, and has none to give:{' '}
        {absence.message.replace(/\.$/, '')}.
        {absence.nor_over_cli !== undefined && (
          <>
            {' '}
            Its command line had none either, <TimeAgo at={absence.nor_over_cli} />.
          </>
        )}
      </span>
      {absence.over_cli && <OtherWay />}
    </span>
  );
}

/** The command line has it. Whether it is asked by itself is one setting, for every device. */
function OtherWay() {
  const settings = useRpc<MonitorSettings>(
    'settings.get',
    { section: 'monitoring' } satisfies SettingsGetParams,
    { invalidateOn: ['settings.changed'] },
  );
  const save = useRpcMutation<MonitorSettings, SettingsSetParams>('settings.set', {
    invalidates: ['settings.'],
    errorToast: 'The setting was not saved',
  });
  const off = settings.data?.tables_over_cli === false;
  /** As often as its own interval says, and no more often than tables are read at all. */
  const seconds = Math.max(
    settings.data?.cli_interval_s ?? 300,
    settings.data?.tables_interval_s ?? 300,
  );
  const every = plural(Math.max(1, Math.round(seconds / 60)), 'minute');

  const switchOn = async () => {
    const confirmed = await confirm({
      title: 'Read tables over the command line too?',
      description: `Nocturne then signs in to each device that has an SNMP agent and a login every ${every}, not only to this one. The sign-ins stand in the devices’ logs, and in those of a RADIUS or TACACS+ server.`,
      confirmLabel: 'Sign in and read them',
    });
    if (!confirmed) return;
    await save.mutateAsync({ section: 'monitoring', value: { tables_over_cli: true } });
    toast.success('Tables are read over the command line too');
  };

  return (
    <>
      <span>
        Its command line can say it.{' '}
        {off
          ? 'Collect it to sign in once. Monitoring does not sign in to devices for their tables.'
          : 'Collect it to sign in now.'}
      </span>
      {off && (
        <Button size="sm" variant="ghost" loading={save.isPending} onClick={() => void switchOn()}>
          Keep it read over the command line…
        </Button>
      )}
    </>
  );
}
