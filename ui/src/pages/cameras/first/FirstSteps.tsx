/**
 * What makes an empty page a full one. The switches come first: they say
 * where every camera hangs, and no camera has to be asked.
 */

import { useState } from 'react';
import { useRpc } from '@/api/hooks';
import type { CameraList } from '@/api/types/cameras/list';
import { Button } from '@/design/Button';
import { readStored, storageKey, writeStored } from '@/lib/storage';
import { STEPS } from '../frame/parts';
import { present } from '../frame/registry';
import { useOffers } from '../offers';
import { FIRST } from '../words/first';
import styles from './First.module.css';

const LEFT_OUT = storageKey('cameras.first.left-out');
const isIds = (value: unknown): value is string[] =>
  Array.isArray(value) && value.every((one) => typeof one === 'string');

export function FirstSteps({ onAdd }: { onAdd: () => void }) {
  const methods = useRpc<string[]>('app.methods');
  const [leftOut, setLeftOut] = useState<readonly string[]>(() => readStored(LEFT_OUT, isIds) ?? []);
  const leave = (id: string, out: boolean) => {
    const next = out ? [...leftOut, id] : leftOut.filter((one) => one !== id);
    writeStored(LEFT_OUT, next);
    setLeftOut(next);
  };
  return (
    <div className={styles.first}>
      <p className={styles.intro}>{FIRST.intro}</p>
      <ol className={styles.steps} aria-label={FIRST.steps}>
        {present(STEPS, methods.data).map((step, index) => {
          const out = leftOut.includes(step.id);
          return (
            <li key={step.id} className={styles.step} data-out={out || undefined}>
              <header className={styles.head}>
                <span className={styles.at} aria-hidden="true">
                  {index + 1}
                </span>
                <h2 className={styles.title}>{step.title}</h2>
                <Button
                  size="sm"
                  variant="ghost"
                  aria-label={out ? `${FIRST.unskip}: ${step.title}` : FIRST.skipOne(step.title)}
                  onClick={() => leave(step.id, !out)}
                >
                  {out ? FIRST.unskip : FIRST.skip}
                </Button>
              </header>
              <div className={styles.body}>
                {out ? <p className={styles.quiet}>{FIRST.skipped}</p> : <step.Body onAdd={onAdd} />}
              </div>
            </li>
          );
        })}
      </ol>
      <SoFar />
    </div>
  );
}

/** "40 cameras, 31 with switch and building", and what would place the rest. */
function SoFar() {
  const list = useRpc<CameraList>('cameras.list', { limit: 1 }, { invalidateOn: ['cameras.changed'] });
  const offers = useOffers();
  const coverage = list.data?.coverage;
  if (!coverage || coverage.total === 0) return null;
  const fix = coverage.groups.flatMap((group) => group.fix?.slice(0, 1) ?? [])[0];
  return (
    <p className={styles.soFar} role="status">
      <span>{coverage.text}</span>
      {fix && (
        <Button size="sm" loading={offers.busy} onClick={() => void offers.run(fix)}>
          {fix.label}
        </Button>
      )}
    </p>
  );
}
