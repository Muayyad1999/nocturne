/**
 * Find, on the phone: a switch, a camera, a closet, or the address on a
 * label. The answer stands in the row: where it is, what it hangs on, how it
 * is.
 */

import { Building2, MapPinOff, Search } from 'lucide-react';
import { useDeferredValue, useEffect, useMemo, useRef, useState } from 'react';
import { Link, useSearchParams } from 'react-router';
import { useHasMethod, useRpc } from '@/api/hooks';
import type { DeviceRow } from '@/api/types/core';
import type { OfRow, Rows, ThingRow } from '@/api/types/places/tree';
import type { Located, LocateParams } from '@/api/types/topology';
import { Button } from '@/design/Button';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Icon } from '@/design/Icon';
import { Input } from '@/design/Input';
import { Skeleton } from '@/design/Skeleton';
import { formatCount } from '@/lib/format';
import { normalizeMac } from '@/lib/net';
import { FoundPlace } from '@/pages/places/at/FoundPlace';
import { onText, whereText } from '@/pages/places/at/words';
import { findPlaces } from '@/pages/places/pick/match';
import { NOWHERE_WORDS } from '@/pages/places/pick/choice';
import { gearIcon, PLACE_KINDS } from '@/pages/places/shared/kinds';
import type { Placed, Places } from '@/pages/places/shared/places';
import { StateText, ToneSign, toneWords } from '@/pages/places/shared/state';
import { useAllRows, useMine, usePlaces } from '@/pages/places/shared/usePlaces';
import { Name, WayAbove } from '@/pages/places/shared/Way';
import { PutDialog } from '@/pages/places/things/PutDialog';
import { GoFrame } from '../frame/GoFrame';
import parts from '../frame/parts.module.css';
import { findThings, type Found, isAddress, thingsOf } from './looking';
import styles from './Find.module.css';

/** More than this nobody reads on a phone: one more letter is quicker. */
const SHOWN = 20;

export const goPlace = (id: string) => `/go/p/${encodeURIComponent(id)}`;

