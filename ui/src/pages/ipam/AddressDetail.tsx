/**
 * One address: who has it, who had it, what somebody wrote about it, and what
 * the devices said — beside each other, never merged.
 *
 * It opens on any address, whether or not a block holds it or anything is
 * known about it: what somebody has in their hand is an address out of a log
 * line. The order is that of the questions asked at the door of a cupboard.
 * Is something wrong with it? Who is it, and where are they plugged in? Is it
 * promised to somebody who never answers? What did we write down? Who had it
 * before? The tables it all rests on come last.
 *
 * Where the record and the network contradict each other, both sides are here
 * with the evidence. The screen never picks a winner: the engine refuses to,
 * and so does this.
 */

import { Pencil, Trash2 } from 'lucide-react';
import { useMemo } from 'react';
import { Link } from 'react-router';
import type { DeviceRow } from '@/api/types/core';
import type {
  Address,
  AddressDetail as Detail,
  Conflict,
  Holder,
  PrefixDevice,
} from '@/api/types/ipam';
import { Badge } from '@/design/Badge';
import { Button } from '@/design/Button';
import { Drawer } from '@/design/Drawer';
import { ErrorState } from '@/design/ErrorState';
import { KeyValue, type KeyValueItem } from '@/design/KeyValue';
import { Skeleton } from '@/design/Skeleton';
import { LabPill } from '@/design/StatusPill';
import { TimeAgo } from '@/design/TimeAgo';
import { formatCount } from '@/lib/format';
import { formatDateTime } from '@/lib/time';
import styles from './AddressDetail.module.css';
import {
  addressState,
  DEVICE_GONE,
  documentedText,
  groupDisagreements,
  OBSERVATION_KIND_LABEL,
  sightingNote,
  sightingsNewestFirst,
  STATE_WORDS,
  stateMeaning,
  STATUS_LABEL,
} from './addresses';
import { AddressHistory } from './AddressHistory';
import { ConflictNote } from './Conflicts';
import { useAddress, useAddressHistory, useCanPing, useHere, type AddressKey } from './data';
import { devicePath, HolderCard } from './HolderCard';
import { holdersNow } from './history';
import { pingSources } from './ping';
import { PingIt } from './PingIt';
import { labIdOf, scopeOfSite, type LabNames } from './tree';

const NOBODY: readonly PrefixDevice[] = [];

export interface AddressDetailProps {
  /** The address it is about; null keeps it closed. */
  target: AddressKey | null;
  /** The row it was opened from, shown until the whole answer has come. */
  row: Address | null;
  labNames: LabNames;
  devices: readonly DeviceRow[];
  deleting: boolean;
  onClose: () => void;
  onEdit: (detail: Pick<Detail, 'address' | 'prefix'>) => void;
  onDelete: (address: Address) => void;
  onOpenPrefix: (id: string) => void;
  onFindMac: (mac: string) => void;
  onPutAside: (conflict: Conflict) => void;
  onTakeUp: (conflict: Conflict) => void;
}

export function AddressDetail(props: AddressDetailProps) {
  const { target, row, labNames, deleting, onClose, onEdit, onDelete, onOpenPrefix } = props;
  const detail = useAddress(target);
  const address = detail.data?.address ?? row;
  const prefix = detail.data?.prefix ?? null;
  const lab = scopeOfSite(target?.scope, labNames);

  return (
    <Drawer
      open={target !== null}
      onClose={onClose}
      size="lg"
      title={target?.ip ?? 'Address'}
      description={
        prefix ? (
          <>
            in{' '}
            <button type="button" className={styles.link} onClick={() => onOpenPrefix(prefix.id)}>
              {prefix.cidr}
            </button>
            {prefix.name !== '' && ` ${prefix.name}`}
            {lab.kind === 'lab' && ` · ${lab.label}`}
          </>
        ) : detail.data ? (
          `in no block on record${lab.kind === 'lab' ? ` · ${lab.label}` : ''}`
        ) : undefined
      }
      footer={
        address && (
          <>
            {address.documented && (
              <Button
                variant="danger"
                icon={Trash2}
                loading={deleting}
                onClick={() => onDelete(address)}
              >
                Delete the record
              </Button>
            )}
            <Button variant="primary" icon={Pencil} onClick={() => onEdit({ address, prefix })}>
              {address.documented ? 'Edit the record' : 'Write a record'}
            </Button>
          </>
        )
      }
    >
      {detail.isError && !detail.data ? (
        <ErrorState
          title="That address could not be looked up"
          error={detail.error}
          onRetry={() => void detail.refetch()}
          size="compact"
        />
      ) : target && address ? (
        // Another address is another drawer: nothing that was typed or pinged
        // for the last one may stand beside this one.
        <Body
          key={`${target.scope} ${target.ip}`}
          {...props}
          target={target}
          address={address}
          detail={detail.data ?? null}
        />
      ) : (
        <div className={styles.body} aria-busy="true">
          <Skeleton shape="block" height={48} />
          <Skeleton shape="block" height={120} />
        </div>
      )}
    </Drawer>
  );
}

