/**
 * The finds of one scan, one row per address that answered (or, in a crawl,
 * that a managed device told us about).
 *
 * A cell that has nothing to say shows a dash with the reason on hover — "no
 * SNMP agent answered" is a different fact from "the agent gave no name", and
 * both from "nothing was sent to it" — and the device type is either what the
 * profile registry matched or *Unknown device*. Everything a device said
 * (names, banners, sysDescr) is rendered as text. An address that exists only
 * inside a lab carries the LAB pill, like every simulated thing.
 */

import { Ban, CirclePlus, FlaskConical, Info, Server } from 'lucide-react';
import type { ReactNode } from 'react';
import { Link, useNavigate } from 'react-router';
import type { Found, ScanKind } from '@/api/types/discovery';
import { LabPill, StatusPill } from '@/design/StatusPill';
import { Table, type TableColumn } from '@/design/Table';
import type { MenuEntry } from '@/design/Menu';
import { EMPTY } from '@/lib/format';
import { compareIp } from '@/lib/net';
import {
  findKey,
  identity,
  liveness,
  methodLabel,
  names,
  portsLabel,
  rttLabel,
  standing,
  STANDING_LABEL,
} from './reading';
import styles from './FindsTable.module.css';

export interface FindsTableProps {
  kind: ScanKind | string;
  rows: readonly Found[];
  loading: boolean;
  /** `findKey`s of the ticked finds. */
  selected: ReadonlySet<string>;
  onSelect: (selected: Set<string>) => void;
  onOpen: (found: Found) => void;
  onAdd: (addresses: string[]) => void;
  onIgnore: (addresses: string[]) => void;
  /** What the table says when it has no rows: the scan decides, it knows why. */
  empty: ReactNode;
}

function Missing({ why }: { why: string }) {
  return (
    <span className={styles.missing} title={why}>
      {EMPTY}
      <span className="visually-hidden"> ({why})</span>
    </span>
  );
}

function StandingCell({ found }: { found: Found }) {
  const where = standing(found);
  if (where === 'managed' && found.device_id) {
    const name = found.device_name ?? found.device_id;
    return (
      <Link
        className={styles.device}
        to={`/devices/${found.device_id}`}
        title={`In the inventory as ${name}`}
        aria-label={`In the inventory as ${name}: open the device`}
      >
        <StatusPill tone="ok">In the inventory</StatusPill>
      </Link>
    );
  }
  if (where === 'lab') {
    return (
      <StatusPill tone="maint" icon={FlaskConical} title={liveness(found).detail}>
        {STANDING_LABEL.lab}
      </StatusPill>
    );
  }
  return (
    <StatusPill tone={where === 'new' ? 'info' : 'idle'} icon={where === 'ignored' ? Ban : CirclePlus}>
      {STANDING_LABEL[where]}
    </StatusPill>
  );
}

function AddressCell({ found }: { found: Found }) {
  const address = <span title={found.address}>{found.address}</span>;
  if (!found.lab_id) return address;
  return (
    <span className={styles.labAddress}>
      {address}
      <LabPill title="This address exists only inside a lab: simulated, not on the real network" />
    </span>
  );
}

function AnsweredCell({ found }: { found: Found }) {
  const live = liveness(found);
  if (live.kind !== 'answered') {
    return (
      <span className={styles.quiet} title={live.detail}>
        {live.label}
      </span>
    );
  }
  return (
    <span title={live.detail}>
      {live.label}
      {live.rttMs !== null && <span className={styles.unit}> · {rttLabel(live.rttMs)}</span>}
    </span>
  );
}

/** Nothing was sent to it, so a gap in its row is not an answer it failed to give. */
function notProbed(found: Found): boolean {
  return liveness(found).kind === 'not_probed';
}

/**
 * Which device it is: the inventory's name for one that is managed, else the
 * name another device's table gives it — that device's word, and shown so.
 */
