/**
 * `/places/paste`: a list somebody has becomes places, things and cables.
 *
 * `?list=…` is a list that was read: reloading the page, or *Go on* from
 * somewhere else, opens it again for as long as the engine keeps it. `?in=…`
 * is the place all of it is in, for whoever came from there.
 */

import { Hourglass } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { useSearchParams } from 'react-router';
import type { RpcError } from '@/api/errors';
import { useEvent } from '@/api/hooks';
import { usePageHeader } from '@/app/Header';
import { Page } from '@/app/Page';
import { isBehindTheVault } from '@/app/wayBackIn';
import { Button } from '@/design/Button';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Skeleton } from '@/design/Skeleton';
import { plural } from '@/lib/format';
import { useDoor } from '../door/useDoor';
import { SectionNav } from '../SectionNav';
import { Name } from '../shared/Way';
import { usePlaces } from '../shared/usePlaces';
import { Preview } from './Preview';
import { Source } from './Source';
import { type Source as Read, useReading } from './useReading';
import { toWrite } from './words';
import styles from './paste.module.css';

export function PastePage() {
  usePageHeader({ title: 'Paste a list', breadcrumbs: [{ label: 'Places', to: '/places' }] });
  const [params, setParams] = useSearchParams();
  const wanted = params.get('list');
  const into = params.get('in');
  const { places } = usePlaces();
  const list = useReading();
  const door = useDoor();
  const [writing, setWriting] = useState(false);
  const [isOvertaken, setOvertaken] = useState(false);
  const { reading, resume, clear } = list;

  const shown = useRef<string | null>(null);
  useEffect(() => {
    // The address is what is meant: back and forth in the history, too.
    if (wanted === shown.current) return;
    shown.current = wanted;
    setOvertaken(false);
    if (wanted === null) clear();
    else void resume(wanted);
  }, [wanted, resume, clear]);

  const address = (id: string | null) =>
    setParams((before) => {
      const next = new URLSearchParams(before);
      if (id === null) next.delete('list');
      else next.set('list', id);
      return next;
    });
  /** What is on the page already gets its address; another address is opened by the effect above. */
  const show = (id: string | null) => {
    shown.current = id;
    address(id);
  };
  const read = async (source: Read) => {
    setOvertaken(false);
    const answer = await list.begin(source, into ? { in: into } : {});
    if (answer) show(answer.id);
  };
  const other = () => {
    clear();
    show(null);
  };
  const write = async () => {
    if (!reading?.hash || writing) return;
    const { write: count } = toWrite(reading.counts);
    setWriting(true);
    setOvertaken(false);
    const outcome = await door.send(
      'places.apply',
      { reading: { id: reading.id }, hash: reading.hash },
      {
        title: `${plural(count, 'row')} of a list`,
        done: `${plural(count, 'row')} ${count === 1 ? 'is' : 'are'} written`,
        quiet: true,
        late: () => void list.again(),
      },
    );
    const failure = outcome.is === 'failed' ? outcome.error : null;
    const isStale = failure?.code === 'conflict' && !isBehindTheVault(failure);
    // Written, refused because something changed, written in another window
    // (`invalid`: nothing is left of it), or gone: it stands otherwise now.
    if (failure === null || ['conflict', 'invalid', 'not_found'].includes(failure.code)) await list.again();
    setOvertaken(isStale);
    setWriting(false);
  };

  // What is written can be taken back, here or anywhere else: then "written" is no longer so.
  useEvent('places.changed', () => {
    if (reading?.step === undefined || writing) return;
    const { hash } = reading;
    void list.again().then((now) => {
      if (now && hash !== undefined && now.hash !== hash) setOvertaken(true);
    });
  });
  // Unlocked in another tab, or locked by itself meanwhile.
  useEvent('vault.changed', () => {
    if (reading && (reading.vault_locked || (reading.will_make.secrets ?? []).length > 0)) void list.again();
  });

  const place = into ? places.byRef.get(into) : undefined;
  return (
    <>
      <SectionNav />
      <Page>
        {reading ? (
          list.isGone ? (
            <Gone error={list.error} isWritten={reading.step !== undefined} onOther={other} />
          ) : (
            <Preview
              list={{ ...list, reading }}
              places={places}
              writing={writing}
              isOvertaken={isOvertaken}
              onWrite={() => void write()}
              onOther={other}
            />
          )
        ) : wanted !== null && list.busy ? (
          <div className={styles.source} aria-busy="true">
            <Skeleton height={32} width={320} />
            <Skeleton height={240} />
          </div>
        ) : wanted !== null && list.isGone ? (
          <Gone error={list.error} onOther={other} />
        ) : wanted !== null && list.error ? (
          <ErrorState title="The list could not be read" error={list.error} onRetry={() => void resume(wanted)} />
        ) : (
          <>
            {place && (
              <p className={styles.quiet}>
                All of it goes into <Name>{place.row.name}</Name>, where the list does not say more.
              </p>
            )}
            <Source busy={list.busy} error={list.error?.message ?? null} onRead={(source) => void read(source)} onGoOn={address} />
          </>
        )}
      </Page>
    </>
  );
}

interface GoneProps {
  error: RpcError | null;
  /** Some of it was. Missing: this page did not have the list, and cannot say. */
  isWritten?: boolean;
  onOther: () => void;
}

function Gone({ error, isWritten, onOther }: GoneProps) {
  return (
    <EmptyState
      icon={Hourglass}
      title="This list does not wait any more"
      description={
        // A text in it was forgotten: the engine says what to leave out, and never the text.
        error?.code === 'conflict'
          ? error.message
          : `A list is kept for an hour, and only in memory: it may have had passwords in it.${isWritten ? ' What was written of it stays, and is in the history.' : ''} Paste it once more.`
      }
      action={
        <Button variant="primary" onClick={onOther}>
          Paste it again
        </Button>
      }
    />
  );
}