export default function Find() {
  const [params, setParams] = useSearchParams();
  const text = params.get('q') ?? '';
  const asked = useDeferredValue(text);
  const field = useRef<HTMLInputElement>(null);
  const { places, query } = usePlaces();
  const { mine } = useMine();
  const contents = useAllRows<ThingRow>('places.contents', [{}], { also: 'devices.changed', health: true });
  const devices = useRpc<DeviceRow[]>('devices.list', undefined, { invalidateOn: ['devices.changed'] });
  const [putting, setPutting] = useState<Found | null>(null);

  useEffect(() => field.current?.focus(), []);

  const real = useMemo(() => places.all.filter((placed) => placed.row.lab_id === undefined), [places]);
  const things = useMemo(
    () => thingsOf(contents.data ?? [], devices.data, places),
    [contents.data, devices.data, places],
  );
  const foundPlaces = useMemo(() => findPlaces(real, asked), [real, asked]);
  // A thing nobody can read has no address but the one somebody wrote down from its label.
  const mac = normalizeMac(asked);
  const byMac = useRpc<Rows<OfRow>>('places.of', { macs: [mac] }, { enabled: mac !== null, invalidateOn: ['places.changed'] });
  const itsRef = mac === null ? undefined : byMac.data?.rows[0]?.ref;
  const foundThings = useMemo(() => {
    const found = findThings(things, places, asked);
    const its = things.find(({ row }) => row.ref === itsRef);
    return its ? [its, ...found.filter((one) => one !== its)] : found;
  }, [things, places, asked, itsRef]);
  // What they hang on is asked of those that can be read.
  const shown = foundThings.slice(0, SHOWN);
  const refs = shown.map(({ row }) => row.ref);
  const of = useRpc<Rows<OfRow>>('places.of', { refs }, { enabled: refs.length > 0, invalidateOn: ['places.changed', 'devices.changed'] });
  const byRef = new Map(of.data?.rows.map((row) => [row.ref, row]));

  const isAsked = asked.trim() !== '';
  const isReading = query.isPending || contents.isPending || devices.isPending || (mac !== null && byMac.isLoading);
  const failed = [query, contents, devices, ...(mac === null ? [] : [byMac])].find((one) => one.isError && !one.data);
  const isNothing = isAsked && !isReading && !failed && foundPlaces.length === 0 && foundThings.length === 0;

  return (
    <GoFrame title="Find">
      <div className={styles.field}>
        <Input
          ref={field}
          type="search"
          aria-label="Find a thing, a place or an address"
          placeholder="Name, closet, model or address"
          enterKeyHint="search"
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
          value={text}
          onChange={(event) => {
            const next = event.target.value;
            setParams(next === '' ? {} : { q: next }, { replace: true });
          }}
          // Done typing: the keyboard of the phone gives the answers room.
          onKeyDown={(event) => event.key === 'Enter' && event.currentTarget.blur()}
        />
      </div>

      {failed ? (
        <ErrorState
          size="compact"
          title="Nothing could be looked up"
          error={failed.error}
          onRetry={() => {
            for (const one of [query, contents, devices, byMac]) if (one.isError) void one.refetch();
          }}
        />
      ) : isReading ? (
        <Skeleton height={56} shape="block" />
      ) : !isAsked ? (
        <Begin places={places} stars={mine?.favourites ?? []} recent={mine?.recent ?? []} hasThings={things.length > 0} />
      ) : (
        <div role="region" aria-label="Found" aria-live="polite">
          {isAddress(asked) && <OnTheNetwork address={asked.trim()} />}
          {foundThings.length > 0 && (
            <section className={parts.section}>
              <h2>{foundThings.length === 1 ? 'Thing' : `Things, ${formatCount(foundThings.length)}`}</h2>
              <ul className={parts.rows}>
                {shown.map((found) => (
                  <ThingLine key={found.row.ref} found={found} of={byRef.get(found.row.ref)} onPut={() => setPutting(found)} />
                ))}
              </ul>
              <More count={foundThings.length - SHOWN} />
            </section>
          )}
          {foundPlaces.length > 0 && (
            <section className={parts.section}>
              <h2>{foundPlaces.length === 1 ? 'Place' : `Places, ${formatCount(foundPlaces.length)}`}</h2>
              <PlaceRows places={foundPlaces.slice(0, SHOWN)} />
              <More count={foundPlaces.length - SHOWN} />
            </section>
          )}
          {isNothing && !isAddress(asked) && (
            <EmptyState
              size="compact"
              icon={Search}
              title={`Nothing is called “${asked.trim()}”`}
              description="Looked for in names, models, addresses and places. A part of the name is enough."
            />
          )}
          {isNothing && isAddress(asked) && <p className={parts.quiet}>No thing that is written down has this address.</p>}
        </div>
      )}
      {putting && (
        <PutDialog
          things={[putting.row]}
          places={places}
          onClose={() => setPutting(null)}
          onDone={() => setPutting(null)}
        />
      )}
    </GoFrame>
  );
}

const More = ({ count }: { count: number }) =>
  count > 0 ? <p className={styles.more}>{formatCount(count)} more. One more letter finds fewer.</p> : null;

/** Before anything is typed: where one was last, and the top of the tree. */
function Begin({
  places,
  stars,
  recent,
  hasThings,
}: {
  places: Places;
  stars: readonly string[];
  recent: readonly string[];
  hasThings: boolean;
}) {
  const near = [...new Set([...stars, ...recent])].flatMap((ref) => {
    const placed = places.byRef.get(ref);
    return placed && !placed.closed && placed.row.lab_id === undefined ? [placed] : [];
  });
  const top = places.top.filter((placed) => !placed.closed && placed.row.lab_id === undefined);
  if (top.length === 0) {
    return (
      <EmptyState
        icon={Building2}
        title="No place is written yet"
        description={
          hasThings
            ? 'Things are found here by their names. Which building each of them is in is written in Places, best at a desk.'
            : 'Buildings, closets and what is in them are written in Places, best at a desk.'
        }
        action={<Link to="/places">Places</Link>}
      />
    );
  }
  return (
    <>
      {near.length > 0 && (
        <section className={parts.section}>
          <h2>Used last</h2>
          <PlaceRows places={near.slice(0, 6)} />
        </section>
      )}
      <section className={parts.section}>
        <h2>All places</h2>
        <PlaceRows places={top} />
      </section>
    </>
  );
}

