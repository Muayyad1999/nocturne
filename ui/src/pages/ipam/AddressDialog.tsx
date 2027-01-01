/**
 * Writing an address record, or reserving addresses.
 *
 * A record is a statement by a person, so this form never fills itself in from
 * what the network reported: what was seen is shown beside the fields and
 * copying it across is a button the user presses. What it copies is whose the
 * address is — never the router in whose table it was seen, which knows the
 * address and does not have it.
 *
 * A reservation that lands on an address something already holds is refused by
 * the backend with the holder named, and that refusal is shown as it came — it
 * is the useful part.
 */

import { ArrowLeft } from 'lucide-react';
import { useEffect, useEffectEvent, useMemo, useState } from 'react';
import type { DeviceRow } from '@/api/types/core';
import type { Address, AddressInput, ReserveParams, Status } from '@/api/types/ipam';
import type { RpcError } from '@/api/errors';
import { Badge } from '@/design/Badge';
import { Button } from '@/design/Button';
import { Combobox } from '@/design/Combobox';
import { Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Select } from '@/design/Select';
import { TagInput } from '@/design/TagInput';
import { TimeAgo } from '@/design/TimeAgo';
import { rangeText } from './addresses';
import { useAddressHistory } from './data';
import styles from './Dialogs.module.css';
import { deviceChoices, fromNetwork, namesText, refusedField, widestGap } from './record';
import { ReservePreview } from './ReservePreview';

const STATUSES: readonly { value: Status; label: string }[] = [
  { value: 'active', label: 'in use' },
  { value: 'reserved', label: 'reserved' },
  { value: 'dhcp', label: 'part of a DHCP pool' },
];

export type AddressDialogMode = 'record' | 'reserve';

/** What the engine reserves at once at most. */
const MOST = 1024;

export interface AddressDialogProps {
  open: boolean;
  mode: AddressDialogMode;
  /** The block the record belongs to. */
  prefixId: string | null;
  prefixCidr: string | null;
  /** The address being edited, when there is one. */
  address: Address | null;
  /** A pre-filled address (from the grid, a free-space answer or a report). */
  suggestedIp: string;
  /** How many were suggested side by side, for a reservation. */
  suggestedCount?: number;
  scope: string;
  /** The inventory, to take the device from. */
  devices: readonly DeviceRow[];
  saving: boolean;
  error: RpcError | null;
  onClose: () => void;
  onSave: (input: AddressInput) => void;
  onReserve: (params: ReserveParams) => void;
}

interface Draft {
  ip: string;
  count: string;
  status: Status;
  hostname: string;
  description: string;
  device: string | null;
  interface: string;
  mac: string;
  tags: string[];
}

/** What a person can say about an address; the other states are findings. */
function writable(status: Status | undefined): Status {
  return status === 'reserved' || status === 'dhcp' ? status : 'active';
}

function draftOf(address: Address | null, suggestedIp: string, count: number): Draft {
  return {
    ip: address?.ip ?? suggestedIp,
    count: String(count),
    status: address?.documented ? writable(address.status) : 'active',
    hostname: address?.documented ? (address.hostname ?? '') : '',
    description: address?.documented ? (address.description ?? '') : '',
    device: address?.documented ? address.device_id : null,
    interface: address?.documented ? (address.interface ?? '') : '',
    mac: address?.documented ? (address.mac ?? '') : '',
    tags: address?.tags ?? [],
  };
}

