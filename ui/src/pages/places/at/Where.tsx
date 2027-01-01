/**
 * The line *Where* of a device's page: "Closet 2, Rack 1, U41; hangs on
 * SW-CORE Gi1/0/5", or "Place not set" [Set].
 */

import { useState } from 'react';
import { Link } from 'react-router';
import { useHasMethod } from '@/api/hooks';
import type { HangsOn, OfRow } from '@/api/types/places/tree';
import { Button } from '@/design/Button';
import type { KeyValueItem } from '@/design/KeyValue';
import { Tooltip } from '@/design/Tooltip';
import type { Choice } from '../pick/choice';
import { NOWHERE_WORDS } from '../pick/choice';
import { placePath, refPath } from '../shared/doors';
import { Known } from '../shared/Known';
import { usePlaces } from '../shared/usePlaces';
import { Name, Way } from '../shared/Way';
import { PutDialog } from '../things/PutDialog';
import styles from './at.module.css';
import { refOfDevice, useWhere } from './useWhere';
import { fromBuilding, onShort, onText, onTitle } from './words';

/** What of a device these parts need. */
export interface Located {
  id: string;
  name: string;
  lab?: { lab_id: string } | null;
}

export function OnWhat({ on, linked = false }: { on: HangsOn; linked?: boolean }) {
  const to = linked ? refPath(on.ref) : null;
  const text = <bdi>{linked ? onText(on) : onShort(on)}</bdi>;
  return (
    <Tooltip content={onTitle(on)}>
      <span className={styles.text} {...(linked ? {} : { tabIndex: -1 })}>
        {on.way === 'either' && <span aria-hidden="true">↔ </span>}
        {to ? (
          <Link className={styles.link} to={to}>
            {text}
          </Link>
        ) : (
          text
        )}
        {on.more ? <span className={styles.muted}> +{on.more}</span> : null}
      </span>
    </Tooltip>
  );
}

function WhereValue({ row, children }: { row: OfRow; children?: React.ReactNode }) {
  return (
    <span className={styles.where}>
      <span className={styles.line}>
        {row.place ? (
          <span className={styles.known}>
            <Known basis={row.place.basis} />
            <span className={styles.text}>
              <Link className={styles.link} to={placePath(row.place.id)}>
                <Way names={fromBuilding(row)} />
              </Link>
              {row.at && (
                <>
                  , <Name>{row.at}</Name>
                </>
              )}
            </span>
          </span>
        ) : row.nowhere ? (
          <span>No place needed: {NOWHERE_WORDS[row.nowhere]}</span>
        ) : (
          <span className={styles.muted}>Place not set</span>
        )}
        {children}
      </span>
      {row.on && (
        <span>
          {row.on.way === 'up' ? 'hangs on ' : 'joined to '}
          <OnWhat on={row.on} linked />
        </span>
      )}
    </span>
  );
}

const choiceNow = (row: OfRow | undefined): Choice | null =>
  row?.place ? { is: 'place', ref: row.place.ref } : row?.nowhere ? { is: 'nowhere', nowhere: row.nowhere } : null;

/**
 * For the list of what is known of a device. Nothing at all where this build
 * has no places, and for a device of a lab nobody gave one: it stands nowhere.
 */
export function useWhereItem(device: Located | undefined): KeyValueItem[] {
  const canSet = useHasMethod('places.set') === true;
  const where = useWhere(device ? [device.id] : []);
  const row = device && where.rows?.get(device.id);
  if (!device || !where.offered) return [];
  const isLab = Boolean(device.lab);
  if (isLab && !row?.place) return [];
  return [
    {
      label: 'Where',
      value: row ? (
        <WhereValue row={row}>{canSet && !isLab && <SetPlace device={device} now={choiceNow(row)} />}</WhereValue>
      ) : where.error ? (
        <span className={styles.line}>
          <span className={styles.muted}>Could not be read: {where.error.message}</span>
          <Button size="sm" onClick={where.refetch}>
            Try again
          </Button>
        </span>
      ) : null,
    },
  ];
}

function SetPlace({ device, now }: { device: Located; now: Choice | null }) {
  const [isOpen, setOpen] = useState(false);
  return (
    <>
      <Button size="sm" onClick={() => setOpen(true)} aria-label={now ? 'Change the place' : 'Set the place'}>
        {now ? 'Change' : 'Set'}
      </Button>
      {isOpen && <PutDevices devices={[device]} to={now} onClose={() => setOpen(false)} />}
    </>
  );
}

/** Asks for the place of some devices and writes it. */
export function PutDevices({
  devices,
  to,
  onClose,
}: {
  devices: readonly Located[];
  to?: Choice | null;
  onClose: () => void;
}) {
  const { places, query } = usePlaces();
  // The field says "a place that is gone" of a place it has not read yet.
  if (query.isPending) return null;
  return (
    <PutDialog
      things={devices.map((device) => ({ ref: refOfDevice(device.id), name: device.name }))}
      places={places}
      {...(to ? { to } : {})}
      onClose={onClose}
      onDone={onClose}
    />
  );
}

