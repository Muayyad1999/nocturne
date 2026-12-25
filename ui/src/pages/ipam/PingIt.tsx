/**
 * *Ping it*, beside an address.
 *
 * Three pings from a place one can choose, and an answer that names the place:
 * whether a machine answers depends on who asks. It is a read, so it is one
 * press and no question.
 */

import { Radio } from 'lucide-react';
import { useState } from 'react';
import { Button } from '@/design/Button';
import { Icon } from '@/design/Icon';
import { Select } from '@/design/Select';
import { usePing } from './data';
import { pingWords, type PingSource } from './ping';
import styles from './PingIt.module.css';

export interface PingItProps {
  ip: string;
  /** Where it can be asked from, the likeliest first. None = no button. */
  sources: readonly PingSource[];
}

export function PingIt({ ip, sources }: PingItProps) {
  const [chosen, setChosen] = useState<string | null>(null);
  const ping = usePing(ip);
  const source = sources.find((candidate) => candidate.value === chosen) ?? sources[0];
  if (!source) return null;

  const words = ping.answer ? pingWords(ping.answer) : null;
  return (
    <div className={styles.ping}>
      <div className={styles.ask}>
        <Button
          size="sm"
          variant="secondary"
          icon={Radio}
          loading={ping.busy}
          aria-label={`Ping ${ip}`}
          onClick={() => ping.ask(source.value)}
        >
          Ping it
        </Button>
        {sources.length > 1 && (
          <label className={styles.from}>
            from
            <Select
              size="sm"
              value={source.value}
              options={sources}
              disabled={ping.busy}
              onChange={(event) => setChosen(event.target.value)}
            />
          </label>
        )}
      </div>
      <div aria-live="polite" className={styles.answer}>
        {words && (
          <p data-tone={words.tone}>
            <Icon icon={Radio} size={12} />
            <span>{words.text}</span>
          </p>
        )}
        {ping.answer?.said && <pre className={styles.said}>{ping.answer.said}</pre>}
        {ping.failure && <p data-tone="crit">{ping.failure}</p>}
      </div>
    </div>
  );
}