export function PlaceRows({ places }: { places: readonly Placed[] }) {
  return (
    <ul className={parts.rows}>
      {places.map((placed) => (
        <li key={placed.row.ref}>
          <Link className={parts.row} to={goPlace(placed.row.id)}>
            <Icon icon={PLACE_KINDS[placed.row.kind].icon} size={20} />
            <span className={parts.lines}>
              <span className={parts.name}>
                <Name>{placed.row.name}</Name>
              </span>
              <span className={parts.line}>
                {placed.parent ? <WayAbove placed={placed} /> : PLACE_KINDS[placed.row.kind].label}
                {placed.closed && ' (closed)'}
              </span>
            </span>
            {/* A mark only for what somebody has to see to; what is not known, the place's own page says in words. */}
            {(placed.row.worst === 'bad' || placed.row.worst === 'warn') && (
              <ToneSign tone={placed.row.worst} label={toneWords(placed.row.worst)} size={12} />
            )}
          </Link>
        </li>
      ))}
    </ul>
  );
}

/**
 * One thing with its answer; pressed, it leads to the place it is in. `here`:
 * the page is of that place, and does not say it on every row.
 */
export function ThingLine({
  found,
  of,
  here,
  onPut,
}: {
  found: Found;
  of: OfRow | undefined;
  here?: string;
  onPut?: () => void;
}) {
  const { row, device } = found;
  const canPut = useHasMethod('places.set') === true;
  const what = [row.model ?? device?.state.facts?.model, device?.address].filter(Boolean).join(' · ');
  const isHere = here !== undefined && row.place?.ref === here;
  const body = (
    <>
      <Icon icon={gearIcon(row.kind)} size={20} />
      <span className={parts.lines}>
        <span className={parts.name}>
          <Name>{row.name}</Name>
        </span>
        {!isHere && (
          <span className={parts.line}>
            {row.place ? (
              <bdi>{whereText(of) || [row.place.name, row.at].filter(Boolean).join(', ')}</bdi>
            ) : of?.nowhere ? (
              `No place needed: ${NOWHERE_WORDS[of.nowhere]}`
            ) : (
              'Nobody wrote where it is'
            )}
          </span>
        )}
        {of?.on && (
          <span className={parts.line}>
            {of.on.way === 'up' ? 'Hangs on ' : 'Joined to '}
            <bdi>{onText(of.on)}</bdi>
          </span>
        )}
        {what && <span className={parts.quiet}>{what}</span>}
        {(row.state.word === 'answers' || row.state.word === 'silent') && <StateText state={row.state} />}
      </span>
    </>
  );
  return (
    <li>
      {row.place && !isHere ? (
        <Link className={parts.row} to={goPlace(row.place.id)}>
          {body}
        </Link>
      ) : (
        <div className={parts.row}>
          {body}
          {onPut && canPut && !of?.nowhere && (
            <Button icon={MapPinOff} onClick={onPut}>
              Set
            </Button>
          )}
        </div>
      )}
    </li>
  );
}

/** What the switches last learnt of an address: the port, and where that switch is. */
function OnTheNetwork({ address }: { address: string }) {
  const offered = useHasMethod('locate.host') === true;
  const located = useRpc<Located>('locate.host', { query: address } satisfies LocateParams, { enabled: offered });
  if (!offered) return null;
  const best = located.data?.best === undefined ? undefined : located.data.locations[located.data.best];
  const isLab = Boolean(located.data?.network);
  return (
    <section className={parts.section}>
      <h2>On the network</h2>
      {located.isPending ? (
        <Skeleton height={56} shape="block" />
      ) : located.error ? (
        <p className={parts.quiet}>{located.error.message}</p>
      ) : best ? (
        <div className={styles.port}>
          <p className={parts.name}>
            <Name>{best.device}</Name> <bdi className="mono">{best.interface}</bdi>
            {isLab && ' (of a lab)'}
            {/* Of an access port too: a switch without management in between is seen by nobody. */}
            {!isLab && ', or behind it'}
          </p>
          <FoundPlace query={address} port={best} isLab={isLab} pathOf={goPlace} />
          <p className={parts.quiet}>{best.why}</p>
        </div>
      ) : (
        <p className={parts.quiet}>No switch that Nocturne reads has it in its table now.</p>
      )}
    </section>
  );
}