function Body({
  target,
  address,
  detail,
  devices,
  onFindMac,
  onPutAside,
  onTakeUp,
}: AddressDetailProps & {
  target: AddressKey;
  address: Address;
  detail: Detail | null;
}) {
  const inLab = target.scope !== '';
  const words = STATE_WORDS[addressState(address)];
  const conflicts = detail?.conflicts ?? [];
  const disputed = conflicts.flatMap((conflict) =>
    conflict.kind === 'duplicate_ip' ? conflict.involved.flatMap((side) => side.holder ?? []) : [],
  );
  const disagreements = groupDisagreements(address.disagreements);

  return (
    <div className={styles.body}>
      <div className={styles.state}>
        <Badge tone={words.tone} variant="soft">
          {words.label}
        </Badge>
        {inLab && <LabPill />}
        <p className={styles.meaning}>{stateMeaning(address)}</p>
      </div>

      {conflicts.map((conflict) => (
        <ConflictNote
          key={conflict.id}
          conflict={conflict}
          onPutAside={onPutAside}
          onTakeUp={onTakeUp}
        />
      ))}

      <Now
        target={target}
        address={address}
        block={detail?.prefix?.devices ?? NOBODY}
        disputed={disputed}
        devices={devices}
        onFindMac={onFindMac}
      />

      {address.taken.length > 0 && (
        <section className={styles.section} aria-label="Why it is spoken for">
          <h3 className={styles.heading}>Why it is spoken for</h3>
          <ul className={styles.reasons}>
            {address.taken.map((taken) => (
              <li key={`${taken.why}-${taken.device_id ?? ''}-${taken.says}`}>
                <span>It is {taken.says}.</span>
                {taken.device_id && taken.device && taken.read_at !== undefined && (
                  <span className={styles.quiet}>
                    from the configuration of{' '}
                    <Link to={devicePath(taken.device_id)}>{taken.device}</Link>, read{' '}
                    <TimeAgo at={taken.read_at} />
                  </span>
                )}
              </li>
            ))}
          </ul>
        </section>
      )}

      {detail !== null && detail.handed_out_by.length > 0 && (
        <section className={styles.section} aria-label="Handed out by DHCP">
          <h3 className={styles.heading}>Handed out by DHCP</h3>
          <ul className={styles.reasons}>
            {detail.handed_out_by.map((who) => (
              <li key={who}>
                <span>It is in the range of {who}, which may give it to whoever asks.</span>
              </li>
            ))}
          </ul>
        </section>
      )}

      {disagreements.length > 0 && (
        <section className={styles.section} aria-label="Disagreements">
          <h3 className={styles.heading} data-tone="crit">
            The record and the network disagree
          </h3>
          <ul className={styles.disagreements}>
            {disagreements.map((text) => (
              <li key={`${text.field}-${text.documented}-${text.observed}`}>
                <span className={styles.field}>{text.field}</span>
                <span className={styles.sides}>
                  <span className={styles.documented}>
                    <span className={styles.sideLabel}>written</span>
                    <span className={styles.mono}>{text.documented}</span>
                  </span>
                  <span className={styles.observed}>
                    <span className={styles.sideLabel}>on the network</span>
                    <span className={styles.mono}>{text.observed}</span>
                  </span>
                </span>
                <ul className={styles.evidence}>
                  {text.evidence.map((line) => (
                    <li key={line}>{line}</li>
                  ))}
                </ul>
              </li>
            ))}
          </ul>
          <p className={styles.quiet}>
            Nothing here is resolved for you: a record is left exactly as it was written.
          </p>
        </section>
      )}

      <Record address={address} devices={devices} />

      <section className={styles.section} aria-label="Who had it">
        <h3 className={styles.heading}>Who had it</h3>
        <AddressHistory address={target} inLab={inLab} onFindMac={onFindMac} />
      </section>

      <Evidence address={address} />
    </div>
  );
}

