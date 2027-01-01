/**
 * What *Hangs on* suggests while one types: first the switches, then the
 * ports of the one that is named, with what stands on them. Only a help: any
 * text is taken, and what it means is decided by the door.
 */

import type { Interface } from '@/api/types/core';
import { compareNatural } from '@/lib/net';
import { fold } from '../shared/fold';
import type { Suggestion } from '../shared/Suggest';
import type { Box, Thing } from './sheet';
import { isNetwork } from './useThings';

/** Something with ports, as far as it is known here. */
export interface Holder {
  name: string;
  hint: string;
  deviceId?: string;
  /** `8p+2c`, where somebody wrote it. */
  ports?: string;
}

/** `8 ports` is said as well as `8`. */
export function portsText(typed: string): string {
  return typed.trim().replace(/\s*ports?$/i, '');
}

/** What something can hang on: whatever hands on, with what is known of its ports. */
export function holdersOf(things: readonly Thing[], boxes: readonly Box[] = []): Holder[] {
  return [
    ...boxes.map(({ name, ports }) => ({ name, hint: 'on this page, not saved yet', ports: portsText(ports) })),
    ...things.filter(isNetwork).map(({ name, hint, deviceId, ports }) => ({
      name,
      hint,
      ...(deviceId === undefined ? {} : { deviceId }),
      ...(ports === undefined ? {} : { ports }),
    })),
  ];
}

const SHOWN = 12;

/** Ports nobody can plug a cord into. */
const VIRTUAL = /^(vlan|vl\d|lo\d|loopback|tunnel|tu\d|po\d|port-?channel|bond|bridge|br\d|bvi|bdi|null|nu\d|wg|ppp|l2tp|pptp|sstp|ovpn|gre|eoip|vxlan|cap\d|wlan)/i;

/** The folded names, made once: there may be a thousand holders and a key a second. */
const keys = new WeakMap<Holder, string>();
function keyOf(holder: Holder): string {
  let key = keys.get(holder);
  if (key === undefined) {
    key = fold(holder.name).key;
    keys.set(holder, key);
  }
  return key;
}

/** Which of the holders the text begins with, and what follows its name. */
export function holderIn(typed: string, holders: readonly Holder[]): { holder: Holder; rest: string } | null {
  const text = typed.trimStart();
  // By its letters, so that `sw core 5` finds SW-CORE as the door would: what
  // the text says up to each gap in it.
  const ends = new Map<string, number>();
  for (let at = 1; at <= text.length; at++) {
    if (/[\s:]/.test(text[at] ?? ' ')) ends.set(fold(text.slice(0, at)).key, at);
  }
  let best: { holder: Holder; end: number } | null = null;
  for (const holder of holders) {
    const end = keyOf(holder) === '' ? undefined : ends.get(keyOf(holder));
    if (end !== undefined && (!best || keyOf(holder).length > keyOf(best.holder).length)) best = { holder, end };
  }
  return best && { holder: best.holder, rest: text.slice(best.end).replace(/^[\s:]+/, '') };
}

/** `16`, `8p+2c`: how many ports there are, or 0. */
export function countPorts(ports: string | undefined): number {
  const parts = (ports ?? '').split('+').map((part) => /^\s*(\d{1,3})\s*[pcsxqf]?\s*$/i.exec(part)?.[1]);
  return parts.every((part) => part !== undefined) ? parts.reduce((sum, part) => sum + Number(part), 0) : 0;
}

export function suggestHolders(typed: string, holders: readonly Holder[]): Suggestion[] {
  const key = fold(typed).key;
  const fits = (holder: Holder) => {
    const name = keyOf(holder);
    if (name.startsWith(key)) return 0;
    if (holder.name.split(/[\s\-_.]+/).some((word) => fold(word).key.startsWith(key))) return 1;
    return name.includes(key) ? 2 : -1;
  };
  return holders
    .map((holder) => ({ holder, rank: fits(holder) }))
    .filter((one) => one.rank >= 0)
    .sort((a, b) => a.rank - b.rank || compareNatural(a.holder.name, b.holder.name))
    .slice(0, SHOWN)
    .map(({ holder }) => ({ text: `${holder.name} `, hint: holder.hint, more: true }));
}

export function suggestPorts(rest: string, holder: Holder, interfaces: readonly Interface[] | undefined): Suggestion[] {
  const text = rest.toLowerCase().trim();
  const say = (port: string) => `${holder.name} ${port}`;
  if (interfaces && interfaces.length > 0) {
    // `5` means port 5, whatever stands in front: Gi1/0/5, ether5.
    const ends = (name: string) => /^\d+$/.test(text) && new RegExp(`(^|\\D)${text}$`).test(name);
    return interfaces
      .filter((port) => !VIRTUAL.test(port.name))
      .map((port) => {
        const name = port.name.toLowerCase();
        const rank = text === '' ? 1 : ends(name) ? 0 : name.includes(text) ? 1 : port.description.toLowerCase().includes(text) ? 2 : -1;
        return { port, rank };
      })
      .filter((one) => one.rank >= 0)
      .sort((a, b) => a.rank - b.rank || compareNatural(a.port.name, b.port.name))
      .slice(0, SHOWN)
      .map(({ port }) => ({
        text: say(port.name),
        ...(port.description ? { hint: port.description } : {}),
        ...(port.oper_up ? { hint: port.description ? `${port.description} · up` : 'up' } : {}),
      }));
  }
  return Array.from({ length: countPorts(holder.ports) }, (_, at) => String(at + 1))
    .filter((port) => port.startsWith(text))
    .slice(0, SHOWN)
    .map((port) => ({ text: say(port) }));
}
