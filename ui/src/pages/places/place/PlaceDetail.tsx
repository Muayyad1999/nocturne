/** One place: what matters at its door on top, and below it a tab for each side of it. */

import { Clock, Ellipsis, Hand, KeyRound, Megaphone, Phone, Star, Zap } from 'lucide-react';
import { lazy, Suspense, useState, type ComponentType, type ReactNode } from 'react';
import { useSearchParams } from 'react-router';
import { useRpc } from '@/api/hooks';
import type { Place, Ref } from '@/api/types/places/door';
import type { Held, PlacePage } from '@/api/types/places/tree';
import { Badge } from '@/design/Badge';
import { IconButton } from '@/design/Button';
import { DropdownMenu } from '@/design/DropdownMenu';
import { ErrorState } from '@/design/ErrorState';
import { Icon, type LucideIcon } from '@/design/Icon';
import { LabPill } from '@/design/StatusPill';
import { Skeleton } from '@/design/Skeleton';
import { TabPanel, Tabs } from '@/design/Tabs';
import { formatCount } from '@/lib/format';
import { dayOf } from '../shared/days';
import { PLACE_KINDS } from '../shared/kinds';
import type { Placed } from '../shared/places';
import { ToneSign, toneWords } from '../shared/state';
import { apart } from '../shared/text';
import { useMine } from '../shared/usePlaces';
import { Name } from '../shared/Way';
import { ContactDialog } from '../people/ContactDialog';
import { NewPlace, RenamePlace } from '../tree/NameField';
import styles from './PlaceDetail.module.css';
import { placeMenu } from './placeMenu';
import { type PlaceTabProps, TABS, tabsOf } from './tabs';
import { usePlaceActions } from './usePlaceActions';

const BODIES: ReadonlyMap<string, ComponentType<PlaceTabProps>> = new Map(
  TABS.map((tab) => [tab.id, lazy(tab.load)]),
);

export function PlaceDetail({ placed, places }: PlaceTabProps) {
  const [params, setParams] = useSearchParams();
  const methods = useRpc<string[]>('app.methods');
  const actions = usePlaceActions();
  const { mine, star } = useMine();
  const [field, setField] = useState<'new' | 'rename' | null>(null);
  const tabs = tabsOf(placed, methods.data);
  const wanted = params.get('tab');
  const tab = tabs.find((one) => one.id === wanted) ?? tabs[0];
  const Body = tab && BODIES.get(tab.id);
  const isStar = mine?.favourites.includes(placed.row.ref) === true;
  const kind = PLACE_KINDS[placed.row.kind];

  const menu = placeMenu([placed], {
    actions,
    isStar: () => isStar,
    star: () => star(placed.row.ref),
    onNew: () => setField('new'),
    onRename: () => setField('rename'),
  });

  return (
    <article className={styles.detail} aria-label={placed.row.name}>
      <header className={styles.head}>
        <div className={styles.title}>
          <Icon icon={kind.icon} size={16} />
          {field === 'rename' ? (
            <div className={styles.field}>
              <RenamePlace placed={placed} onClose={() => setField(null)} />
            </div>
          ) : (
            <h2>
              <Name>{placed.row.name}</Name>
            </h2>
          )}
          <span className={styles.kind}>
            {kind.label}
            {placed.row.number && <> {placed.row.number}</>}
          </span>
          {placed.row.worst !== undefined && placed.row.worst !== 'quiet' && (
            <ToneSign tone={placed.row.worst} label={toneWords(placed.row.worst)} />
          )}
          {placed.row.lab_id !== undefined && <LabPill />}
          {placed.closed && (
            <Badge variant="outline">
              {placed.row.closed === undefined ? 'closed with what it is in' : `closed since ${dayOf(placed.row.closed)}`}
            </Badge>
          )}
        </div>
        <div className={styles.actions}>
          <IconButton
            icon={Star}
            className={isStar ? styles.star : undefined}
            aria-label={isStar ? 'Take the star away' : 'Give it a star'}
            aria-pressed={isStar}
            onClick={() => star(placed.row.ref)}
          />
          <DropdownMenu
            aria-label={`What can be done with ${apart(placed.row.name)}`}
            placement="bottom-end"
            items={menu}
            trigger={<IconButton icon={Ellipsis} aria-label={`What can be done with ${apart(placed.row.name)}`} />}
          />
        </div>
      </header>
      {field === 'new' && (
        <div className={styles.new}>
          <NewPlace under={placed} onClose={() => setField(null)} onMade={() => setField(null)} />
        </div>
      )}
      <AtTheDoor placed={placed} />
      <Tabs
        id="place"
        aria-label={`Sides of ${placed.row.name}`}
        tabs={tabs.map((one) => {
          const count = one.count?.(placed) ?? 0;
          return { id: one.id, label: one.label, ...(count > 0 ? { badge: <Badge>{formatCount(count)}</Badge> } : {}) };
        })}
        value={tab?.id ?? ''}
        onChange={(id) => setParams(id === tabs[0]?.id ? {} : { tab: id }, { replace: true })}
      />
      {tab && Body && (
        <TabPanel tabs="place" value={tab.id}>
          <div className={styles.body}>
            <Suspense fallback={<Skeleton height={200} />}>
              <Body placed={placed} places={places} />
            </Suspense>
          </div>
        </TabPanel>
      )}
    </article>
  );
}