function DeviceCell({ found }: { found: Found }) {
  if (found.device_id) {
    const name = found.device_name ?? found.device_id;
    return (
      <Link className={styles.name} to={`/devices/${found.device_id}`} title={`In the inventory as ${name}`}>
        {name}
      </Link>
    );
  }
  const reported = found.told_by?.reported_name;
  if (reported) {
    return (
      <span className={styles.quiet} title={`${found.told_by?.device_name} reports it as ${reported}`}>
        {reported}
      </span>
    );
  }
  return <Missing why={found.told_by ? `${found.told_by.device_name} has no name for it` : 'not in the inventory'} />;
}

function OwnNameCell({ found }: { found: Found }) {
  const { own } = names(found);
  if (own) return <span title={`The device calls itself ${own} (sysName)`}>{own}</span>;
  if (notProbed(found)) return <Missing why="nothing was sent to it" />;
  return <Missing why={found.snmp ? 'the SNMP agent gave no name' : 'no SNMP agent answered'} />;
}

function DnsCell({ found }: { found: Found }) {
  const { dns } = names(found);
  if (dns) return <span title={`Reverse DNS says ${dns}`}>{dns}</span>;
  return <Missing why="no reverse-DNS name was recorded" />;
}

function TypeCell({ found }: { found: Found }) {
  const what = identity(found);
  if (what.kind === 'not_asked') {
    return (
      <span className={styles.quiet} title="Nothing was sent to it, so nothing could identify it.">
        Not identified
      </span>
    );
  }
  if (what.kind === 'unknown') {
    return (
      <span className={styles.unknown} title="No device type's detect rules matched. Nothing is guessed from ports, the MAC vendor or a name.">
        Unknown device
      </span>
    );
  }
  return (
    <span title={`${what.name}, matched ${methodLabel(what.method)}: ${what.evidence}`}>
      {what.name}
      <span className={styles.unit}> · {methodLabel(what.method)}</span>
    </span>
  );
}

function PortsCell({ found }: { found: Found }) {
  if (found.open_ports.length === 0) {
    // The find does not record which ports the scan tried, possibly none.
    return <Missing why={notProbed(found) ? 'nothing was sent to it' : 'no open port was recorded'} />;
  }
  const label = portsLabel(found.open_ports);
  return <span title={label}>{label}</span>;
}

function HardwareCell({ found }: { found: Found }) {
  if (!found.mac) return <Missing why="only hosts on a segment this machine is attached to have one here" />;
  const text = found.vendor ? `${found.mac} · ${found.vendor}` : found.mac;
  return <span title={text}>{text}</span>;
}

function ToldByCell({ found }: { found: Found }) {
  const told = found.told_by;
  if (!told) return <Missing why="not from a crawl" />;
  const where = told.local_interface ? ` on ${told.local_interface}` : '';
  const text = `${told.device_name} · ${told.protocol}${where}`;
  return <span title={text}>{text}</span>;
}

/**
 * The columns a kind of scan needs at a glance. A sweep is read by what each
 * host said about itself; a crawl by which device each address is and who
 * reported it, so there the device's own name and its ports (empty for every
 * candidate that was not probed) start hidden and the column chooser brings
 * them back.
 *
 * The widths are what the widest content takes, measured in the application's
 * own fonts: any IPv4 address (in a crawl with the LAB pill beside it), the
 * "In the inventory" pill, an answer with its round trip. An address or a
 * standing that is cut off is no answer, so those never are. What is left goes
 * to the other columns: beside the list of scans in a 1440 px window that is
 * just enough for "Unknown device".
 */