/** Who answers for it, plugged in where, and whether they answer right now. */
function Now({
  target,
  address,
  block,
  disputed,
  devices,
  onFindMac,
}: {
  target: AddressKey;
  address: Address;
  /** The interfaces configured in its block: routers one can ask it from. */
  block: readonly PrefixDevice[];
  disputed: readonly Holder[];
  devices: readonly DeviceRow[];
  onFindMac: (mac: string) => void;
}) {
  const history = useAddressHistory(target);
  const here = useHere();
  const can = useCanPing();
  const inLab = target.scope !== '';
  const now = history.data ? holdersNow(history.data, disputed) : null;
  const sources = useMemo(
    () =>
      pingSources({
        here,
        can,
        lab: labIdOf(target.scope),
        block,
        devices,
        own: address.observations
          .filter((sighting) => sighting.kind === 'interface')
          .map((sighting) => sighting.device_id),
      }),
    [here, can.here, can.devices, target.scope, block, devices, address.observations],
  );

  return (
    <section className={styles.section} aria-label="Who has it">
      <h3 className={styles.heading}>Who has it</h3>
      {now === null ? (
        history.isError ? null : (
          <Skeleton shape="block" height={72} />
        )
      ) : (
        <>
          {now.holders.length > 0 && (
            <div className={styles.holders}>
              {now.holders.map((holder) => (
                <HolderCard
                  key={`${holder.mac ?? holder.device_id ?? ''}-${holder.first_seen}`}
                  holder={holder}
                  inLab={inLab}
                  onFindMac={onFindMac}
                />
              ))}
            </div>
          )}
          {now.nobody !== null && <p className={styles.quiet}>{now.nobody}</p>}
        </>
      )}
      <PingIt ip={target.ip} sources={sources} />
    </section>
  );
}

function Record({ address, devices }: { address: Address; devices: readonly DeviceRow[] }) {
  if (!address.documented) {
    return (
      <section className={styles.section} aria-label="The record">
        <h3 className={styles.heading}>What a person wrote down</h3>
        <p className={styles.quiet}>Nothing. No record exists for this address.</p>
      </section>
    );
  }
  const device = address.device_id
    ? devices.find((candidate) => candidate.id === address.device_id)
    : undefined;
  const items: KeyValueItem[] = [
    { label: 'Status', value: STATUS_LABEL[address.status] },
    { label: 'Hostname', value: address.hostname },
    { label: 'Description', value: address.description },
    {
      label: 'Device',
      value: device ? (
        <Link to={devicePath(device.id)}>{device.name}</Link>
      ) : address.device_id ? (
        DEVICE_GONE
      ) : null,
    },
    { label: 'Interface', value: address.interface, mono: true },
    { label: 'MAC', value: address.mac, mono: true },
    { label: 'Tags', value: address.tags.length > 0 ? address.tags.join(', ') : null },
    { label: 'Written', value: documentedText(address) },
  ];
  return (
    <section className={styles.section} aria-label="The record">
      <h3 className={styles.heading}>What a person wrote down</h3>
      <KeyValue items={items} layout="rows" />
    </section>
  );
}

function Evidence({ address }: { address: Address }) {
  const sightings = sightingsNewestFirst(address);
  return (
    <section className={styles.section} aria-label="The evidence">
      <h3 className={styles.heading}>
        What the devices said
        <span className={styles.count}>{formatCount(sightings.length)}</span>
      </h3>
      {sightings.length === 0 ? (
        <p className={styles.quiet}>
          Nothing has reported this address. Whether that means it is unused depends on what has
          been read: the block says which devices could have seen it.
        </p>
      ) : (
        <ul className={styles.sightings}>
          {sightings.map((sighting) => {
            const note = sightingNote(sighting);
            return (
              <li key={`${sighting.device_id}-${sighting.interface}-${sighting.kind}-${sighting.mac ?? ''}`}>
                <div className={styles.sightingHead}>
                  <Badge tone={sighting.kind === 'interface' ? 'ok' : 'info'} variant="outline">
                    {sighting.kind === 'interface' ? 'interface' : 'ARP'}
                  </Badge>
                  <Link to={devicePath(sighting.device_id)}>{sighting.device}</Link>
                  {sighting.interface !== '' && (
                    <span className={styles.mono}>{sighting.interface}</span>
                  )}
                  {note !== null && (
                    <Badge tone="idle" variant="outline">
                      {note}
                    </Badge>
                  )}
                </div>
                <p className={styles.sightingDetail}>
                  {OBSERVATION_KIND_LABEL[sighting.kind]}
                  {sighting.cidr && ` as ${sighting.cidr}`}
                  {sighting.mac && ` · ${sighting.mac}`}
                  {sighting.vendor && ` (${sighting.vendor})`}
                </p>
                <p className={styles.sightingDetail}>
                  table read <TimeAgo at={sighting.collected_at} />
                  {sighting.answered_at !== undefined && (
                    <>
                      {' '}
                      · last answered <TimeAgo at={sighting.answered_at} />
                    </>
                  )}{' '}
                  · there since {formatDateTime(sighting.first_seen)}
                </p>
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
