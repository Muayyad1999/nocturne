/**
 * The reads every tab shares, and the one write they all offer.
 *
 * Each query names the events that make it stale, so the screen follows the
 * backend instead of polling it: a poll publishes `monitor.polled` and
 * `devices.state`, an alert publishes `alerts.changed`, and editing a rule,
 * a window or a channel publishes `monitor.status_changed`.
 */

import { useQueryClient } from '@tanstack/react-query';
import { useEffect } from 'react';
import { rpcQueryKey, useRpc, useRpcMutation } from '@/api/hooks';
import type { DeviceRow } from '@/api/types/core';
import type {
  Alert,
  AlertSummary,
  ChannelRow,
  ChannelTestResult,
  IdParams,
  JobStarted,
  MaintenanceWindow,
  MonitorStatus,
  PollNowParams,
} from '@/api/types/monitor';
import { useIsDesktop, useThisScreen } from '@/app/LocalAlerts';
import { confirm } from '@/design/Dialog';
import { formatCount } from '@/lib/format';

/**
 * Which RPC methods this build answers. Nocturne is assembled from feature
 * crates, so monitoring may simply not be there; asking once lets the screen
 * say so instead of showing controls that fail.
 */

export function useMonitorStatus() {
  return useRpc<MonitorStatus>('monitor.status', undefined, {
    invalidateOn: ['monitor.status_changed', 'devices.changed'],
    // `polls_per_min` and the last cycle time move on their own; there is no
    // event for a number that changes because time passed.
    refetchInterval: 15_000,
  });
}

export function useDevices() {
  return useRpc<DeviceRow[]>('devices.list', undefined, {
    invalidateOn: ['devices.changed', 'devices.state'],
  });
}

export function useAlertSummary() {
  return useRpc<AlertSummary>('alerts.summary', undefined, { invalidateOn: ['alerts.changed'] });
}

/**
 * Every alert that has not resolved yet. The tabs that want to know what is
 * open for one device narrow *this* list rather than counting problems of
 * their own: the backend raises one alert for one cause — a device that is
 * down suppresses its interface and threshold alerts — and a count worked out
 * from anything else would contradict `alerts.summary`.
 */
export function useOpenAlerts() {
  return useRpc<Alert[]>('alerts.list', { state: 'open', limit: 2000 }, { invalidateOn: ['alerts.changed'] });
}

export function useMaintenance() {
  return useRpc<MaintenanceWindow[]>('maintenance.list', undefined, {
    invalidateOn: ['monitor.status_changed'],
  });
}

export function useChannels() {
  return useRpc<ChannelRow[]>('notify.channels.list', undefined, {
    // `refused` can be the vault's word — locked, until the master password is
    // given — and no channel has changed when that is over.
    invalidateOn: ['monitor.status_changed', 'vault.changed'],
  });
}

/**
 * One alert by its id; null asks for nothing. An answer kept from an earlier
 * look is asked for again on every opening: what happened to the alert while
 * nobody had it open was not listened for, and "Firing" about one that
 * somebody has taken since would be acted on.
 */
export function useAlert(id: string | null) {
  const queryClient = useQueryClient();
  const read = useRpc<Alert>('alerts.get', { id }, { enabled: id !== null, invalidateOn: ['alerts.changed'] });
  useEffect(() => {
    if (id === null) return;
    // Not a second time when the first answer is still on its way.
    void queryClient.invalidateQueries({ queryKey: rpcQueryKey('alerts.get', { id }), exact: true }, { cancelRefetch: false });
  }, [queryClient, id]);
  return read;
}

/**
 * A test of a screen channel: it sounds in every room with a screen that
 * listens, so it asks first. What came of it is said by the caller: the
 * engine cannot know which screens are open, and must not be quoted as if it
 * did.
 */
export function useScreenTest() {
  const test = useRpcMutation<ChannelTestResult, IdParams>('notify.channels.test', {
    invalidates: ['notify.'],
    errorToast: false,
  });
  const [{ listen }] = useThisScreen();
  const desktop = useIsDesktop();

  return {
    pending: test.isPending,
    error: test.error,
    /** Resolves with what to say once the test is out, or null when it was not sent. */
    run: async (channel: Pick<ChannelRow, 'id' | 'name'>, unsaved = false): Promise<string | null> => {
      const ok = await confirm({
        title: 'Play a test on every open screen?',
        description: `Every screen listening to ${channel.name} will play a test now. It says that it is a test and that no device is in trouble.${
          unsaved ? ' The test uses the channel as it was last saved, without what you have changed here.' : ''
        }`,
        confirmLabel: 'Play the test',
      });
      if (!ok) return null;
      await test.mutateAsync({ id: channel.id });
      const here = desktop || listen === 'all' || listen.includes(channel.id);
      return here
        ? 'On this one, the line across the top says so, and why if it made no sound.'
        : 'This one does not listen to it (Settings → This screen).';
    },
  };
}

/** Open alerts by device id, worst first — the same rows the Alerts tab shows. */
export function alertsByDevice(alerts: readonly Alert[] | undefined): Map<string, Alert[]> {
  const byDevice = new Map<string, Alert[]>();
  for (const alert of alerts ?? []) {
    if (!alert.device_id) continue;
    const list = byDevice.get(alert.device_id);
    if (list) list.push(alert);
    else byDevice.set(alert.device_id, [alert]);
  }
  return byDevice;
}

/**
 * "Poll now": probing devices touches them, so it says how many and which
 * before it does. The work runs as a job; the status bar shows it running.
 */
export function usePollNow() {
  const poll = useRpcMutation<JobStarted, PollNowParams>('monitor.poll_now', {
    errorToast: 'The poll could not be started',
  });

  return {
    pending: poll.isPending,
    /** `what` names the devices for the question: "CORE-SW1", "6 devices". */
    run: async (deviceIds: readonly string[], what: string) => {
      if (deviceIds.length === 0) return;
      const ok = await confirm({
        title: `Poll ${what} now?`,
        description:
          deviceIds.length === 1
            ? 'Nocturne probes the device immediately instead of waiting for its next turn.'
            : `Nocturne probes all ${formatCount(deviceIds.length)} of them immediately instead of waiting for their next turn.`,
        confirmLabel: 'Poll now',
      });
      if (!ok) return;
      poll.mutate({ device_ids: [...deviceIds] });
    },
  };
}
