/**
 * The tree with one place beside it, or the overview of all of them.
 *
 * On a narrow screen there is room for one of the two: the tree with the
 * overview below its head at `/places`, one place at its own address, with the
 * way back on top.
 */

import { ArrowLeft, MapPinOff } from 'lucide-react';
import { useMemo } from 'react';
import { Link, useNavigate } from 'react-router';
import { usePageHeader } from '@/app/Header';
import { Page } from '@/app/Page';
import { Button } from '@/design/Button';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Icon } from '@/design/Icon';
import { Skeleton } from '@/design/Skeleton';
import { Splitter } from '@/design/Splitter';
import { PasteButton } from '../paste/PasteButton';
import { PlaceDetail } from '../place/PlaceDetail';
import { SectionNav } from '../SectionNav';
import { above } from '../shared/places';
import { placePath } from '../shared/doors';
import { useNarrow } from '../shared/useNarrow';
import { usePlaces } from '../shared/usePlaces';
import { Tray } from '../things/Tray';
import styles from './Browse.module.css';
import { Overview } from './Overview';
import { PlacesNote } from './PlacesNote';
import { TreePane } from './TreePane';

export function Browse({ parts }: { parts: readonly string[] }) {
  const [what = '', id = ''] = parts;
  const { places, list, query } = usePlaces();
  const isNarrow = useNarrow(900);
  const navigate = useNavigate();
  const opened = what === 'p' ? places.byId.get(id) : undefined;
  const tray = what === 'without' || what === 'nowhere' ? what : undefined;
  const isHome = what === '';
  const title = opened?.row.name ?? (tray === 'without' ? 'Without a place' : tray === 'nowhere' ? 'No place needed' : 'Places');
  const breadcrumbs = useMemo(() => {
    if (isHome) return undefined;
    const way = opened ? above(opened).map((one) => ({ label: one.row.name, to: placePath(one.row.id) })) : [];
    return [{ label: 'Places', to: '/places' }, ...way];
  }, [isHome, opened]);
  usePageHeader({ title, ...(breadcrumbs ? { breadcrumbs } : {}) });

  if (query.isError && !list) {
    return (
      <Page>
        <ErrorState title="The places could not be read" error={query.error} onRetry={() => void query.refetch()} />
      </Page>
    );
  }
  if (!list) {
    return (
      <Page aria-busy="true">
        <Skeleton height={32} width={280} />
        <Skeleton height={240} />
      </Page>
    );
  }

  const tree = <TreePane places={places} list={list} opened={opened} />;
  const body = opened ? (
    <PlaceDetail key={opened.row.ref} placed={opened} places={places} />
  ) : tray ? (
    <Tray which={tray} places={places} />
  ) : isHome ? (
    <Overview places={places} list={list} />
  ) : (
    <EmptyState
      icon={MapPinOff}
      title="This place is not there any more"
      description="It was removed, or the address is of another campus. The history knows what became of it."
      action={
        <>
          <Button variant="primary" onClick={() => void navigate('/places')}>
            All places
          </Button>
          <Button onClick={() => void navigate('/places/history')}>History</Button>
        </>
      }
    />
  );
  const isEmpty = places.all.length === 0 && isHome;

  return (
    <div className={styles.screen}>
      <SectionNav>{!isEmpty && <PasteButton {...(opened && !opened.closed ? { into: opened.row.ref } : {})} />}</SectionNav>
      <PlacesNote list={list} error={query.isError ? query.error : null} at={query.dataUpdatedAt} />
      {isEmpty ? (
        <div className={styles.scroll}>{body}</div>
      ) : isNarrow ? (
        isHome ? (
          <div className={styles.both}>
            <div className={styles.treeAbove}>{tree}</div>
            {body}
          </div>
        ) : (
          <div className={styles.scroll}>
            <Link to="/places" className={styles.back}>
              <Icon icon={ArrowLeft} size={14} /> All places
            </Link>
            {body}
          </div>
        )
      ) : (
        <Splitter className={styles.split} storageId="places" defaultSize={300} minSize={220} handleLabel="Width of the tree">
          {tree}
          <div className={styles.scroll}>{body}</div>
        </Splitter>
      )}
    </div>
  );
}
