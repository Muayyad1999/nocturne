/** The columns of the list that need nobody but this delivery. */

import { Link } from 'react-router';
import type { CameraRow } from '@/api/types/cameras/list';
import { Badge } from '@/design/Badge';
import { StatusDot } from '@/design/StatusDot';
import type { StatusTone } from '@/design/tone';
import { compareIp, compareNatural } from '@/lib/net';
import { Copy } from '../frame/Copy';
import { BuildingText, PlaceCell } from '../frame/Place';
import type { CameraColumn } from '../frame/registry';
import { COLUMN, KIND, LIST, STATE } from '../words/list';
import { PLACE } from '../words/place';
import styles from './List.module.css';

export const TONE: Record<CameraRow['tone'], StatusTone> = {
  ok: 'ok',
  bad: 'crit',
  off: 'maint',
  unknown: 'idle',
};

/** Rows without an address go last in both directions as far as the table knows. */
const byAddress = (a: CameraRow, b: CameraRow) => compareIp(a.address ?? '~', b.address ?? '~');

const carrier = (row: CameraRow) => row.where.box ?? row.where.switch;
const byPort = (a: CameraRow, b: CameraRow) =>
  Number(!carrier(a)) - Number(!carrier(b)) ||
  compareNatural(carrier(a)?.name ?? '', carrier(b)?.name ?? '') ||
  compareNatural(carrier(a)?.port ?? '~', carrier(b)?.port ?? '~');

function label(row: CameraRow, field: 'maker' | 'model' | 'serial' | 'mac'): boolean {
  return row.written?.includes(field) ?? false;
}

const modelOf = (row: CameraRow) => [row.maker, row.model].filter(Boolean).join(' ');

export function StateText({ row }: { row: CameraRow }) {
  return (
    <span className={styles.state}>
      <StatusDot tone={TONE[row.tone]} size={9} />
      <span className={styles.cut} dir="auto" title={row.says}>
        {row.says}
      </span>
      {row.state !== 'in_use' && <Badge variant="outline">{STATE[row.state]}</Badge>}
    </span>
  );
}

/** Below headings that name the building and the switch, rows do not repeat them. */
export function underHeadings(columns: readonly CameraColumn[]): CameraColumn[] {
  return columns.map((column) =>
    column.id === 'port' ? { ...column, cell: (row) => <PlaceCell under of={row.name} where={row.where} /> } : column,
  );
}

export const columns: CameraColumn[] = [
  {
    id: 'number',
    order: 10,
    header: COLUMN.number,
    width: 60,
    align: 'right',
    sortValue: (row) => row.number,
    text: (row) => row.number?.toString() ?? '',
    cell: (row) => row.number ?? <span className={styles.muted}>–</span>,
  },
  {
    id: 'name',
    order: 20,
    header: COLUMN.name,
    required: true,
    sortValue: (row) => row.name,
    text: (row) => row.name,
    cell: (row) => (
      <span className={styles.name}>
        <Link
          to={`/cameras/c/${row.device_id}`}
          className={styles.link}
          // Cut at its own end, also where the page runs the other way.
          dir="auto"
          // Wherever this link is read on its own, it says where the camera is.
          title={`${row.name} · ${row.where.line}`}
        >
          {row.name}
        </Link>
        {row.kind !== 'camera' && <Badge variant="outline">{KIND[row.kind]}</Badge>}
        {row.looks_at && (
          <span className={styles.looksAt} dir="auto" title={row.looks_at}>
            {row.looks_at}
          </span>
        )}
      </span>
    ),
  },
  {
    id: 'state',
    order: 30,
    header: COLUMN.state,
    width: 150,
    sortValue: (row) => ({ silent: 0, not_asked: 1, answers: 2, off: 3 })[row.word],
    text: (row) => (row.state === 'in_use' ? row.says : `${STATE[row.state]}. ${row.says}`),
    cell: (row) => <StateText row={row} />,
  },
  {
    id: 'building',
    order: 40,
    header: COLUMN.building,
    width: 112,
    sortValue: (row) => row.where.building?.name,
    text: (row) => {
      const { building } = row.where;
      if (!building) return PLACE.notKnown;
      return building.sure ? building.name : PLACE.assumed(building.name);
    },
    cell: (row) => <BuildingText where={row.where} />,
  },
  {
    id: 'port',
    order: 50,
    header: COLUMN.port,
    width: 300,
    compare: byPort,
    text: (row) => row.where.line,
    cell: (row) => <PlaceCell of={row.name} where={row.where} />,
  },
  {
    id: 'address',
    order: 60,
    header: COLUMN.address,
    width: 132,
    compare: byAddress,
    text: (row) => row.address ?? LIST.noAddress,
    cell: (row) =>
      row.address ? (
        <Copy what={COLUMN.address} value={row.address} />
      ) : (
        <span className={styles.muted}>{LIST.noAddress}</span>
      ),
  },
  {
    id: 'model',
    order: 70,
    header: COLUMN.model,
    width: 170,
    defaultHidden: true,
    sortValue: (row) => modelOf(row) || undefined,
    text: (row) => modelOf(row) || LIST.notRead,
    cell: (row) => (
      <Typed
        text={modelOf(row)}
        written={label(row, 'maker') || label(row, 'model')}
      />
    ),
  },
  {
    id: 'mac',
    order: 80,
    header: COLUMN.mac,
    width: 160,
    defaultHidden: true,
    sortValue: (row) => row.mac,
    text: (row) => row.mac ?? PLACE.notKnown,
    cell: (row) =>
      row.mac ? <Copy what={COLUMN.mac} value={row.mac} /> : <span className={styles.muted}>{PLACE.notKnown}</span>,
  },
  {
    id: 'serial',
    order: 90,
    header: COLUMN.serial,
    width: 170,
    defaultHidden: true,
    sortValue: (row) => row.serial,
    text: (row) => row.serial ?? LIST.notRead,
    cell: (row) =>
      row.serial ? (
        <Copy what={COLUMN.serial} value={row.serial} />
      ) : (
        <span className={styles.muted}>{LIST.notRead}</span>
      ),
  },
  {
    id: 'kind',
    order: 100,
    header: COLUMN.kind,
    width: 100,
    defaultHidden: true,
    sortValue: (row) => KIND[row.kind],
    text: (row) => KIND[row.kind],
    cell: (row) => KIND[row.kind],
  },
  {
    id: 'tags',
    order: 110,
    header: COLUMN.tags,
    width: 170,
    defaultHidden: true,
    sortValue: (row) => row.tags.join(' ') || undefined,
    text: (row) => row.tags.join(' '),
    cell: (row) => (
      <span className={styles.tags}>
        {row.tags.map((tag) => (
          <Badge key={tag}>{tag}</Badge>
        ))}
      </span>
    ),
  },
];

/** A value that came from a list is told apart from one the camera gave. */
function Typed({ text, written }: { text: string; written: boolean }) {
  if (!text) return <span className={styles.muted}>{LIST.notRead}</span>;
  return (
    <span className={written ? styles.fromList : undefined} title={written ? `${text} · ${LIST.onList}` : text}>
      {text}
    </span>
  );
}
