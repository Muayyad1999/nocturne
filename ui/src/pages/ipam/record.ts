/**
 * The form of an address record, in words and without React.
 *
 * Two things can go wrong when what the network shows is copied into a record.
 * One is the device: an ARP sighting names the router that saw the address,
 * and a record that says "DS1" about a laptop is wrong from its first day. So
 * what is offered is the *holder*, and an interface only where the holder
 * itself has the address configured on it. The other is leaving half of it out
 * without a word: what is copied is what the sentence beside the button says.
 */

import type { RpcError } from '@/api/errors';
import type { DeviceRow } from '@/api/types/core';
import type { FreeRange, Holder } from '@/api/types/ipam';
import type { ComboboxOption } from '@/design/Combobox';
import { DEVICE_GONE } from './addresses';
import { holderTitle } from './history';
import { labIdOf } from './tree';

/** What a holder says about whose the address is. */
export interface FromNetwork {
  kind: 'interface' | 'ARP';
  /** The sentence beside the button: everything the button copies. */
  says: string;
  /** The holder's own id in the inventory, where it is in there. */
  device: string | null;
  interface: string | null;
  mac: string | null;
  read_at: number;
}

export function fromNetwork(holder: Holder): FromNetwork {
  const own = holder.seen_by.find(
    (seen) => seen.kind === 'interface' && seen.device_id === holder.device_id,
  );
  const mac = holder.mac === null ? '' : ` · ${holder.mac}`;
  const who = holderTitle(holder);
  return {
    kind: own ? 'interface' : 'ARP',
    says: own ? `${who} has it on ${own.interface}${mac}` : `${who} answers for it${mac}`,
    device: holder.device_id,
    interface: own ? own.interface : null,
    mac: holder.mac,
    read_at: holder.last_seen,
  };
}

/**
 * The devices an address of this namespace can belong to: those of the lab, or
 * those of the real network. The one a record names already stays in the list
 * even when the inventory has lost it, or the form would show an empty field
 * and clear it on the next save.
 */
export function deviceChoices(
  devices: readonly DeviceRow[],
  scope: string,
  chosen: string | null,
): ComboboxOption[] {
  const lab = labIdOf(scope);
  const choices: ComboboxOption[] = devices
    .filter((device) => (device.lab?.lab_id ?? null) === lab)
    .map((device) => ({ value: device.id, label: device.name, description: device.address }));
  if (chosen !== null && !choices.some((choice) => choice.value === chosen)) {
    const elsewhere = devices.find((device) => device.id === chosen);
    choices.push({ value: chosen, label: elsewhere?.name ?? DEVICE_GONE });
  }
  return choices;
}

function detailsOf(error: RpcError | null): Record<string, unknown> {
  const details = error?.details;
  return typeof details === 'object' && details !== null ? (details as Record<string, unknown>) : {};
}

/** The field a refusal is about, or null when it is about none of them. */
export function refusedField(error: RpcError | null): string | null {
  const { field } = detailsOf(error);
  return typeof field === 'string' ? field : null;
}

/** What there is instead, when that many side by side are not to be had. */
export function widestGap(error: RpcError | null): FreeRange | null {
  const { widest } = detailsOf(error);
  return typeof widest === 'object' && widest !== null ? (widest as FreeRange) : null;
}

/** `printer-1 to printer-10`, or null for one, or for ones without a name. */
export function namesText(hostname: string, count: number): string | null {
  const name = hostname.trim();
  return count > 1 && name !== '' ? `${name}-1 to ${name}-${count}` : null;
}
