/**
 * What somebody who has just repaired the thing can do about its finding.
 *
 * A finding ends when the network was read twice without it, and scanning says
 * nothing new about data that is old. Which reading it takes depends on what
 * the check goes by: what "Read now" collects, or the configuration, which
 * only a backup reads — pressing "Read now" for that one changes nothing.
 */

import { Archive, RefreshCw } from 'lucide-react';
import { useEffect, useRef } from 'react';
import { useHasMethod, useRpcMutation } from '@/api/hooks';
import type { Job, JobStarted } from '@/api/types/core';
import type { Insight, InsightsScanParams, ReadingSource } from '@/api/types/insights';
import { Button } from '@/design/Button';
import { useBackup, useCollect } from '@/pages/devices/useCollect';
import styles from './Findings.module.css';
import { endsWith, waiting } from './insight';

export interface RepairedProps {
  insight: Insight;
  /** What the check goes by. */
  judges: readonly ReadingSource[];
}

/** Calls back once for each job it is shown, when that job has stopped. */
function useFinished(job: Job | undefined, done: () => void) {
  const seen = useRef<string | null>(null);
  const call = useRef(done);
  useEffect(() => {
    call.current = done;
  });
  useEffect(() => {
    if (!job || job.state === 'running' || seen.current === job.id) return;
    seen.current = job.id;
    call.current();
  }, [job]);
}

export function Repaired({ insight, judges }: RepairedProps) {
  const canBackUp = useHasMethod('config.backup') === true;
  const collect = useCollect();
  const backup = useBackup();
  const scan = useRpcMutation<JobStarted, InsightsScanParams>('insights.scan', {
    errorToast: 'The device was read, but the scan could not be started',
  });
  // Both ends: one that was read again proves nothing beside an old answer of
  // the other.
  const devices = [
    ...new Set([insight.device_id, ...insight.related.map((other) => other.device_id)]),
  ];
  // A backup that finds the configuration as it was says so to nobody, and no
  // scan follows it by itself.
  const look = () => scan.mutate({ device_ids: devices });
  useFinished(collect.job, look);
  useFinished(backup.job, look);

  const byConfig = judges.includes('config');
  const byReading = judges.some((source) => source !== 'config');
  const busy =
    collect.running || collect.starting || backup.running || backup.starting || scan.isPending;

  return (
    <section>
      <h3 className={styles.sectionTitle}>Has it been repaired?</h3>
      <p className={styles.detail}>{waiting(insight) ?? endsWith(judges)}</p>
      <div className={styles.repaired}>
        {byReading && (
          <Button
            size="sm"
            variant="secondary"
            icon={RefreshCw}
            loading={collect.running || collect.starting}
            disabled={busy}
            onClick={() => collect.start(devices)}
          >
            Read now
          </Button>
        )}
        {byConfig && canBackUp && (
          <Button
            size="sm"
            variant="secondary"
            icon={Archive}
            loading={backup.running || backup.starting}
            disabled={busy}
            onClick={() => backup.start(devices)}
          >
            Back up now
          </Button>
        )}
      </div>
    </section>
  );
}
