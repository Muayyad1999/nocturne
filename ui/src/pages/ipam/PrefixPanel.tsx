/**
 * One block: what it is, what is inside it, and on whose authority.
 *
 * The header says in one line whether this block is somebody's plan or only a
 * discovery, and a discovered block shows the interfaces it was inferred from
 * rather than a bare badge. Utilisation is a percentage only where a
 * percentage can mean something; for a block larger than 64 bits it is what is
 * known to be in use, in the backend's own exact figure.
 *
 * What is spoken for without answering has a list of its own: those are the
 * addresses that look free in every table and break two routers when somebody
 * takes one.
 */

import {
  ArrowLeft,
  CircleDot,
  Pencil,
  Plus,
  Scissors,
  Server,
  Trash2,
  Wand2,
} from 'lucide-react';
import { Link } from 'react-router';
import type { NotRead as Unread, PrefixDetail, Taken } from '@/api/types/ipam';
import { Badge } from '@/design/Badge';
import { Button, IconButton } from '@/design/Button';
import { Icon } from '@/design/Icon';
import type { KeyValueItem } from '@/design/KeyValue';
import { Panel } from '@/design/Panel';
import { LabPill } from '@/design/StatusPill';
import { TimeAgo } from '@/design/TimeAgo';
import { Tooltip } from '@/design/Tooltip';
import { formatCount, formatPercent, plural } from '@/lib/format';
import { rangeText } from './addresses';
import { AddressGrid } from './AddressGrid';
import type { FactField } from './block-facts';
import { DhcpFill, DhcpNotes, DhcpWithin, FactList } from './BlockFacts';
import { devicePath } from './HolderCard';
import { DhcpNotRead, NotRead } from './NotRead';
import { OneForMany } from './OneForMany';
import styles from './PrefixPanel.module.css';
import {
  claimedText,
  contentsText,
  goneText,
  recordState,
  siteLabel,
  sightingText,
  utilisation,
  type LabNames,
} from './tree';

export interface PrefixPanelProps {
  detail: PrefixDetail;
  labNames: LabNames;
  selectedAddress: string | null;
  onSelectAddress: (ip: string) => void;
  rereading: boolean;
  onReread: (deviceIds: readonly string[]) => void;
  /** Opens the form, at the field that is asked for when there is one. */
  onEdit: (field?: FactField) => void;
  /** Opens the form for a new block of this network, inside this one. */
  onMakeBlock: (cidr: string) => void;
  onSplit: () => void;
  onFreeSpace: () => void;
  onReserve: () => void;
  onDelete: () => void;
  onAddRecord: () => void;
  /** Back to the list, where there is only room for one of the two. */
  onBack: () => void;
}

