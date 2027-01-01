/** One place, for whoever stands before its door: what to mind, whom to call, what is wrong, what is in it. */

import { Clock, DoorClosed, Hand, KeyRound, Megaphone, Phone, Zap } from 'lucide-react';
import { useParams } from 'react-router';
import { useRpc } from '@/api/hooks';
import type { DeviceRow } from '@/api/types/core';
import type { Place } from '@/api/types/places/door';
import type { Held, OfRow, PlacePage, Rows, ThingRow } from '@/api/types/places/tree';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Icon, type LucideIcon } from '@/design/Icon';
import { Skeleton } from '@/design/Skeleton';
import { formatCount, plural } from '@/lib/format';
import { dayOf } from '@/pages/places/shared/days';
import { PLACE_KINDS } from '@/pages/places/shared/kinds';
import { type Placed, wayAbove } from '@/pages/places/shared/places';
import { HEALTH_MS, useAllRows, usePlaces } from '@/pages/places/shared/usePlaces';
import { Name } from '@/pages/places/shared/Way';
import { GoFrame } from '../frame/GoFrame';
import parts from '../frame/parts.module.css';
import { goPlace, PlaceRows, ThingLine } from '../find/Find';

const FIND = { to: '/go/find', label: 'Find' };
const SHOWN = 100;

export default function GoPlace() {
  const { '*': rest = '' } = useParams();
  const id = rest.split('/')[1] ?? '';
  const { places, query } = usePlaces();
  const placed = places.byId.get(id);

  if (!placed) {
    return (
      <GoFrame title="Place" back={FIND}>
        {query.isPending ? (
          <Skeleton height={120} shape="block" />
        ) : query.isError && !query.data ? (
          <ErrorState size="compact" title="The places could not be read" error={query.error} onRetry={() => void query.refetch()} />
        ) : (
          <EmptyState icon={DoorClosed} title="This place is gone" description="Somebody removed it, or joined it to another one." />
        )}
      </GoFrame>
    );
  }
  return <One key={placed.row.ref} placed={placed} />;
}