export function AddressDialog({
  open,
  mode,
  prefixId,
  prefixCidr,
  address,
  suggestedIp,
  suggestedCount = 1,
  scope,
  devices,
  saving,
  error,
  onClose,
  onSave,
  onReserve,
}: AddressDialogProps) {
  const [draft, setDraft] = useState<Draft>(() => draftOf(address, suggestedIp, suggestedCount));

  // Filled when it opens, and not again: the row it was opened from is read
  // afresh behind it, and would take away what somebody is typing.
  const fill = useEffectEvent(() => setDraft(draftOf(address, suggestedIp, suggestedCount)));
  useEffect(() => {
    if (open) fill();
  }, [open]);

  const reserving = mode === 'reserve';
  const choices = useMemo(() => deviceChoices(devices, scope, draft.device), [devices, scope, draft.device]);
  const count = Number(draft.count);
  const countValid = Number.isInteger(count) && count >= 1 && count <= MOST;
  const several = reserving && countValid && count > 1;
  const names = several ? namesText(draft.hostname, count) : null;

  // Who has it, from the same answer the drawer shows. It is offered here and
  // copied by nobody but the person.
  const ip = address?.ip ?? suggestedIp;
  const history = useAddressHistory(
    open && !reserving && ip !== '' ? { ip, scope: address?.scope ?? scope } : null,
  );
  const holders = (history.data?.holders ?? [])
    .filter((holder) => holder.current)
    .map(fromNetwork);

  // What somebody typed wrong is said at the field. That an address is taken
  // is an answer, and a sentence of its own.
  const refused = refusedField(error);
  const wrong = (field: string) =>
    error?.code === 'invalid' && refused === field ? error.message : undefined;
  const said = ['ip', 'count', 'hostname', 'device_id', 'mac'].some((field) => wrong(field));
  const widest = widestGap(error);

  const submit = () => {
    if (reserving) {
      if (!prefixId) return;
      onReserve({
        prefix_id: prefixId,
        ...(draft.ip.trim() === '' ? {} : { ip: draft.ip.trim() }),
        ...(count > 1 ? { count } : {}),
        hostname: draft.hostname.trim(),
        description: draft.description.trim(),
      });
      return;
    }
    onSave({
      ip: draft.ip.trim(),
      ...(prefixId ? { prefix_id: prefixId } : {}),
      status: draft.status,
      hostname: draft.hostname.trim(),
      description: draft.description.trim(),
      device_id: draft.device ?? '',
      interface: draft.interface.trim(),
      mac: draft.mac.trim(),
      tags: draft.tags,
      ...(scope ? { scope } : {}),
    });
  };

  return (
    <Dialog
      open={open}
      onClose={onClose}
      size="md"
      title={
        reserving
          ? `Reserve addresses in ${prefixCidr ?? 'this block'}`
          : address?.documented
            ? `Edit the record for ${address.ip}`
            : `Write a record for ${draft.ip || 'an address'}`
      }
      description={
        reserving
          ? 'A reservation is a record that says an address is spoken for. One that something already holds is refused, and the holder is named.'
          : 'A record is what a person says about an address. It is never written from what the devices report; that stays separate evidence.'
      }
      footer={
        <>
          <Button variant="secondary" onClick={onClose}>
            Cancel
          </Button>
          <Button
            variant="primary"
            loading={saving}
            disabled={reserving ? !countValid : draft.ip.trim() === ''}
            onClick={submit}
          >
            {reserving ? (several ? `Reserve ${count}` : 'Reserve it') : 'Save the record'}
          </Button>
        </>
      }
    >
      <div className={styles.form}>
        <div className={reserving ? styles.pair : undefined}>
          <Field
            label={several ? 'First address' : 'Address'}
            hint={
              reserving
                ? 'Leave it empty to take the first one that is free and that DHCP does not hand out.'
                : undefined
            }
            error={wrong('ip')}
          >
            <Input
              mono
              invalid={refused === 'ip' || undefined}
              value={draft.ip}
              onChange={(event) => setDraft({ ...draft, ip: event.target.value })}
              placeholder={reserving ? 'the first free one' : '10.20.1.50'}
              disabled={address?.documented ?? false}
            />
          </Field>
          {reserving && (
            <Field
              label="How many"
              hint="More than one stand side by side: all of them, or none."
              error={countValid ? wrong('count') : `A number from 1 to ${MOST}.`}
            >
              <Input
                mono
                type="number"
                min={1}
                max={MOST}
                value={draft.count}
                onChange={(event) => setDraft({ ...draft, count: event.target.value })}
              />
            </Field>
          )}
        </div>

        {widest !== null && (
          <p className={styles.correction}>
            <Button
              size="sm"
              variant="secondary"
              onClick={() =>
                setDraft({ ...draft, ip: widest.start, count: String(widest.count) })
              }
            >
              Take {rangeText(widest.start, widest.end)}
            </Button>
            <span>The widest gap of this block.</span>
          </p>
        )}

        {/* Only while it is open: the answer is read again with every change. */}
        {open && reserving && prefixId && countValid && (
          <ReservePreview prefixId={prefixId} count={count} ip={draft.ip.trim()} />
        )}

        {!reserving && (
          <Field label="Status">
            <Select
              value={draft.status}
              onChange={(event) => setDraft({ ...draft, status: event.target.value as Status })}
              options={STATUSES}
            />
          </Field>
        )}

        <div className={styles.pair}>
          <Field
            label="Hostname"
            hint={names === null ? undefined : `They are called ${names}.`}
            error={wrong('hostname')}
          >
            <Input
              value={draft.hostname}
              onChange={(event) => setDraft({ ...draft, hostname: event.target.value })}
              placeholder={several ? 'printer' : 'printer-1'}
            />
          </Field>
          <Field label="Description">
            <Input
              value={draft.description}
              onChange={(event) => setDraft({ ...draft, description: event.target.value })}
            />
          </Field>
        </div>

        {!reserving && (
          <>
            <Field
              label="Device"
              hint="Whose the address is, as the plan says."
              error={wrong('device_id')}
            >
              <Combobox
                options={choices}
                value={draft.device}
                onChange={(device) => setDraft({ ...draft, device })}
                placeholder="Nobody of the inventory"
                emptyText="No device of the inventory is called that"
                clearable
              />
            </Field>

            <div className={styles.pair}>
              <Field label="Interface">
                <Input
                  mono
                  value={draft.interface}
                  onChange={(event) => setDraft({ ...draft, interface: event.target.value })}
                  placeholder="Vlan10"
                />
              </Field>
              <Field label="MAC" error={wrong('mac')}>
                <Input
                  mono
                  value={draft.mac}
                  onChange={(event) => setDraft({ ...draft, mac: event.target.value })}
                  placeholder="02:4e:43:d0:fd:40"
                />
              </Field>
            </div>

            {holders.map((seen) => (
              <div key={seen.says} className={styles.observed}>
                <p className={styles.quiet}>
                  The network says:{' '}
                  <Badge tone="warn" variant="outline">
                    {seen.kind}
                  </Badge>{' '}
                  {seen.says} · read <TimeAgo at={seen.read_at} />
                </p>
                <Button
                  size="sm"
                  variant="ghost"
                  icon={ArrowLeft}
                  onClick={() =>
                    setDraft({
                      ...draft,
                      device: seen.device ?? draft.device,
                      interface: seen.interface ?? draft.interface,
                      mac: seen.mac ?? draft.mac,
                    })
                  }
                >
                  Copy that into the record
                </Button>
              </div>
            ))}

            <Field label="Tags">
              <TagInput
                value={draft.tags}
                onChange={(tags) => setDraft({ ...draft, tags })}
                placeholder="printer, floor-3"
              />
            </Field>
          </>
        )}

        {error && !said && (
          <div className={styles.error}>
            <p className={styles.errorTitle}>
              {error.code === 'conflict' ? 'That address is taken' : 'That record was refused'}
            </p>
            <p>{error.message}</p>
          </div>
        )}
      </div>
    </Dialog>
  );
}