export function PrefixPanel({
  detail,
  labNames,
  selectedAddress,
  onSelectAddress,
  rereading,
  onReread,
  onEdit,
  onMakeBlock,
  onSplit,
  onFreeSpace,
  onReserve,
  onDelete,
  onAddRecord,
  onBack,
}: PrefixPanelProps) {
  const row = detail.prefix;
  const record = recordState(row);
  const used = utilisation(row);
  const site = siteLabel(row.site, labNames);
  const isLab = row.site?.startsWith('lab:') ?? false;
  const gone = goneText(row);

  const whose: KeyValueItem[] = [
    { label: 'Site', value: site },
    { label: 'Role', value: row.role ?? null },
  ];
  const written: KeyValueItem[] = [
    {
      label: 'Child blocks',
      value:
        row.children === 0
          ? 'none'
          : `${plural(row.children, 'block')} · ${formatPercent(row.child_coverage_pct)} of this block covered`,
    },
    {
      label: 'Written',
      value:
        record.kind === 'documented' ? <TimeAgo at={row.updated_at} /> : 'never — nobody has documented this block',
    },
  ];

  return (
    <div className={styles.panel}>
      <Button size="sm" variant="ghost" icon={ArrowLeft} className={styles.back} onClick={onBack}>
        All blocks
      </Button>
      <header className={styles.head}>
        <div className={styles.title}>
          <h2 className={styles.cidr}>{row.cidr}</h2>
          {isLab && <LabPill />}
          <Tooltip content={record.meaning}>
            <Badge tone={record.tone} variant="outline">
              {record.label}
            </Badge>
          </Tooltip>
          {row.name !== '' && <span className={styles.name}>{row.name}</span>}
        </div>

        <div className={styles.actions}>
          <Button size="sm" variant="secondary" icon={Pencil} onClick={() => onEdit()}>
            Edit
          </Button>
          <Button size="sm" variant="ghost" icon={Wand2} onClick={onFreeSpace}>
            Free space
          </Button>
          <Button size="sm" variant="ghost" icon={Scissors} onClick={onSplit}>
            Split…
          </Button>
          <Button size="sm" variant="ghost" icon={Plus} onClick={onReserve}>
            Reserve…
          </Button>
          <IconButton
            size="sm"
            variant="ghost"
            icon={Trash2}
            aria-label={`Delete the record for ${row.cidr}`}
            onClick={onDelete}
          />
        </div>
      </header>

      {row.description !== '' && <p className={styles.description}>{row.description}</p>}

      {gone !== null && (
        <div className={styles.provenance} role="note">
          <Icon icon={CircleDot} size={13} />
          <span>{gone}</span>
        </div>
      )}

      {record.kind === 'discovered' && (
        <div className={styles.provenance} role="note">
          <Icon icon={CircleDot} size={13} />
          <div>
            <p className={styles.provenanceTitle}>
              This block is not in anybody’s plan. It exists because an address was seen inside it.
            </p>
            {detail.prefix.discovered_from.length > 0 && (
              <ul className={styles.provenanceList}>
                {detail.prefix.discovered_from.map((sighting) => (
                  <li key={`${sighting.device_id}-${sighting.interface}-${sighting.cidr}`}>
                    <span className={styles.mono}>{sighting.cidr}</span> on{' '}
                    {sightingText(sighting)} · read <TimeAgo at={sighting.collected_at} />
                  </li>
                ))}
              </ul>
            )}
            {/* The one call to action for a discovered block, next to the
                evidence that explains why it is offered. */}
            <Button size="sm" variant="secondary" icon={Pencil} onClick={() => onEdit()}>
              Document this block
            </Button>
          </div>
        </div>
      )}

      <div className={styles.useRow}>
        {used.known ? (
          <>
            <div className={styles.useFigures}>
              <span className={styles.usePct} data-tone={used.tone}>
                {formatPercent(used.pct)}
              </span>
              <span className={styles.useLabel}>{claimedText(row)}</span>
            </div>
            <span className={styles.bar} data-tone={used.tone}>
              <span className={styles.fill} style={{ width: `${Math.min(100, used.pct)}%` }} />
            </span>
            <p className={styles.useDetail}>
              {contentsText(row)} · {formatCount(used.free)} with no record and nothing seen
            </p>
            {used.meantFull && (
              <p className={styles.useDetail}>
                A link or a loopback: a block of this size is meant to be full.
              </p>
            )}
          </>
        ) : (
          <>
            <div className={styles.useFigures}>
              <span className={styles.usePct} data-tone="idle">
                {formatCount(used.used)}
              </span>
              <span className={styles.useLabel}>
                known to be in use, of {used.usableText} addresses
              </span>
            </div>
            <p className={styles.useDetail}>{used.reason}</p>
          </>
        )}
      </div>

      {detail.facts.fill && (
        <DhcpFill fill={detail.facts.fill} onLimit={() => onEdit('dhcp_alert_pct')} />
      )}

      <FactList
        before={whose}
        facts={detail.facts}
        after={written}
        holdsBlocks={row.children > 0 || detail.facts.within.length > 0}
        onType={onEdit}
        className={styles.facts}
      />
      <DhcpWithin networks={detail.facts.within} onMake={onMakeBlock} />
      <DhcpNotes facts={detail.facts} />

      <Panel title="Addresses" padding="md" actions={<AddRecord onAddRecord={onAddRecord} />}>
        <DhcpNotRead rows={detail.dhcp_not_read} />
        <OneForMany rows={detail.one_for_many} inLab={isLab} />
        <AddressGrid
          detail={detail}
          selected={selectedAddress}
          onSelect={onSelectAddress}
          rereading={rereading}
          onReread={onReread}
        />
      </Panel>

      {(detail.taken.length > 0 || detail.not_read.length > 0) && (
        <SpokenFor taken={detail.taken} notRead={detail.not_read} onSelect={onSelectAddress} />
      )}

      <Panel
        title="Runs with no record and nothing seen"
        padding="md"
        collapsible
        storageId="ipam.free-ranges"
        actions={<span className={styles.count}>{formatCount(detail.free_ranges.length)}</span>}
      >
        {detail.free_ranges.length === 0 ? (
          <p className={styles.quiet}>
            Every address in this block has a record, has been seen, is spoken for, or is handed
            out by DHCP.
          </p>
        ) : (
          <ul className={styles.ranges}>
            {detail.free_ranges.map((range) => (
              <li key={`${range.start}-${range.end}`}>
                <span className={styles.mono}>
                  {rangeText(range.start, range.end)}
                </span>
                <span className={styles.rangeCount}>{range.count_text}</span>
              </li>
            ))}
          </ul>
        )}
        {detail.free_child_prefixes.length > 0 && (
          <p className={styles.quiet}>
            Child blocks nothing covers: {detail.free_child_prefixes.slice(0, 8).join(', ')}
            {detail.free_child_prefixes.length > 8 &&
              ` and ${formatCount(detail.free_child_prefixes.length - 8)} more`}
          </p>
        )}
      </Panel>

      <Panel
        title="Interfaces configured in this block"
        padding="md"
        collapsible
        storageId="ipam.prefix-devices"
        actions={<span className={styles.count}>{formatCount(row.devices.length)}</span>}
      >
        {row.devices.length === 0 ? (
          <p className={styles.quiet}>
            No collected device has an interface with an address inside this block.
          </p>
        ) : (
          <ul className={styles.devices}>
            {row.devices.map((device) => (
              <li key={`${device.device_id}-${device.interface}-${device.ip}`}>
                <Icon icon={Server} size={12} />
                <span className={styles.mono}>{device.ip}</span>
                <span className={styles.deviceName}>
                  <Link to={devicePath(device.device_id)}>{device.device}</Link> ({device.interface})
                </span>
                {device.lab && <LabPill />}
                {device.prefix_len !== null && (
                  <MaskNote configured={device.prefix_len} block={row.cidr} />
                )}
                <span className={styles.deviceWhen}>
                  read <TimeAgo at={device.collected_at} />
                </span>
              </li>
            ))}
          </ul>
        )}
      </Panel>
    </div>
  );
}

