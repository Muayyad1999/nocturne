/**
 * "Ping it": three echo requests and one line about them. It is what can be
 * tried when a device is only watched for being there, and the question to ask
 * next when one is silent over SNMP.
 *
 * The probe belongs to the toolbox, which a build may be without, so the
 * button is only offered when this one answers `probe.ping`.
 */

import { CircleCheck, CircleX, TriangleAlert } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { useRpc, useRpcMutation } from '@/api/hooks';
import type { Job } from '@/api/types/core';
import type { PingParams, PingResult, StartedProbe } from '@/api/types/toolbox';
import { Icon } from '@/design/Icon';
import { formatNumber } from '@/lib/format';
import { Quoted } from '@/pages/config/Quoted';
import { hostOf } from './monitoring';
import { bringIntoSight } from './sight';
import { TestResultPending } from './TestResult';
import styles from './TestResult.module.css';

/** Enough to tell a device that drops one from a device that is not there. */
const PINGS = 3;

export interface Ping {
  /** Something is on the screen: it runs, or it has answered. */
  asked: boolean;
  running: boolean;
  /** What was found, once it ended. */
  words: PingWords | null;
  start: (address: string) => Promise<void>;
  clear: () => void;
}

export interface PingWords {
  tone: 'ok' | 'warn' | 'crit';
  headline: string;
  /** What to make of it, or why it could not be done. */
  detail?: string;
}

/**
 * The one line. A ping that could not be sent and a ping nobody answered are
 * different facts: the first says nothing about the device.
 */
export function pingWords(job: Pick<Job, 'state' | 'error' | 'result'>): PingWords {
  const result = job.result as PingResult | null | undefined;
  if (job.state !== 'succeeded' || !result) {
    return {
      tone: 'crit',
      headline: 'The ping could not be sent',
      detail: job.error ?? 'Nothing was found out about the device.',
    };
  }
  const { sent, received, avg_ms, address } = result;
  if (received === 0) {
    return {
      tone: 'crit',
      headline: `No answer to ${sent} ${sent === 1 ? 'ping' : 'pings'}`,
      detail: `Nothing came back from ${address}. It may be switched off, the address may be another, or something on the way may not let a ping through.`,
    };
  }
  const time = avg_ms === null ? '' : `, ${formatNumber(avg_ms, { digits: avg_ms < 10 ? 1 : 0 })} ms`;
  if (received < sent) {
    return {
      tone: 'warn',
      headline: `It answers, but not every ping: ${received} of ${sent}${time}`,
    };
  }
  return { tone: 'ok', headline: `It answers: ${received} of ${sent}${time}` };
}

export function usePing(): Ping {
  const [jobId, setJobId] = useState<string | null>(null);
  const [refusal, setRefusal] = useState<string | null>(null);
  const run = useRpcMutation<StartedProbe, PingParams>('probe.ping', { errorToast: false });
  const job = useRpc<Job>(
    'jobs.get',
    { id: jobId },
    { enabled: jobId !== null, invalidateOn: ['jobs.changed'] },
  );

  const clear = () => {
    setJobId(null);
    setRefusal(null);
  };
  const ended = job.data && job.data.state !== 'running' ? job.data : null;
  const words =
    refusal !== null
      ? pingWords({ state: 'failed', error: refusal, result: null })
      : job.error
        ? pingWords({ state: 'failed', error: job.error.message, result: null })
        : ended
          ? pingWords(ended)
          : null;

  return {
    asked: run.isPending || jobId !== null || refusal !== null,
    running: run.isPending || (jobId !== null && words === null),
    words,
    start: async (address) => {
      clear();
      try {
        const started = await run.mutateAsync({ host: hostOf(address), count: PINGS });
        setJobId(started.job_id);
      } catch (error) {
        setRefusal(error instanceof Error ? error.message : String(error));
      }
    },
    clear,
  };
}

export function PingAnswer({ ping }: { ping: Ping }) {
  const box = useRef<HTMLDivElement>(null);
  const { asked, words } = ping;
  const answered = words !== null;
  // It stands below the answer it was asked after, where a form has ended.
  useEffect(() => {
    if (asked) bringIntoSight(box.current, 'nearest');
  }, [asked, answered]);

  if (!asked) return null;
  return (
    <div ref={box} className={styles.ping}>
      {words ? <Words {...words} /> : <TestResultPending />}
    </div>
  );
}

function Words({ tone, headline, detail }: PingWords) {
  return (
    <div className={styles.result} data-tone={tone} role="status">
      <div className={styles.head}>
        <Icon
          icon={tone === 'ok' ? CircleCheck : tone === 'warn' ? TriangleAlert : CircleX}
          size={16}
          className={styles.verdictIcon}
        />
        <h4 className={styles.headline}>{headline}</h4>
      </div>
      {detail && (
        <p className={styles.message}>
          <Quoted text={detail} />
        </p>
      )}
    </div>
  );
}