/** What somebody standing before the door needs: notices, the key, whom to call, the breaker. */
function AtTheDoor({ placed }: { placed: Placed }) {
  const page = useRpc<PlacePage>('places.get', { ref: placed.row.ref }, { invalidateOn: ['places.changed'] });
  const [person, setPerson] = useState<Ref | null>(null);
  if (page.isError && !page.data) {
    return (
      <ErrorState
        size="compact"
        title="Key, telephone and notices could not be read"
        error={page.error}
        onRetry={() => void page.refetch()}
      />
    );
  }
  if (!page.data) return <Skeleton height={20} width={320} />;
  const place = page.data.record as Place | undefined;
  const { access, contacts = [] } = page.data;
  const now = Date.now();
  const notices = (place?.notices ?? []).filter((one) => one.until === undefined || one.until >= now);
  const toCall = contacts.filter((one) => one.role !== 'owner');

  return (
    <>
      {place?.keep_off && (
        <p className={styles.notice} data-tone="bad">
          <Icon icon={Hand} size={14} />
          <span>
            <strong>Do not touch:</strong> <bdi>{place.keep_off.why}</bdi>.
            {place.keep_off.whose && (
              <>
                {' '}
                Ask <Name>{place.keep_off.whose}</Name>.
              </>
            )}
          </span>
        </p>
      )}
      {notices.map((one) => (
        <p key={`${one.text} ${one.until}`} className={styles.notice}>
          <Icon icon={Megaphone} size={14} />
          <span>
            <bdi>{one.text}</bdi>
            {one.until !== undefined && <span className={styles.of}> until {dayOf(one.until, { short: true })}</span>}
          </span>
        </p>
      ))}
      {(access?.key || access?.hours || access?.rules || access?.breaker || toCall.length > 0) && (
        <ul className={styles.door} aria-label="At the door">
          <Fact icon={KeyRound} word="Key" held={access?.key} />
          <Fact icon={Clock} word="When" held={access?.hours} />
          <Fact icon={Hand} word="Mind" held={access?.rules} />
          {toCall.slice(0, 3).map((one) => (
            <li key={`${one.ref} ${one.role}`}>
              <Icon icon={Phone} size={14} />
              <button type="button" onClick={() => setPerson(one.ref)}>
                <Name>{one.name}</Name>
              </button>
              {one.phone && <a href={`tel:${one.phone.replace(/[^\d+]/g, '')}`}>{one.phone}</a>}
              <Of of={one.of} />
            </li>
          ))}
          <Fact icon={Zap} word="Breaker" held={access?.breaker} />
        </ul>
      )}
      {person && <ContactDialog of={person} onClose={() => setPerson(null)} />}
    </>
  );
}

function Fact({ icon, word, held }: { icon: LucideIcon; word: string; held: Held | undefined }): ReactNode {
  if (!held) return null;
  return (
    <li>
      <Icon icon={icon} size={14} label={word} />
      <bdi>{held.text}</bdi>
      <Of of={held.of} />
    </li>
  );
}

const Of = ({ of }: { of: Held['of'] }) =>
  of ? (
    <span className={styles.of}>
      of <Name>{of.name}</Name>
    </span>
  ) : null;

