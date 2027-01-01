/**
 * Local alerts in the shell (`docs/dev/spec-local-alerts.md`, "What a screen
 * does"). Mounted once, right after the skip link, so it works on every page
 * and not only while Monitoring is open. It renders nothing and starts
 * nothing until the build is known to answer `notify.channels.list` — not
 * while that answer is pending, and not under the mock transport.
 */

import { useQueryClient, type UseQueryResult } from '@tanstack/react-query';
import { useEffect, useEffectEvent, useState } from 'react';
import { useNavigate } from 'react-router';
import { rpc, subscribe, type RpcError } from '@/api/client';
import { useConnection } from '@/api/connection';
import { rpcQueryKey, useHasMethod, useRpc } from '@/api/hooks';
import type { Alert } from '@/api/types/monitor';
import { setTitleMark } from '@/app/Header/pageHeader';
import { notifications, type ToastTone } from '@/design/Toast';
import { AckDialog } from './AckDialog';
import { createAttention } from './attention';
import { pageNotifier } from './browserNotify';
import { useLocalAlertCommands } from './commands';
import { browserElection } from './election';
import { pageGate } from './gate';
import { LiveRegions } from './LiveRegions';
import { useMonitoringOff, useMonitoringOnAgainAt } from './monitoringOff';
import { ownSoundBuffer } from './ownSound';
import { getThisScreen } from './prefs';
import { reachable } from './reach';
import { createRuntime, type Runtime } from './runtime';
import { severityWord } from './severity';
import { browserSpeech, createSpeaker } from './speech';
import { useSoundStatusItem } from './statusItem';
import { alertPath, Strip } from './Strip';
import { useChannelQuery, useIsDesktop, useThisScreen } from './thisScreen';

/** How often a list that could not be read is asked for again. */
const ASK_AGAIN_MS = 10_000;

/**
 * Asks again while the last answer was a failure. A failed read is not
 * retried by itself (`api/queryClient.ts`): a screen shows it with a button.
 * This has no screen to show it on, and until it is answered nothing here
 * rings — on a wall nobody is looking at for that. A build that does not know
 * the method (the mock transport) never will, and is not asked again.
 */
function useAskAgain({ error, refetch }: Pick<UseQueryResult<unknown, RpcError>, 'error' | 'refetch'>): void {
  const failed = error !== null && error.code !== 'unknown_method';
  useEffect(() => {
    if (!failed) return;
    const timer = setInterval(() => void refetch(), ASK_AGAIN_MS);
    return () => clearInterval(timer);
  }, [failed, refetch]);
}

/**
 * Calls back each time the event stream opens. No event tells of what
 * happened while it was closed: in a break, and also on a page that had read
 * what is firing before its stream was there.
 */
function onOnline(callback: () => void): () => void {
  return useConnection.subscribe((connection, previous) => {
    if (connection.state === 'online' && previous.state !== 'online') callback();
  });
}

const BELL_TONE: Record<Alert['severity'], ToastTone> = {
  critical: 'error',
  high: 'error',
  medium: 'warning',
  low: 'info',
  info: 'info',
};

/** A line in the bell for an alert that rang here, so a person coming back sees what sounded. */
function bell(alert: Alert): void {
  const device = alert.device && `${alert.device}${alert.lab ? ' (lab)' : ''}`;
  notifications.record(BELL_TONE[alert.severity] ?? 'info', `${severityWord(alert.severity)} alert: ${alert.title}`, {
    description: [device, alert.rule_name].filter(Boolean).join(' · '),
  });
}

function localStorageIfAny(): Storage | undefined {
  try {
    return globalThis.localStorage;
  } catch {
    return undefined;
  }
}

export function LocalAlerts() {
  // The answer `useHasMethod` reads.
  useAskAgain(useRpc<string[]>('app.methods'));
  const enabled = useHasMethod('notify.channels.list') === true;
  return enabled ? <LocalAlertsOn /> : null;
}

function LocalAlertsOn() {
  const channels = useChannelQuery();
  const rows = channels.data;
  const desktop = useIsDesktop();
  const [prefs] = useThisScreen();
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const [runtime, setRuntime] = useState<Runtime | null>(null);
  const monitoringOff = useMonitoringOff();
  const onAgainAt = useMonitoringOnAgainAt();

  // Read at the moment of the click on a notification, so the runtime is not
  // made again each time the page moves.
  const open = useEffectEvent((alertId: string | null) => {
    window.focus();
    void navigate(alertId ? alertPath(alertId) : '/monitoring/alerts');
  });

  useEffect(() => {
    const gate = pageGate();
    const instance = createRuntime({
      rpc,
      subscribe,
      onOnline,
      refreshChannels: () => void queryClient.invalidateQueries({ queryKey: rpcQueryKey('notify.channels.list'), exact: true }),
      localNow: Date.now,
      desktop,
      gate,
      speaker: createSpeaker(browserSpeech()),
      election: browserElection(desktop),
      attention: desktop
        ? null
        : createAttention({
            document,
            reducedMotion: () => window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false,
            setMark: setTitleMark,
          }),
      notifier: pageNotifier(desktop, (alertId) => open(alertId)),
      storage: localStorageIfAny(),
      ownSound: (context) => ownSoundBuffer(context),
      bell,
      target: document,
      window,
    });
    instance.start(getThisScreen());
    setRuntime(instance);
    const unreachable = reachable(instance);
    return () => {
      unreachable();
      instance.dispose();
    };
  }, [desktop, queryClient]);

  useEffect(() => {
    runtime?.setChannels(rows);
  }, [runtime, rows]);

  useAskAgain(channels);

  const monitored = monitoringOff === null;
  useEffect(() => {
    runtime?.setMonitored(monitored, onAgainAt);
  }, [runtime, monitored, onAgainAt]);

  useEffect(() => {
    runtime?.setPrefs(prefs);
  }, [runtime, prefs]);

  useSoundStatusItem(monitoringOff);
  useLocalAlertCommands();

  return (
    <>
      {runtime && <Strip runtime={runtime} monitoringOff={monitoringOff} />}
      <LiveRegions />
      {runtime && <AckDialog runtime={runtime} />}
    </>
  );
}