function One({ placed }: { placed: Placed }) {
  const { ref } = placed.row;
  const page = useRpc<PlacePage>('places.get', { ref }, { invalidateOn: ['places.changed'], refetchInterval: HEALTH_MS });
  const things = useAllRows<ThingRow>('places.contents', [{ ref, deep: true }], { also: 'devices.changed', health: true });
  const devices = useRpc<DeviceRow[]>('devices.list', undefined, { invalidateOn: ['devices.changed'] });
  const byId = new Map(devices.data?.map((device) => [device.id, device]));
  const all = (things.data ?? []).filter((row) => row.standing !== 'retired');
  // Read one after the other, trouble stands above the list and not in it once more.
  const silent = all.filter((row) => row.state.word === 'silent');
  const here = all.filter((row) => row.place?.ref === ref && row.state.word !== 'silent');
  const shown = [...silent, ...here].slice(0, SHOWN);
  const refs = shown.map((row) => row.ref);
  const of = useRpc<Rows<OfRow>>('places.of', { refs }, { enabled: refs.length > 0, invalidateOn: ['places.changed', 'devices.changed'] });
  const words = new Map(of.data?.rows.map((row) => [row.ref, row]));

  const record = page.data?.record as Place | undefined;
  const now = Date.now();
  const notices = (record?.notices ?? []).filter((one) => one.until === undefined || one.until >= now);
  const calls = (page.data?.contacts ?? []).filter((one) => one.role !== 'owner' && one.phone);
  const [first, ...others] = calls;
  const access = page.data?.access;
  const children = placed.children.filter((child) => !child.closed || placed.closed);
  const back = placed.parent ? { to: goPlace(placed.parent.row.id), label: placed.parent.row.name } : FIND;
  const line = (row: ThingRow) => (
    <ThingLine
      key={row.ref}
      found={{ row, device: row.device_id === undefined ? undefined : byId.get(row.device_id) }}
      of={words.get(row.ref)}
      here={ref}
    />
  );

  return (
    <GoFrame
      title={placed.row.name}
      back={back}
      main={
        first && (
          <a className={parts.big} href={`tel:${dialled(first.phone)}`}>
            <Icon icon={Phone} size={20} /> Call <Name>{first.name}</Name>
          </a>
        )
      }
    >
      <p className={parts.way}>
        {PLACE_KINDS[placed.row.kind].label}
        {placed.parent && <bdi> · {wayAbove(placed)}</bdi>}
        {placed.closed && ' · closed'}
      </p>

      {page.isError && !page.data ? (
        <ErrorState
          size="compact"
          title="Key, telephone and notices could not be read"
          error={page.error}
          onRetry={() => void page.refetch()}
        />
      ) : (
        <section className={parts.section} aria-label="At the door">
          {record?.keep_off && (
            <p className={parts.notice} data-tone="bad">
              <Icon icon={Hand} size={18} />
              <span>
                <strong>Do not touch:</strong> <bdi>{record.keep_off.why}</bdi>
                {record.keep_off.whose && (
                  <>
                    . Ask <Name>{record.keep_off.whose}</Name>
                  </>
                )}
              </span>
            </p>
          )}
          {notices.map((one) => (
            <p key={`${one.text} ${one.until}`} className={parts.notice}>
              <Icon icon={Megaphone} size={18} />
              <span>
                <bdi>{one.text}</bdi>
                {one.until !== undefined && ` until ${dayOf(one.until, { short: true })}`}
              </span>
            </p>
          ))}
          {(access?.key || access?.hours || access?.rules || access?.breaker || others.length > 0) && (
            <ul className={parts.rows}>
              <Fact icon={KeyRound} word="Key" held={access?.key} />
              <Fact icon={Clock} word="When" held={access?.hours} />
              <Fact icon={Hand} word="Mind" held={access?.rules} />
              <Fact icon={Zap} word="Breaker" held={access?.breaker} />
              {others.map((one) => (
                <li key={`${one.ref} ${one.role}`}>
                  <a className={parts.row} href={`tel:${dialled(one.phone)}`}>
                    <Icon icon={Phone} size={20} />
                    <span className={parts.lines}>
                      <Name>{one.name}</Name>
                      <span className={parts.line}>{one.phone}</span>
                    </span>
                  </a>
                </li>
              ))}
            </ul>
          )}
        </section>
      )}

      {things.isError && !things.data ? (
        <ErrorState size="compact" title="What is in it could not be read" error={things.error} onRetry={() => void things.refetch()} />
      ) : things.isPending ? (
        <Skeleton height={120} shape="block" />
      ) : (
        <>
          {silent.length > 0 && (
            <section className={parts.section}>
              <h2>Silent, {formatCount(silent.length)}</h2>
              <ul className={parts.rows}>{shown.filter((row) => row.state.word === 'silent').map((row) => line(row))}</ul>
            </section>
          )}
          {children.length > 0 && (
            <section className={parts.section}>
              <h2>In it</h2>
              <PlaceRows places={children} />
            </section>
          )}
          {here.length > 0 && (
            <section className={parts.section}>
              <h2>Things here, {formatCount(here.length)}</h2>
              <ul className={parts.rows}>{shown.filter((row) => row.state.word !== 'silent').map((row) => line(row))}</ul>
              {silent.length + here.length > SHOWN && (
                <p className={parts.quiet}>{formatCount(silent.length + here.length - SHOWN)} more: Find has them all.</p>
              )}
            </section>
          )}
          <NotKnown rows={all} />
          {all.length === 0 && children.length === 0 && <p className={parts.quiet}>Nothing is written in it yet.</p>}
        </>
      )}
    </GoFrame>
  );
}

/** What the lists leave out: which of the things in it say nothing of themselves, and why that is no fault. */
function NotKnown({ rows }: { rows: readonly ThingRow[] }) {
  const count = (word: ThingRow['state']['word']) => rows.filter((row) => row.state.word === word).length;
  const [unknown, notAsked] = [count('unknown'), count('not_asked')];
  return (
    <>
      {unknown > 0 && (
        <p className={parts.quiet}>
          {plural(unknown, 'thing')} in it: not known whether {unknown === 1 ? 'it answers' : 'they answer'}.
        </p>
      )}
      {notAsked > 0 && (
        <p className={parts.quiet}>
          {plural(notAsked, 'thing')} in it {notAsked === 1 ? 'is' : 'are'} not asked whether {notAsked === 1 ? 'it answers' : 'they answer'}.
        </p>
      )}
    </>
  );
}

const dialled = (phone: string | undefined) => (phone ?? '').replace(/[^\d+]/g, '');

function Fact({ icon, word, held }: { icon: LucideIcon; word: string; held: Held | undefined }) {
  if (!held) return null;
  return (
    <li className={parts.row}>
      <Icon icon={icon} size={20} label={word} />
      <span className={parts.lines}>
        <bdi>{held.text}</bdi>
        {held.of && (
          <span className={parts.line}>
            of <Name>{held.of.name}</Name>
          </span>
        )}
      </span>
    </li>
  );
}
