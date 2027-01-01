/** All buildings at a glance, trouble first; and the first minute, when there are none. */

import { ListChecks, Star } from 'lucide-react';
import { Link } from 'react-router';
import type { PlaceList, StateWord, SummaryRow } from '@/api/types/places/tree';
import { Button } from '@/design/Button';
import { ErrorState } from '@/design/ErrorState';
import { Icon } from '@/design/Icon';
import { Skeleton } from '@/design/Skeleton';
import { formatCount, plural } from '@/lib/format';
import { useNavigate } from 'react-router';
import { ListThatWaits } from '../paste/PasteButton';
import { placePath } from '../shared/doors';
import { PLACE_KINDS } from '../shared/kinds';
import type { Places } from '../shared/places';
import { STATE_ORDER, STATE_WORDS, ToneSign, toneWords } from '../shared/state';
import { useAllRows, useMine } from '../shared/usePlaces';
import { Name, Way } from '../shared/Way';
import styles from './Overview.module.css';
import { Start } from './Start';

export function Overview({ places, list }: { places: Places; list: PlaceList }) {
  const navigate = useNavigate();
  const isEmpty = places.all.length === 0;
  const summary = useAllRows<SummaryRow>('places.summary', [{ level: 'building' }], { enabled: !isEmpty, health: true });
  const { mine } = useMine();
  if (isEmpty) return <Start free={list.without_place} />;

  const rows = summary.data ?? [];
  const favourites = (mine?.favourites ?? []).flatMap((ref) => places.byRef.get(ref) ?? []);
  return (
    <div className={styles.overview}>
      <ListThatWaits />
      {list.without_place > 0 && (
        <div className={styles.free}>
          <p>
            <Link to="/places/without">{plural(list.without_place, 'thing')}</Link>{' '}
            {list.without_place === 1 ? 'has' : 'have'} no place yet.
          </p>
          <Button size="sm" icon={ListChecks} onClick={() => void navigate('/places/set')}>
            Set buildings
          </Button>
        </div>
      )}

      {favourites.length > 0 && (
        <section aria-label="Places with a star">
          <h2 className={styles.title}>With a star</h2>
          <ul className={styles.stars}>
            {favourites.map((placed) => (
              <li key={placed.row.ref}>
                <Link to={placePath(placed.row.id)} className={styles.star}>
                  <Icon icon={Star} size={12} />
                  <Name>{placed.row.name}</Name>
                  {placed.row.worst && placed.row.worst !== 'quiet' && (
                    <ToneSign tone={placed.row.worst} label={toneWords(placed.row.worst)} />
                  )}
                </Link>
              </li>
            ))}
          </ul>
        </section>
      )}

      <section aria-label="Buildings">
        <h2 className={styles.title}>Buildings</h2>
        {summary.isError && rows.length === 0 ? (
          <ErrorState
            title="How the buildings are could not be read"
            error={summary.error}
            onRetry={() => void summary.refetch()}
          />
        ) : summary.isPending ? (
          <div className={styles.tiles} aria-busy="true">
            <Skeleton height={112} />
            <Skeleton height={112} />
            <Skeleton height={112} />
          </div>
        ) : rows.length === 0 ? (
          <p className={styles.none}>None of the places is a building, a mast or an outdoor place yet.</p>
        ) : (
          <ul className={styles.tiles}>
            {rows.map((row) => (
              <Tile key={row.ref} row={row} places={places} />
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}

function Tile({ row, places }: { row: SummaryRow; places: Places }) {
  const placed = places.byRef.get(row.ref);
  const total = STATE_ORDER.reduce((sum, word) => sum + row.devices[word], 0);
  const to = (query: string) => placePath(row.id, `?tab=things&deep=yes${query}`);
  return (
    <li className={styles.tile} data-tone={row.worst}>
      <h3 className={styles.name}>
        {placed && <Icon icon={PLACE_KINDS[placed.row.kind].icon} size={14} />}
        <Link to={placePath(row.id)}>
          <Name>{row.name}</Name>
        </Link>
        {total > 0 && <ToneSign tone={row.worst} label={toneWords(row.worst)} />}
      </h3>
      {row.path.length > 0 && (
        <p className={styles.way}>
          <Way names={row.path.map((part) => part.name)} />
        </p>
      )}
      {row.lines.length > 0 && (
        <ul className={styles.lines}>
          {row.lines.map((line, at) => (
            <li key={`${line.ref} ${at}`}>{line.text}</li>
          ))}
        </ul>
      )}
      <p className={styles.counts}>
        {total === 0 ? (
          <span className={styles.none}>Nothing in it yet</span>
        ) : (
          STATE_ORDER.filter((word) => row.devices[word] > 0).map((word) => (
            <Link key={word} to={to(`&state=${word}`)} className={styles.count} data-tone={STATE_WORDS[word].tone}>
              {countOf(row.devices[word], word)}
            </Link>
          ))
        )}
      </p>
    </li>
  );
}

export function countOf(count: number, word: StateWord): string {
  return `${formatCount(count)} ${count === 1 ? STATE_WORDS[word].one : STATE_WORDS[word].many}`;
}
