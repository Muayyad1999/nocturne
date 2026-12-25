import { describe, expect, it } from 'vitest';
import type { DeviceRow } from '@/api/types/core';
import type { PrefixDevice } from '@/api/types/ipam';
import type { DeviceProbeResult } from '@/api/types/toolbox';
import { answerOfDevice, HERE, pingSources, pingWords, type PingAnswer } from './ping';

function answer(over: Partial<PingAnswer> = {}): PingAnswer {
  return { from: 'DS1', sent: 3, received: 3, avgMs: 2.04, said: null, ...over };
}

describe('what came back', () => {
  it('names the place that asked, because the answer is about that place too', () => {
    expect(pingWords(answer())).toEqual({ tone: 'ok', text: 'It answers DS1: 3 of 3, 2.0 ms' });
    expect(pingWords(answer({ from: 'this computer', received: 1, avgMs: 120 }))).toEqual({
      tone: 'warn',
      text: 'It answers this computer: 1 of 3, 120 ms',
    });
  });

  it('silence is not called "free", and not a fault either', () => {
    const silent = pingWords(answer({ received: 0, avgMs: null }));
    expect(silent.tone).toBe('idle');
    expect(silent.text).toContain('No answer to 3 pings from DS1');
    expect(silent.text).toContain('no proof');
  });

  it('output nobody could count is shown as it came, not as silence', () => {
    const odd = answerOfDevice({
      device_name: 'SW9',
      output: '  Request sent.\n',
    } as DeviceProbeResult);
    expect(odd.said).toBe('Request sent.');
    expect(pingWords(odd).text).toBe('SW9 said:');
  });
});

describe('where to ask from', () => {
  const device = (id: string, over: Partial<DeviceRow> = {}): DeviceRow =>
    ({ id, name: id.toUpperCase(), transport: 'ssh', lab: null, ...over }) as DeviceRow;
  const inBlock = (id: string): PrefixDevice => ({
    device_id: id,
    device: id,
    interface: 'Vlan10',
    ip: '10.0.0.1',
    prefix_len: 24,
    collected_at: 1,
    lab: false,
  });
  const base = {
    here: 'this computer',
    can: { here: true, devices: true },
    lab: null,
    block: [inBlock('ds1'), inBlock('ds2'), inBlock('ds1')],
    devices: [device('ds1'), device('ds2'), device('as1')],
    own: [],
  };

  it('from here first, then from the routers of the block, each once', () => {
    expect(pingSources(base)).toEqual([
      { value: HERE, label: 'this computer' },
      { value: 'ds1', label: 'DS1' },
      { value: 'ds2', label: 'DS2' },
    ]);
  });

  it('nobody outside a lab can ping into it', () => {
    const inLab = device('r1', { transport: 'sim', lab: { lab_id: 'x', node: 'R1' } });
    const sources = pingSources({ ...base, lab: 'x', block: [], devices: [inLab, device('ds1')] });
    expect(sources).toEqual([{ value: 'r1', label: 'R1' }]);
  });

  it('a device is not asked to ping itself, nor one that nobody can log in to', () => {
    const sources = pingSources({
      ...base,
      own: ['ds1'],
      devices: [device('ds1'), device('ds2', { transport: 'none' })],
    });
    expect(sources.map((source) => source.value)).toEqual([HERE]);
  });

  it('offers nothing where this build can do neither', () => {
    expect(pingSources({ ...base, can: { here: false, devices: false } })).toEqual([]);
  });
});
