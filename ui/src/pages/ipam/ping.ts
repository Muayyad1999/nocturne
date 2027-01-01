/**
 * *Ping it*, in words. No React in here.
 *
 * "Is anybody there?" is asked from somewhere, and the answer is about that
 * place as much as about the address: a laptop that ignores this computer may
 * answer its own router, and a simulated host answers nobody outside its lab.
 * So the place is chosen, and it is named in the answer.
 */

import type { DeviceRow } from '@/api/types/core';
import type { PrefixDevice } from '@/api/types/ipam';
import type { DeviceProbeResult, PingResult } from '@/api/types/toolbox';
import type { StatusTone } from '@/design/tone';
import { formatCount, formatNumber, plural } from '@/lib/format';

/** Enough to tell a host that lost one from a host that is not there. */
export const PINGS = 3;

/** The place that is no device: the machine the engine runs on. */
export const HERE = '';

export interface PingSource {
  /** {@link HERE}, or the id of a device. */
  value: string;
  label: string;
}

export interface PingAnswer {
  from: string;
  sent: number;
  received: number;
  avgMs: number | null;
  /** What a device printed, when nobody could count it. */
  said: string | null;
}

export function answerOfDevice(result: DeviceProbeResult): PingAnswer {
  const { summary } = result;
  return {
    from: result.device_name,
    sent: summary?.sent ?? 0,
    received: summary?.received ?? 0,
    avgMs: summary?.avg_ms ?? null,
    said: summary ? null : (result.error ?? result.output).trim(),
  };
}

export function answerOfRun(result: PingResult): PingAnswer {
  return {
    from: result.from,
    sent: result.sent,
    received: result.received,
    avgMs: result.avg_ms,
    said: null,
  };
}

/** One line, and how it should look. */
export function pingWords(answer: PingAnswer): { tone: StatusTone; text: string } {
  const { from, sent, received, avgMs } = answer;
  if (answer.said !== null) return { tone: 'info', text: `${from} said:` };
  if (received === 0) {
    return {
      tone: 'idle',
      text: `No answer to ${plural(sent, 'ping')} from ${from}. That is no proof that nobody is there: many machines ignore pings.`,
    };
  }
  const time = avgMs === null ? '' : `, ${formatNumber(avgMs, { digits: avgMs < 10 ? 1 : 0 })} ms`;
  return {
    tone: received < sent ? 'warn' : 'ok',
    text: `It answers ${from}: ${formatCount(received)} of ${formatCount(sent)}${time}`,
  };
}

/**
 * Where to ask from, the likeliest first.
 *
 * For the real network that is where the engine runs, and then the devices
 * with an interface in the block. A lab has no outside: its own devices, and
 * all of them when the block says nothing.
 */
export function pingSources({
  here,
  can,
  lab,
  block,
  devices,
  own,
}: {
  /** What the place the engine runs on is called. */
  here: string;
  can: { here: boolean; devices: boolean };
  /** The id of the lab the address is in, or null. */
  lab: string | null;
  /** The interfaces configured in the block. */
  block: readonly PrefixDevice[];
  devices: readonly DeviceRow[];
  /** The devices that have the address themselves. */
  own: readonly string[];
}): PingSource[] {
  const sources: PingSource[] = [];
  if (can.here && lab === null) sources.push({ value: HERE, label: here });
  if (!can.devices) return sources;

  const reachable = new Map(
    devices
      .filter((device) => device.transport !== 'none')
      .map((device) => [device.id, device.name] as const),
  );
  const add = (id: string) => {
    const name = reachable.get(id);
    if (name === undefined || own.includes(id)) return;
    if (!sources.some((source) => source.value === id)) sources.push({ value: id, label: name });
  };
  for (const { device_id } of block) add(device_id);
  if (lab !== null && sources.length === 0) {
    for (const device of devices) if (device.lab?.lab_id === lab) add(device.id);
  }
  return sources;
}