/**
 * What answers nobody and is not free, each with who says so. The devices
 * whose configuration could not be asked stand below it: what they would have
 * said is missing here, and a free address may be one of theirs.
 */
function SpokenFor({
  taken,
  notRead,
  onSelect,
}: {
  taken: readonly Taken[];
  notRead: readonly Unread[];
  onSelect: (ip: string) => void;
}) {
  return (
    <Panel
      title="Spoken for without answering"
      padding="md"
      collapsible
      storageId="ipam.spoken-for"
      actions={<span className={styles.count}>{formatCount(taken.length)}</span>}
    >
      {taken.length === 0 ? (
        <p className={styles.quiet}>
          No stored configuration uses an address of this block without answering on it.
        </p>
      ) : (
        <ul className={styles.taken}>
          {taken.map((claim) => (
            <li key={`${claim.why}-${claim.first}-${claim.last}-${claim.device_id ?? ''}`}>
              <button
                type="button"
                className={styles.takenAddress}
                onClick={() => onSelect(claim.first)}
              >
                {rangeText(claim.first, claim.last)}
              </button>
              <span className={styles.says}>
                {claim.says}
                {claim.read_at !== undefined && (
                  <span className={styles.quiet}>
                    {' '}
                    · configuration read <TimeAgo at={claim.read_at} />
                  </span>
                )}
              </span>
              {claim.device_id && claim.device && (
                <Link className={styles.takenBy} to={devicePath(claim.device_id)}>
                  {claim.device}
                </Link>
              )}
            </li>
          ))}
        </ul>
      )}
      <NotRead rows={notRead} title="What these would add is not known:" />
    </Panel>
  );
}

function AddRecord({ onAddRecord }: { onAddRecord: () => void }) {
  return (
    <Button size="sm" variant="ghost" icon={Plus} onClick={onAddRecord}>
      Add a record
    </Button>
  );
}

/** An interface whose mask is not the block's: the backend reports it too. */
function MaskNote({ configured, block }: { configured: number; block: string }) {
  const length = Number(block.split('/')[1] ?? '0');
  if (configured === length) return null;
  return (
    <Tooltip
      content={`This interface is configured with /${configured}, and the block it sits in is a /${length}. Reconciliation lists this as a mask mismatch; it is not resolved here.`}
    >
      <Badge tone="warn" variant="outline">
        /{configured}
      </Badge>
    </Tooltip>
  );
}