function columnsFor(kind: string): TableColumn<Found>[] {
  const crawl = kind === 'crawl';
  const address: TableColumn<Found> = {
    id: 'address',
    header: 'Address',
    cell: (row) => <AddressCell found={row} />,
    compare: (a, b) => compareIp(a.address, b.address),
    mono: true,
    required: true,
    width: crawl ? 190 : 134,
  };
  const standingColumn: TableColumn<Found> = {
    id: 'standing',
    header: 'Standing',
    cell: (row) => <StandingCell found={row} />,
    sortValue: (row) => standing(row),
    width: 144,
  };
  const answered: TableColumn<Found> = {
    id: 'answered',
    header: 'Answered',
    cell: (row) => <AnsweredCell found={row} />,
    sortValue: (row) => liveness(row).label,
    width: crawl ? 114 : 150,
  };
  const device: TableColumn<Found> = {
    id: 'device',
    header: 'Device',
    cell: (row) => <DeviceCell found={row} />,
    sortValue: (row) => row.device_name ?? row.told_by?.reported_name ?? null,
    defaultHidden: !crawl,
  };
  const ownName: TableColumn<Found> = {
    id: 'own_name',
    header: 'sysName',
    cell: (row) => <OwnNameCell found={row} />,
    sortValue: (row) => names(row).own,
    defaultHidden: crawl,
  };
  const dns: TableColumn<Found> = {
    id: 'dns',
    header: 'Reverse DNS',
    cell: (row) => <DnsCell found={row} />,
    sortValue: (row) => names(row).dns,
    defaultHidden: true,
  };
  const type: TableColumn<Found> = {
    id: 'type',
    header: crawl ? 'Type' : 'Device type',
    cell: (row) => <TypeCell found={row} />,
    sortValue: (row) => row.profile?.name ?? null,
  };
  const ports: TableColumn<Found> = {
    id: 'ports',
    header: 'Open ports',
    cell: (row) => <PortsCell found={row} />,
    sortValue: (row) => row.open_ports.length,
    mono: true,
    defaultHidden: crawl,
  };
  if (crawl) {
    const toldBy: TableColumn<Found> = {
      id: 'told_by',
      header: 'Told by',
      cell: (row) => <ToldByCell found={row} />,
      sortValue: (row) => row.told_by?.device_name ?? null,
    };
    return [address, standingColumn, device, answered, toldBy, type, ownName, ports, dns];
  }
  const hardware: TableColumn<Found> = {
    id: 'hardware',
    header: 'Hardware address',
    cell: (row) => <HardwareCell found={row} />,
    sortValue: (row) => row.mac,
    mono: true,
    defaultHidden: true,
  };
  return [address, standingColumn, answered, ownName, type, ports, device, dns, hardware];
}

const SWEEP_COLUMNS = columnsFor('sweep');
const CRAWL_COLUMNS = columnsFor('crawl');

export function FindsTable({
  kind,
  rows,
  loading,
  selected,
  onSelect,
  onOpen,
  onAdd,
  onIgnore,
  empty,
}: FindsTableProps) {
  const navigate = useNavigate();
  const crawl = kind === 'crawl';

  const actions = (row: Found): MenuEntry[] => {
    const where = standing(row);
    const entries: MenuEntry[] = [{ label: 'Show what is known', icon: Info, onSelect: () => onOpen(row) }];
    if (where === 'new') {
      entries.push({ label: 'Add to the inventory…', icon: CirclePlus, onSelect: () => onAdd([row.address]) });
      entries.push({ label: 'Ignore…', icon: Ban, onSelect: () => onIgnore([row.address]) });
    }
    if (where === 'managed' && row.device_id) {
      const id = row.device_id;
      entries.push({ label: 'Open the device', icon: Server, onSelect: () => void navigate(`/devices/${id}`) });
    }
    return entries;
  };

  return (
    <Table
      id={crawl ? 'discovery.finds.crawl' : 'discovery.finds.sweep'}
      aria-label="Finds"
      columns={crawl ? CRAWL_COLUMNS : SWEEP_COLUMNS}
      rows={rows}
      rowKey={findKey}
      loading={loading}
      selection={{ selected, onChange: onSelect }}
      onRowActivate={onOpen}
      rowActions={actions}
      defaultSort={{ columnId: 'address', direction: 'asc' }}
      empty={empty}
      fill
    />
  );
}
