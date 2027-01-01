/** The tab *Now*: what is wrong here, what is in it, what was done last. */

import { Boxes, CircleCheck } from 'lucide-react';
import { useState } from 'react';
import { Link, useSearchParams } from 'react-router';
import { useRpc } from '@/api/hooks';
import type { HistoryPage } from '@/api/types/places/history';
import type { PlacePage, ThingRow } from '@/api/types/places/tree';
import { Button } from '@/design/Button';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Icon } from '@/design/Icon';
import { Panel } from '@/design/Panel';
import { Skeleton } from '@/design/Skeleton';
import { formatCount } from '@/lib/format';
import { countOf } from '../browse/Overview';
import type { PlaceTabProps } from '../place/tabs';
import { placePath } from '../shared/doors';
import { gearIcon, PLACE_KINDS } from '../shared/kinds';
import { KeepOffMark, STATE_ORDER, STATE_WORDS, StateText, ToneSign, toneWords } from '../shared/state';
import { HEALTH_MS, useAllRows } from '../shared/usePlaces';
import { Name, Way } from '../shared/Way';
import { When } from '../shared/When';
import { above, isUnder } from '../shared/places';
import { ThingDrawer } from '../things/ThingDrawer';
import { PutDialog } from '../things/PutDialog';
import styles from './Now.module.css';

/** So many lines of trouble are read one by one; the list has them all. */
const SHOWN = 12;

export function Now({ placed, places }: PlaceTabProps) {
  const [params, setParams] = useSearchParams();
  const page = useRpc<PlacePage>('places.get', { ref: placed.row.ref }, { invalidateOn: ['places.changed'], refetchInterval: HEALTH_MS });
  const things = useAllRows<ThingRow>('places.contents', [{ ref: placed.row.ref, deep: true }], {
    also: 'devices.changed',
    health: true,
  });
  const history = useRpc<HistoryPage>(
    'places.history',
    { ref: placed.row.ref, limit: 5 },
    { invalidateOn: ['places.changed'] },
  );
  const [putting, setPutting] = useState<{ ref: string; name: string } | null>(null);
  const thing = params.get('thing');
  const open = (ref: string | null) =>
    setParams((before) => {
      const next = new URLSearchParams(before);
      if (ref === null) next.delete('thing');
      else next.set('thing', ref);
      return next;
    });

  const states = page.data?.coverage?.states;
  const trouble = (things.data ?? [])
    .filter((row) => (row.state.word === 'silent' || row.state.word === 'unknown') && row.standing !== 'retired')
    .sort(
      (a, b) =>
        Number(a.state.word === 'unknown') - Number(b.state.word === 'unknown') ||
        (b.state.since ?? 0) - (a.state.since ?? 0),
    );
  const list = (query: string) => placePath(placed.row.id, `?tab=things${query}`);
  const children = placed.children.filter((child) => child.row.closed === undefined || placed.closed);
  const steps = history.data?.rows ?? [];

  /** Where in this place it is; nothing for what stands here itself. */
  const below = (row: ThingRow): string[] => {
    const at = row.place && places.byRef.get(row.place.ref);
    if (!at || at === placed) return [];
    return [...above(at), at].filter((one) => one !== placed && isUnder(one, placed)).map((one) => one.row.name);
  };

  return (
    <div className={styles.now}>
      {things.isError && !things.data ? (
        <ErrorState title="How it is here could not be read" error={things.error} onRetry={() => void things.refetch()} />
      ) : things.isPending ? (
        <Skeleton height={96} />
      ) : things.data.length === 0 ? (
        <EmptyState
          size="compact"
          icon={Boxes}
          title="Nothing is in it yet"
          description="Choose it as the place of a device, or drag things onto it in the tree."
        />
      ) : (
        <section aria-label="Trouble">
          <p className={styles.counts}>
            {states &&
              STATE_ORDER.filter((word) => states[word] > 0).map((word) => (
                <Link key={word} to={list(`&state=${word}`)} data-tone={STATE_WORDS[word].tone}>
                  {countOf(states[word], word)}
                </Link>
              ))}
          </p>
          {trouble.length === 0 ? (
            <p className={styles.fine}>
              <Icon icon={CircleCheck} size={14} />
              {states && states.answers > 0 ? 'Everything that is asked answers.' : 'Nothing here is asked how it is.'}
            </p>
          ) : (
            <ul className={styles.rows}>
              {trouble.slice(0, SHOWN).map((row) => (
                <li key={row.ref}>
                  <Icon icon={gearIcon(row.kind)} size={14} />
                  <button type="button" className={styles.thing} onClick={() => open(row.ref)}>
                    <Name>{row.name}</Name>
                  </button>
                  {row.keep_off && <KeepOffMark />}
                  <StateText state={row.state} />
                  <span className={styles.where}>
                    <Way names={below(row)} />
                  </span>
                </li>
              ))}
            </ul>
          )}
          {trouble.length > SHOWN && (
            <Link to={list(`&state=${trouble[SHOWN]?.state.word}`)} className={styles.more}>
              {`${formatCount(trouble.length - SHOWN)} more`}
            </Link>
          )}
        </section>
      )}

      {children.length > 0 && (
        <section aria-label="In it">
          <h3 className={styles.title}>In it</h3>
          <ul className={styles.tiles}>
            {children.map((child) => (
              <li key={child.row.ref}>
                <Link to={placePath(child.row.id)}>
                  <Icon icon={PLACE_KINDS[child.row.kind].icon} size={14} />
                  <span className={styles.child}>
                    <Name>{child.row.name}</Name>
                  </span>
                  {child.row.worst !== undefined && child.row.worst !== 'quiet' && (
                    <ToneSign tone={child.row.worst} label={toneWords(child.row.worst)} />
                  )}
                  {child.row.devices > 0 && <span className={styles.where}>{formatCount(child.row.devices)}</span>}
                </Link>
              </li>
            ))}
          </ul>
        </section>
      )}

      <Panel
        title="Done last"
        actions={
          <Link to={placePath(placed.row.id, '?tab=history')} className={styles.more}>
            History
          </Link>
        }
      >
        {history.isError && !history.data ? (
          <p role="alert">
            The history could not be read: {history.error.message}{' '}
            <Button size="sm" onClick={() => void history.refetch()}>
              Try again
            </Button>
          </p>
        ) : history.isPending ? (
          <Skeleton height={60} />
        ) : steps.length === 0 ? (
          <p className={styles.where}>Nothing yet.</p>
        ) : (
          <ul className={styles.steps}>
            {steps.map((step) => (
              <li key={step.step}>
                <span className={styles.where}>
                  <When at={step.at} how="lately" />, <Name>{step.by.name}</Name>
                </span>
                <span>{step.title}</span>
              </li>
            ))}
          </ul>
        )}
      </Panel>
      {thing && (
        <ThingDrawer key={thing} of={thing} places={places} onClose={() => open(null)} onPut={setPutting} />
      )}
      {putting && (
        <PutDialog things={[putting]} places={places} lab={placed.row.lab_id} onClose={() => setPutting(null)} onDone={() => setPutting(null)} />
      )}
    </div>
  );
}
